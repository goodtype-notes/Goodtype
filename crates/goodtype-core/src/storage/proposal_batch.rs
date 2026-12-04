// Copy-on-write publication: no referenced page or source changes before the manifest switch.
fn structure_page_hash(snapshot: &NotebookSnapshot) -> Result<u64, StorageError> {
    Ok(fingerprint_files(&[(
        "page",
        &serde_json::to_vec(&(
            &snapshot.page,
            &snapshot.blocks,
            &snapshot.ink_layers,
            &snapshot.assets,
        ))?,
    )]))
}

fn check_structure_guards(
    root: &Path,
    manifest: &NotebookManifest,
    guards: &std::collections::BTreeMap<String, u64>,
) -> Result<(), StorageError> {
    for (id, expected) in guards {
        let snapshot = load_page(root, manifest.clone(), id)?;
        if structure_page_hash(&snapshot)? != *expected {
            return Err(StorageError::ExternalChange(
                "a batch target changed; preserve it before changing batch history".into(),
            ));
        }
    }
    Ok(())
}

/// Atomically publish reviewed ordinary-page changes, with one guarded structure undo step.
/// The caller serializes notebook access and supplies freshly opened, locally modified snapshots.
pub fn commit_typst_batch(
    selected_root: &Path,
    active_page_id: &str,
    candidates: Vec<(NotebookSnapshot, super::ProposalBase)>,
    history: &mut NotebookStructureHistory,
) -> Result<StructureHistoryResult, StorageError> {
    if candidates.is_empty() || candidates.len() > 20 {
        return invalid("invalid batch page count");
    }
    let mut guard = ManifestGuard::read(selected_root)?;
    let root = guard.root().to_path_buf();
    observe_structure(&root, active_page_id, history)?;
    let original_manifest = guard.manifest.clone();
    let mut previous_guards = std::collections::BTreeMap::new();
    let mut staged = Vec::new();
    let mut ids = HashSet::new();
    for (mut candidate, base) in candidates {
        if !ids.insert(candidate.page.id.clone()) || candidate.page.calculation.is_some() {
            return invalid("duplicate or computational batch target");
        }
        let previous = load_page(&root, original_manifest.clone(), &candidate.page.id)?;
        super::check_proposal_base(&root, &previous, &base)?;
        if candidate.page.revision != previous.page.revision
            || serde_json::to_vec(&candidate.manifest)? != serde_json::to_vec(&previous.manifest)?
        {
            return invalid("batch candidate is not based on the current page");
        }
        previous_guards.insert(previous.page.id.clone(), structure_page_hash(&previous)?);
        candidate.page.revision = candidate
            .page
            .revision
            .checked_add(1)
            .ok_or_else(|| invalid_error("page revision overflow"))?;
        // Rewrite only changed/new Typst sources. Other original files remain shared.
        for object in &mut candidate.page.objects {
            let path = match object {
                crate::PageObject::Typst { source_path, .. }
                | crate::PageObject::PageTypst { source_path, .. } => source_path,
                _ => continue,
            };
            let file = candidate
                .blocks
                .iter_mut()
                .find(|f| f.path == *path)
                .ok_or_else(|| invalid_error("missing batch source"))?;
            if previous
                .blocks
                .iter()
                .any(|old| old.path == file.path && old.bytes == file.bytes)
            {
                continue;
            }
            let mut n = 0;
            let fresh = loop {
                let name = format!(
                    "blocks/batch-{}-{}-{n}.typ",
                    staged.len(),
                    candidate.page.revision
                );
                if !root.join(&name).exists() {
                    break name;
                }
                n += 1;
            };
            file.path = fresh.clone();
            *path = fresh;
            write_new(&root, &file.path, &file.bytes)?;
        }
        let mut n = 0;
        let page_path = loop {
            let path = format!(
                "pages/batch-{}-{}-{n}.json",
                staged.len(),
                candidate.page.revision
            );
            if !root.join(&path).exists() {
                break path;
            }
            n += 1;
        };
        guard
            .manifest
            .pages
            .iter_mut()
            .find(|p| p.id == candidate.page.id)
            .ok_or_else(|| invalid_error("missing batch page"))?
            .path = page_path;
        staged.push(candidate);
    }
    for candidate in &mut staged {
        candidate.manifest = guard.manifest.clone();
        validate_snapshot(&root, candidate)?;
        let reference = candidate
            .manifest
            .pages
            .iter()
            .find(|p| p.id == candidate.page.id)
            .unwrap();
        write_new(
            &root,
            &reference.path,
            &json_bytes(&candidate.page, true, MAX_JSON_BYTES)?,
        )?;
    }
    // Recheck target bytes as well as the manifest after all staging and before publication.
    let previous_manifest = history.current.as_ref().unwrap().manifest.clone();
    check_structure_guards(&root, &previous_manifest, &previous_guards)?;
    let mut next_guards = std::collections::BTreeMap::new();
    for candidate in &staged {
        next_guards.insert(
            candidate.page.id.clone(),
            structure_page_hash(&load_page(
                &root,
                guard.manifest.clone(),
                &candidate.page.id,
            )?)?,
        );
    }
    let snapshot = load_page(&root, guard.manifest.clone(), active_page_id)?;
    let fingerprint = manifest_fingerprint_bytes(&guard.manifest)?;
    guard.commit("applying a reviewed batch")?;
    let mut previous = history.current.take().unwrap();
    previous.guarded_pages.extend(previous_guards);
    push_structure(&mut history.undo, previous);
    history.redo.clear();
    history.current = Some(StructureSnapshot {
        manifest: snapshot.manifest.clone(),
        active_page_id: active_page_id.into(),
        guarded_pages: next_guards,
    });
    history.current_manifest_bytes = Some(fingerprint);
    Ok(structure_result(snapshot, history))
}

