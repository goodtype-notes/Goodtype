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

fn other_ink(observed: &NotebookSnapshot) -> Vec<u8> {
    let mut layer = observed.ink_layers[0].clone();
    layer.strokes[0].points[0].x = 5.0;
    crate::ink_codec::encode(&layer).unwrap()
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

type Save = fn(&NotebookSnapshot) -> PageDelta;
type Outside = fn(&Path, &NotebookSnapshot);

/// An outside writer that changes a file the save reads — the target it rewrites or a dependency
/// it leaves alone — after the page was loaded or after the intent was synced. The save must
/// refuse, keep the outside bytes, publish nothing and leave the edit available for a retry.
#[test]
fn outside_edits_during_a_save_are_conflicts_and_survive() {
    let cases: [(&str, Save, &str, Outside); 5] = [
        ("changed target", typst_edit, BLOCK, |path, _| {
            fs::write(path, "$ outside $").unwrap()
        }),
        (
            "unchanged ink, same-size binary edit",
            typst_edit,
            INK,
            |path, observed| fs::write(path, other_ink(observed)).unwrap(),
        ),
        (
            "unchanged ink, atomic replacement",
            typst_edit,
            INK,
            |path, observed| replace_atomically(path, &other_ink(observed)),
        ),
        ("unchanged Typst source", stroke_move, BLOCK, |path, _| {
            fs::write(path, "$ outside $").unwrap()
        }),
        (
            "manifest",
            typst_edit,
            layout::MANIFEST,
            |path, observed| {
                let mut manifest = observed.manifest.clone();
                manifest.title = "Renamed outside".into();
                fs::write(path, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap()
            },
        ),
    ];
    for stage in ["loaded", "intent-synced"] {
        for (name, save, relative, outside) in cases {
            let label = format!("{name} after {stage}");
            let (_temporary, root) = notebook();
            let mut history = NotebookHistory::default();
            let initial = observe_notebook(&root, &mut history).unwrap();
            // An undo step exists, so the test can prove it is not replayed over the outside edit.
            let observed = commit_page_delta(&root, &mut history, stroke_move(&initial))
                .unwrap()
                .snapshot;
            let path = root.join(relative);
            let edited = observed.clone();
            let target = path.clone();
            let _hook = Hooked::set(move |reached| {
                if reached == stage {
                    outside(&target, &edited);
                }
                Ok(())
            });
            let result = commit_page_delta(&root, &mut history, save(&observed));
            checkpoint::clear();
            let outside_bytes = fs::read(&path).unwrap();

            let error = result
                .err()
                .unwrap_or_else(|| panic!("{label}: acknowledged"));
            assert!(
                error.to_string().contains("external change"),
                "{label}: {error}"
            );
            assert_eq!(page_revision(&root), observed.page.revision, "{label}");
            assert!(
                !root.join(layout::PENDING_TRANSACTION).exists(),
                "{label}: intent left behind"
            );
            assert!(
                !root.join(layout::RECOVERY_DIR).exists(),
                "{label}: nothing was published, so nothing needs recovering"
            );
            // The stacks describe a page that is no longer on disk.
            assert!(undo_notebook(&root, &mut history).is_err(), "{label}");

            // A fresh session sees the outside bytes, and the edit can be retried on them.
            let mut fresh = NotebookHistory::default();
            let reopened = observe_notebook(&root, &mut fresh).unwrap();
            assert_eq!(fs::read(&path).unwrap(), outside_bytes, "{label}");
            assert_eq!(reopened.page.revision, observed.page.revision, "{label}");
            let retried = commit_page_delta(&root, &mut fresh, save(&reopened)).unwrap();
            assert_eq!(
                retried.snapshot.page.revision,
                observed.page.revision + 1,
                "{label}"
            );
        }
    }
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

/// A save stopped after its intent was synced, followed by an outside edit to a file it touches,
/// must not let the next open replay or roll back over that edit. The outside bytes stay, the
/// save's own writes are resolved, and the intent stays available as a recovery candidate.
#[test]
fn recovery_never_replays_over_an_outside_edit() {
    let stages = [
        ("intent-synced", false),
        ("published:ink/page-001-layer-001.ink", false),
        ("published:pages/page-001.json", true),
    ];
    for (stage, committed) in stages {
        let (_temporary, root) = notebook();
        let mut history = NotebookHistory::default();
        let observed = observe_notebook(&root, &mut history).unwrap();
        let block = root.join(BLOCK);
        let _hook = Hooked::set(move |reached| {
            if reached == stage {
                fs::write(&block, "$ outside $").unwrap();
                return Err(crash());
            }
            Ok(())
        });
        let result = commit_page_delta(&root, &mut history, stroke_move_and_typst_edit(&observed));
        checkpoint::clear();
        assert!(result.is_err(), "{stage}");

        let mut fresh = NotebookHistory::default();
        let reopened = observe_notebook(&root, &mut fresh);
        assert_eq!(
            fs::read(root.join(BLOCK)).unwrap(),
            b"$ outside $",
            "{stage}: the outside edit was replaced"
        );
        assert!(!root.join(layout::PENDING_TRANSACTION).exists(), "{stage}");
        let archived = list_recovery_candidates(&root).unwrap();
        assert_eq!(archived.len(), 1, "{stage}: the intent must stay available");
        assert!(archived[0].error.is_none(), "{stage}");
        let reopened = reopened.unwrap();
        let expected = if committed {
            observed.page.revision + 1
        } else {
            observed.page.revision
        };
        assert_eq!(reopened.page.revision, expected, "{stage}");
        let moved = observed.ink_layers[0].strokes[0].transform.translate_x + 12.0;
        let x = reopened.ink_layers[0].strokes[0].transform.translate_x;
        assert_eq!(
            x == moved,
            committed,
            "{stage}: ink follows the commit point"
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

/// Whether a save reuses loaded ink bytes or encodes the layer, the file on disk is the codec's
/// exact output for the confirmed snapshot, binary64 bits included, and the confirmed fingerprint
/// is what the next save finds on disk.
#[test]
fn reused_and_encoded_ink_are_the_codec_bytes_of_the_confirmed_state() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("notebook");
    let mut fixture = snapshot();
    let point = &mut fixture.ink_layers[0].strokes[0].points[0];
    point.x = -0.0;
    point.time_ms = f64::from_bits(1);
    point.pressure = f64::from_bits(0x3fe0_0000_0000_0001);
    create_notebook(&root, &fixture).unwrap();
    let mut history = NotebookHistory::default();
    let mut current = observe_notebook(&root, &mut history).unwrap();
    let appended = |snapshot: &NotebookSnapshot| {
        let mut stroke = snapshot.ink_layers[0].strokes[0].clone();
        stroke.id = format!("added-{}", snapshot.page.revision);
        let mut strokes = snapshot.ink_layers[0]
            .strokes
            .iter()
            .map(|stroke| serde_json::json!({ "kind": "reuse", "id": stroke.id }))
            .collect::<Vec<_>>();
        strokes.push(serde_json::json!({ "kind": "put", "stroke": stroke }));
        delta(snapshot, serde_json::json!(strokes), serde_json::json!([]))
    };
    let source_edit = |snapshot: &NotebookSnapshot| {
        let strokes = snapshot.ink_layers[0]
            .strokes
            .iter()
            .map(|stroke| serde_json::json!({ "kind": "reuse", "id": stroke.id }))
            .collect::<Vec<_>>();
        let source = format!("$ x = {} $", snapshot.page.revision);
        delta(
            snapshot,
            serde_json::json!(strokes),
            serde_json::json!([{ "path": BLOCK, "bytes": source.as_bytes() }]),
        )
    };
    let steps: [&dyn Fn(&NotebookSnapshot) -> PageDelta; 4] =
        [&source_edit, &stroke_move, &appended, &source_edit];
    for step in steps {
        current = commit_page_delta(&root, &mut history, step(&current))
            .unwrap()
            .snapshot;
        let on_disk = fs::read(root.join(INK)).unwrap();
        assert_eq!(
            on_disk,
            crate::ink_codec::encode(&current.ink_layers[0]).unwrap()
        );
        assert_eq!(
            current.ink_layers[0].strokes[0].points[0].time_ms.to_bits(),
            1
        );
        assert!(
            current.ink_layers[0].strokes[0].points[0]
                .x
                .is_sign_negative()
        );
    }
    for _ in 0..4 {
        undo_notebook(&root, &mut history).unwrap();
    }
    assert_eq!(
        fs::read(root.join(INK)).unwrap(),
        crate::ink_codec::encode(&fixture.ink_layers[0]).unwrap()
    );
    for _ in 0..4 {
        redo_notebook(&root, &mut history).unwrap();
    }
    let reopened = open_notebook(&root).unwrap();
    assert_eq!(reopened.ink_layers[0].strokes.len(), 2);
    commit_page_delta(&root, &mut history, source_edit(&reopened)).unwrap();
}

/// A save that leaves ink untouched stages that layer once (envelope version 3), while a save
/// that changes ink stages both images (version 2). Either interrupted intent rolls back exactly.
#[test]
fn untouched_ink_is_staged_once_and_still_recovers() {
    for (save, version) in [(typst_edit as fn(&_) -> _, 3_u32), (stroke_move, 2)] {
        let (_temporary, root) = notebook();
        let mut history = NotebookHistory::default();
        let observed = observe_notebook(&root, &mut history).unwrap();
        let ink = fs::read(root.join(INK)).unwrap();
        let before = super::fixtures::tree_bytes(&root);
        let pending = root.join(layout::PENDING_TRANSACTION);
        let staged = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let seen = staged.clone();
        let _hook = Hooked::set(move |reached| {
            if reached == "intent-synced" {
                *seen.borrow_mut() = fs::read(&pending).unwrap();
                return Err(crash());
            }
            Ok(())
        });
        assert!(commit_page_delta(&root, &mut history, save(&observed)).is_err());
        checkpoint::clear();
        let staged = staged.borrow();
        assert_eq!(
            u32::from_le_bytes(staged[8..12].try_into().unwrap()),
            version
        );
        let ink_copies = staged
            .windows(ink.len())
            .filter(|window| *window == ink)
            .count();
        assert_eq!(ink_copies, 1, "the previous image is staged exactly once");
        // Version 3 ends with that one image, shared by both sides; version 2 ends with the
        // candidate's changed image.
        assert_eq!(staged.ends_with(&ink), version == 3);

        let reopened = observe_notebook(&root, &mut NotebookHistory::default()).unwrap();
        assert_eq!(reopened.page.revision, observed.page.revision);
        let after = super::fixtures::tree_bytes(&root);
        for relative in [BLOCK, INK, PAGE] {
            let key = relative.replace('/', std::path::MAIN_SEPARATOR_STR);
            assert_eq!(after[&key], before[&key], "{relative}");
        }
    }
}

/// The page as it is after its Typst block was removed and saved; the source file stays on disk.
fn commit_without_block(root: &Path, history: &mut NotebookHistory) -> NotebookSnapshot {
    let observed = observe_notebook(root, history).unwrap();
    let mut removed = observed.clone();
    removed
        .page
        .objects
        .retain(|object| !matches!(object, crate::PageObject::Typst { .. }));
    removed.page.reading_order.retain(|id| id != "typst-001");
    removed.page.objects[0].fields_mut().reading_order = 0;
    removed.blocks.clear();
    commit_notebook(root, history, removed).unwrap();
    observed
}

/// Undo brings back a source the current page no longer references. An outside edit made to it
/// meanwhile is a conflict, never something the retained bytes silently replace.
#[test]
fn undo_keeps_an_outside_edit_to_a_removed_blocks_source() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("notebook");
    create_notebook(&root, &snapshot()).unwrap();
    let mut history = NotebookHistory::default();
    commit_without_block(&root, &mut history);
    fs::write(root.join(BLOCK), "$ outside $").unwrap();

    let error = undo_notebook(&root, &mut history).unwrap_err();
    assert!(
        matches!(error, StorageError::ExternalChange(_)),
        "{error:?}"
    );
    assert_eq!(fs::read(root.join(BLOCK)).unwrap(), b"$ outside $");
    assert_eq!(
        open_notebook(&root).unwrap().page.revision,
        2,
        "nothing was published"
    );
}

/// Goodtype's own later write to the same path (a new block reusing the number) is not an
/// outside edit, so undoing back past it still restores the original source.
#[test]
fn undo_restores_a_removed_source_that_goodtype_itself_reused() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("notebook");
    create_notebook(&root, &snapshot()).unwrap();
    let mut history = NotebookHistory::default();
    let mut readded = commit_without_block(&root, &mut history);
    readded.page.revision = 2;
    readded.blocks[0].bytes = b"$ new $".to_vec();
    commit_notebook(&root, &mut history, readded).unwrap();

    undo_notebook(&root, &mut history).unwrap();
    let restored = undo_notebook(&root, &mut history).unwrap();
    assert_eq!(restored.snapshot.blocks[0].bytes, b"$ F = m a $");
    assert_eq!(fs::read(root.join(BLOCK)).unwrap(), b"$ F = m a $");
}

/// A calculation write is built from the document it loaded. An outside replacement of the
/// shared `.ipynb` after that load is a conflict, not the base the older candidate lands on.
#[test]
fn calculation_writes_refuse_an_outside_edit_made_after_their_load() {
    type Write = fn(&Path, &NotebookSnapshot) -> Result<(), StorageError>;
    let cases: [(&str, Write); 2] = [
        ("cell edit", |root, page| {
            edit_calculation(
                root,
                &page.page.id,
                &mut CalculationHistory::default(),
                CellOperation::Rename {
                    title: "Renamed".into(),
                },
                "2026-12-09T10:01:00Z",
            )
            .map(|_| ())
        }),
        ("continuation", |root, page| {
            create_calculation_page(
                root,
                "2026-12-09T10:01:00Z",
                &PagePosition::Last,
                "Part two",
                Some(&page.page.id),
            )
            .map(|_| ())
        }),
    ];
    for (name, write) in cases {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("notebook");
        create_notebook(&root, &snapshot()).unwrap();
        let page = create_calculation_page(
            &root,
            "2026-12-09T10:00:00Z",
            &PagePosition::Last,
            "Task",
            None,
        )
        .unwrap();
        let source = root.join(&page.calculations[0].path);
        let mut outside = fs::read(&source).unwrap();
        outside.extend_from_slice(b"\n");
        let expected = outside.clone();
        let target = source.clone();
        let _hook = Hooked::set(move |stage| {
            if stage == "loaded" {
                fs::write(&target, &outside).unwrap();
            }
            Ok(())
        });

        let error = write(&root, &page).unwrap_err();
        assert!(
            matches!(error, StorageError::ExternalChange(_)),
            "{name}: {error:?}"
        );
        assert_eq!(fs::read(&source).unwrap(), expected, "{name}");
    }
}

/// Removing the recovery intent can fail after the revision is published, for instance while
/// another process holds the file open without delete sharing. The revision is committed, so the
/// save reports success and records its undo step; the leftover intent resolves as committed
/// once the file can be removed, and the session keeps saving.
#[test]
fn a_failed_intent_cleanup_after_publication_still_acknowledges_the_save() {
    use std::{cell::RefCell, rc::Rc};
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("notebook");
    create_notebook(&root, &snapshot()).unwrap();
    let mut history = NotebookHistory::default();
    let mut changed = observe_notebook(&root, &mut history).unwrap();
    changed.page.objects[1].fields_mut().x = 144.0;

    let intent = root.join(layout::PENDING_TRANSACTION);
    let held = Rc::new(RefCell::new(None));
    let hook = (intent.clone(), held.clone());
    let guard = Hooked::set(move |stage| {
        if stage == format!("published:{}", layout::MANIFEST) {
            let (intent, held) = &hook;
            *held.borrow_mut() = Some(fs::read(intent).unwrap());
            fs::remove_file(intent).unwrap();
            // A directory in its place makes the removal fail on every platform.
            fs::create_dir(intent).unwrap();
        }
        Ok(())
    });
    let committed = commit_notebook(&root, &mut history, changed).unwrap();
    drop(guard);
    assert_eq!(committed.snapshot.page.revision, 2);
    assert!(committed.can_undo);

    // The lock clears and leaves the intent behind.
    fs::remove_dir(&intent).unwrap();
    fs::write(&intent, held.borrow().as_ref().unwrap()).unwrap();
    let mut next = committed.snapshot.clone();
    next.page.objects[1].fields_mut().x = 200.0;
    let next = commit_notebook(&root, &mut history, next).unwrap();
    assert_eq!(next.snapshot.page.revision, 3);
    assert!(!intent.exists());
    let undone = undo_notebook(&root, &mut history).unwrap();
    assert_eq!(undone.snapshot.page.objects[1].fields().x, 144.0);
}
