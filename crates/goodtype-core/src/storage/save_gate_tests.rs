//! The conflict and recovery gate for page saves: an outside change is surfaced, never written
//! over, whether it lands before the recovery intent is synced or after, and an interrupted save
//! reopens at the prior or the candidate revision without replaying over an outside edit.

use std::{fs, path::Path};

use super::{fixtures::snapshot, write::checkpoint, *};
use crate::layout;

const BLOCK: &str = "blocks/equation.typ";
const INK: &str = "ink/page-001-layer-001.ink";
const PAGE: &str = "pages/page-001.json";

/// Clears the hook even when an assertion fails, so one test cannot leak it into the next on the
/// same thread.
struct Hooked;

impl Hooked {
    fn set(hook: impl FnMut(&str) -> Result<(), StorageError> + 'static) -> Self {
        checkpoint::set(hook);
        Self
    }
}

impl Drop for Hooked {
    fn drop(&mut self) {
        checkpoint::clear();
    }
}

fn crash() -> StorageError {
    StorageError::Io(std::io::Error::other("simulated crash"))
}

fn delta(
    snapshot: &NotebookSnapshot,
    strokes: serde_json::Value,
    blocks: serde_json::Value,
) -> PageDelta {
    serde_json::from_value(serde_json::json!({
        "page": snapshot.page, "modifiedAt": snapshot.manifest.modified_at,
        "blocks": blocks, "assets": [], "knownAssets": {},
        "inkLayers": [{ "schemaVersion": snapshot.page.schema_version,
            "id": snapshot.ink_layers[0].id, "pageId": snapshot.page.id, "strokes": strokes }]
    }))
    .unwrap()
}

fn typst_edit(snapshot: &NotebookSnapshot) -> PageDelta {
    delta(
        snapshot,
        serde_json::json!([{ "kind": "reuse", "id": "stroke-001" }]),
        serde_json::json!([{ "path": BLOCK, "bytes": b"$ E = m c^2 $" }]),
    )
}

fn stroke_move(snapshot: &NotebookSnapshot) -> PageDelta {
    let mut transform = snapshot.ink_layers[0].strokes[0].transform.clone();
    transform.translate_x += 12.0;
    delta(
        snapshot,
        serde_json::json!([{ "kind": "reuse", "id": "stroke-001", "transform": transform }]),
        serde_json::json!([]),
    )
}

fn stroke_move_and_typst_edit(snapshot: &NotebookSnapshot) -> PageDelta {
    let mut change = stroke_move(snapshot);
    change.blocks = vec![StoredFile {
        path: BLOCK.into(),
        bytes: b"$ E = m c^2 $".to_vec(),
    }];
    change
}

fn replace_atomically(path: &Path, bytes: &[u8]) {
    let temporary = path.with_extension("outside");
    fs::write(&temporary, bytes).unwrap();
    fs::rename(temporary, path).unwrap();
}

fn page_revision(root: &Path) -> u64 {
    serde_json::from_slice::<crate::Page>(&fs::read(root.join(PAGE)).unwrap())
        .unwrap()
        .revision
}

fn notebook() -> (tempfile::TempDir, std::path::PathBuf) {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("notebook");
    create_notebook(&root, &snapshot()).unwrap();
    (temporary, root)
}

/// Replacing a file with the bytes it already holds is not a change: content decides, not file
/// identity, size or time.
#[test]
fn replacing_a_file_with_identical_bytes_is_not_a_conflict() {
    let (_temporary, root) = notebook();
    let mut history = NotebookHistory::default();
    let observed = observe_notebook(&root, &mut history).unwrap();
    let ink = root.join(INK);
    let block = root.join(BLOCK);
    let _hook = Hooked::set(move |reached| {
        if reached == "intent-synced" {
            replace_atomically(&ink, &fs::read(&ink).unwrap());
            replace_atomically(&block, &fs::read(&block).unwrap());
        }
        Ok(())
    });
    let saved = commit_page_delta(&root, &mut history, typst_edit(&observed)).unwrap();
    assert_eq!(saved.snapshot.blocks[0].bytes, b"$ E = m c^2 $");
    assert_eq!(page_revision(&root), observed.page.revision + 1);
}