#[cfg(test)]
mod batch_tests {
    use super::*;
    use crate::storage::{duplicate_page, fixtures::snapshot, proposal_base};
    fn setup() -> (tempfile::TempDir, PathBuf, Vec<NotebookSnapshot>) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("book");
        create_notebook(&root, &snapshot()).unwrap();
        let first = open_notebook(&root).unwrap();
        let second = duplicate_page(&root, &first.page.id, "2026-12-04").unwrap();
        let first = open_page(&root, &first.page.id).unwrap();
        (temp, root, vec![first, second])
    }
    fn candidates(
        root: &Path,
        pages: &[NotebookSnapshot],
    ) -> Vec<(NotebookSnapshot, super::super::ProposalBase)> {
        pages
            .iter()
            .map(|p| {
                let base = proposal_base(
                    root,
                    p,
                    &p.page
                        .objects
                        .iter()
                        .map(|o| o.fields().id.clone())
                        .collect::<Vec<_>>(),
                )
                .unwrap();
                let mut changed = p.clone();
                changed.blocks[0].bytes = b"Reviewed change".to_vec();
                (changed, base)
            })
            .collect()
    }
    #[test]
    fn batch_publishes_all_pages_and_undo_redo_restores_exact_sources() {
        let (_temp, root, pages) = setup();
        let mut history = NotebookStructureHistory::default();
        commit_typst_batch(
            &root,
            &pages[0].page.id,
            candidates(&root, &pages),
            &mut history,
        )
        .unwrap();
        for p in &pages {
            assert_eq!(
                open_page(&root, &p.page.id).unwrap().blocks[0].bytes,
                b"Reviewed change"
            );
        }
        undo_structure(&root, "2026-12-04", &mut history).unwrap();
        for p in &pages {
            assert_eq!(
                open_page(&root, &p.page.id).unwrap().blocks[0].bytes,
                p.blocks[0].bytes
            );
        }
        redo_structure(&root, "2026-12-04", &mut history).unwrap();
        for p in &pages {
            assert_eq!(
                open_page(&root, &p.page.id).unwrap().blocks[0].bytes,
                b"Reviewed change"
            );
        }
    }
    #[test]
    fn stale_batch_leaves_every_referenced_page_unchanged() {
        let (_temp, root, pages) = setup();
        let mut inputs = candidates(&root, &pages);
        inputs[1].1.objects.values_mut().for_each(|h| *h ^= 1);
        let before = std::fs::read(root.join(layout::MANIFEST)).unwrap();
        assert!(
            commit_typst_batch(
                &root,
                &pages[0].page.id,
                inputs,
                &mut NotebookStructureHistory::default()
            )
            .is_err()
        );
        assert_eq!(std::fs::read(root.join(layout::MANIFEST)).unwrap(), before);
        for p in &pages {
            assert_eq!(
                open_page(&root, &p.page.id).unwrap().blocks[0].bytes,
                p.blocks[0].bytes
            );
        }
    }
    #[test]
    fn undo_and_redo_reject_changed_target_versions() {
        let (_temp, root, pages) = setup();
        let mut history = NotebookStructureHistory::default();
        commit_typst_batch(
            &root,
            &pages[0].page.id,
            candidates(&root, &pages),
            &mut history,
        )
        .unwrap();
        let current = open_page(&root, &pages[1].page.id).unwrap();
        std::fs::write(root.join(&current.blocks[0].path), b"External edit").unwrap();
        assert!(undo_structure(&root, "2026-12-04", &mut history).is_err());
        std::fs::write(root.join(&current.blocks[0].path), b"Reviewed change").unwrap();
        undo_structure(&root, "2026-12-04", &mut history).unwrap();
        std::fs::write(root.join(&current.blocks[0].path), b"External edit").unwrap();
        assert!(redo_structure(&root, "2026-12-04", &mut history).is_err());
    }
}