/// A save stopped after the intent is synced or after any canonical replacement reopens, in a
/// fresh session, at the revision its commit point decides: the prior one until the page file is
/// published, the candidate after. Content on disk matches that revision exactly.
#[test]
fn interrupted_saves_reopen_at_the_commit_point() {
    let stages = [
        ("intent-synced", false),
        ("published:blocks/equation.typ", false),
        ("published:ink/page-001-layer-001.ink", false),
        ("published:pages/page-001.json", true),
        ("published:goodtype.json", true),
        ("intent-removed", true),
    ];
    for (stage, committed) in stages {
        let (_temporary, root) = notebook();
        let mut history = NotebookHistory::default();
        let observed = observe_notebook(&root, &mut history).unwrap();
        let before = super::fixtures::tree_bytes(&root);
        let _hook = Hooked::set(move |reached| {
            if reached == stage {
                return Err(crash());
            }
            Ok(())
        });
        let result = commit_page_delta(&root, &mut history, stroke_move_and_typst_edit(&observed));
        checkpoint::clear();
        assert!(
            result.is_err(),
            "{stage}: a stopped save is not acknowledged"
        );

        let mut fresh = NotebookHistory::default();
        let reopened = observe_notebook(&root, &mut fresh).unwrap();
        assert!(!root.join(layout::PENDING_TRANSACTION).exists(), "{stage}");
        let archived = list_recovery_candidates(&root).unwrap();
        if committed {
            assert_eq!(
                reopened.page.revision,
                observed.page.revision + 1,
                "{stage}"
            );
            assert_eq!(fs::read(root.join(BLOCK)).unwrap(), b"$ E = m c^2 $");
            assert_eq!(
                reopened.ink_layers[0].strokes[0].transform.translate_x,
                observed.ink_layers[0].strokes[0].transform.translate_x + 12.0
            );
            assert!(archived.is_empty(), "{stage}");
        } else {
            assert_eq!(reopened.page.revision, observed.page.revision, "{stage}");
            // Every canonical file is back to its exact prior bytes.
            let after = super::fixtures::tree_bytes(&root);
            for relative in [BLOCK, INK, PAGE, "goodtype.json"] {
                let key = relative.replace('/', std::path::MAIN_SEPARATOR_STR);
                assert_eq!(after[&key], before[&key], "{stage}: {relative}");
            }
            assert_eq!(archived.len(), 1, "{stage}");
            assert_eq!(
                archived[0].candidate_revision,
                Some(observed.page.revision + 1)
            );
        }
        // The fresh session saves, undoes and redoes normally.
        let saved = commit_page_delta(&root, &mut fresh, stroke_move(&reopened)).unwrap();
        let undone = undo_notebook(&root, &mut fresh).unwrap();
        assert_eq!(
            undone.snapshot.ink_layers[0].strokes[0]
                .transform
                .translate_x,
            reopened.ink_layers[0].strokes[0].transform.translate_x
        );
        let redone = redo_notebook(&root, &mut fresh).unwrap();
        assert_eq!(
            redone.snapshot.ink_layers[0].strokes[0]
                .transform
                .translate_x,
            saved.snapshot.ink_layers[0].strokes[0]
                .transform
                .translate_x
        );
    }
}

/// A valid binary layer whose bytes the current codec would not reproduce exactly (here, a
/// higher codec version than its strokes need) is left to the existing fallback: an unchanged
/// layer is rewritten in the canonical encoding, and the next save is not a false conflict.
#[test]
fn a_noncanonical_unchanged_layer_takes_the_encoding_fallback() {
    let (_temporary, root) = notebook();
    let ink = root.join(INK);
    let mut bytes = fs::read(&ink).unwrap();
    let canonical = bytes.clone();
    bytes[8..12].copy_from_slice(&3_u32.to_le_bytes());
    assert_ne!(bytes, canonical);
    fs::write(&ink, &bytes).unwrap();

    let mut history = NotebookHistory::default();
    let observed = observe_notebook(&root, &mut history).unwrap();
    let saved = commit_page_delta(&root, &mut history, typst_edit(&observed)).unwrap();
    assert_eq!(fs::read(&ink).unwrap(), canonical);
    commit_page_delta(&root, &mut history, stroke_move(&saved.snapshot)).unwrap();
    let undone = undo_notebook(&root, &mut history).unwrap();
    assert_eq!(undone.snapshot.blocks[0].bytes, b"$ E = m c^2 $");
    assert_eq!(fs::read(&ink).unwrap(), canonical);
}
