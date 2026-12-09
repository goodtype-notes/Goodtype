//! Undo, redo, and the guarantee that a commit lands on the revision it was made against.
//!
//! The stacks hold whole page snapshots. They stay replayable only while the page on disk is
//! still the one they were built from, which is what the recorded revision and fingerprint
//! establish — any disagreement drops both stacks rather than writing over someone else's work.

use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

use serde::Serialize;

use super::{
    HISTORY_BYTES_LIMIT, HISTORY_LIMIT, NotebookSnapshot, StorageError,
    files::{fingerprint_files, read_limited},
    invalid_error,
    pages::*,
    paths::*,
    validate::{raise_schema_version, validate_page_bundle_versions},
    write::*,
};

#[derive(Debug)]
struct HistoryEntry {
    snapshot: NotebookSnapshot,
    bytes: usize,
}

#[derive(Debug, Default)]
pub struct NotebookHistory {
    undo: Vec<HistoryEntry>,
    redo: Vec<HistoryEntry>,
    undo_bytes: usize,
    redo_bytes: usize,
    current_page_id: Option<String>,
    current_revision: Option<u64>,
    current_fingerprint: Option<u64>,
    last_commit: Option<std::time::Instant>,
    /// Hash of the bytes this session last loaded or wrote at each Typst and calculation source.
    /// A source the page stops referencing stays on disk; undo may bring it back only over these.
    known_sources: HashMap<String, u64>,
}

impl NotebookHistory {
    /// A closed notebook drops its observed page histories.
    pub fn observes(&self, page_id: &str) -> bool {
        self.current_page_id.as_deref() == Some(page_id)
    }

    /// Adopt `snapshot` as the state the next operation is checked against.
    ///
    /// The three fields move together or not at all: a page ID without its matching fingerprint
    /// would let a stale commit through. Setting them by hand at each call site is what made that
    /// possible, so it is no longer possible.
    fn record(&mut self, snapshot: &NotebookSnapshot, fingerprint: u64) {
        self.current_page_id = Some(snapshot.page.id.clone());
        self.current_revision = Some(snapshot.page.revision);
        self.current_fingerprint = Some(fingerprint);
        for file in snapshot.blocks.iter().chain(&snapshot.calculations) {
            self.known_sources
                .insert(file.path.clone(), source_hash(&file.path, &file.bytes));
        }
    }

    /// Land a new revision: undo returns to `previous` if it fits, or stops at this commit.
    /// A fresh commit makes anything that was redoable unreachable.
    ///
    /// Commit and recovery-restore both do exactly this, so they do it through one method rather
    /// than each reaching into the stacks.
    pub(crate) fn advance(&mut self, previous: NotebookSnapshot, saved: &Saved) {
        push_history(
            &mut self.undo,
            &mut self.undo_bytes,
            previous.without_assets(),
            Some(&saved.previous_ink_bytes),
        );
        self.redo.clear();
        self.redo_bytes = 0;
        self.last_commit = Some(std::time::Instant::now());
        self.record(&saved.snapshot, saved.fingerprint);
    }

    /// Previous state and timing of the latest retained user edit on this revision.
    pub fn amendment_base(
        &self,
        revision: u64,
        base_revision: u64,
    ) -> Option<(&NotebookSnapshot, std::time::Instant)> {
        if self.current_revision != Some(revision) || !self.redo.is_empty() {
            return None;
        }
        let base = self
            .undo
            .iter()
            .rev()
            .find(|entry| entry.snapshot.page.revision == base_revision)
            .or_else(|| self.undo.last())?;
        Some((&base.snapshot, self.last_commit?))
    }

    /// Drop both stacks. They describe a page that is no longer the one on disk, so replaying
    /// either would write over whatever replaced it.
    pub(crate) fn forget(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.undo_bytes = 0;
        self.redo_bytes = 0;
        self.last_commit = None;
        self.known_sources.clear();
    }

    fn describes(&self, snapshot: &NotebookSnapshot, fingerprint: u64) -> bool {
        self.current_page_id.as_deref() == Some(snapshot.page.id.as_str())
            && self.current_revision == Some(snapshot.page.revision)
            && self.current_fingerprint == Some(fingerprint)
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryResult {
    pub snapshot: NotebookSnapshot,
    pub can_undo: bool,
    pub can_redo: bool,
}

/// Observe the first page for tests and the ink storage benchmark.
pub fn observe_notebook(
    selected_root: &Path,
    history: &mut NotebookHistory,
) -> Result<NotebookSnapshot, StorageError> {
    let (snapshot, loaded) = open_loaded(selected_root, None)?;
    observe_snapshot(history, snapshot, &loaded)
}

pub fn observe_page(
    selected_root: &Path,
    page_id: &str,
    history: &mut NotebookHistory,
) -> Result<NotebookSnapshot, StorageError> {
    observe_page_loaded(selected_root, page_id, history).map(|(snapshot, _)| snapshot)
}

/// Observe a page and keep the bytes it was loaded from for a write that follows.
pub(crate) fn observe_page_loaded(
    selected_root: &Path,
    page_id: &str,
    history: &mut NotebookHistory,
) -> Result<(NotebookSnapshot, LoadedFiles), StorageError> {
    let (snapshot, loaded) = open_loaded(selected_root, Some(page_id))?;
    let snapshot = observe_snapshot(history, snapshot, &loaded)?;
    Ok((snapshot, loaded))
}

/// Observe a page and report its undo/redo availability. Used when focus moves between pages so
/// the frontend can target the viewed page and show its real history state. A page's history is
/// preserved across focus changes as long as its files are unchanged, so returning to a page you
/// edited keeps its undo stack.
pub fn focus_page(
    selected_root: &Path,
    page_id: &str,
    history: &mut NotebookHistory,
) -> Result<HistoryResult, StorageError> {
    let snapshot = observe_page(selected_root, page_id, history)?;
    Ok(history_result(snapshot, history))
}

fn observe_snapshot(
    history: &mut NotebookHistory,
    snapshot: NotebookSnapshot,
    loaded: &LoadedFiles,
) -> Result<NotebookSnapshot, StorageError> {
    let fingerprint = loaded.fingerprint()?;
    // A page that is not the one the stacks were built against — or one whose files moved since —
    // makes those stacks unreplayable.
    if !history.describes(&snapshot, fingerprint) {
        history.forget();
    }
    history.record(&snapshot, fingerprint);
    Ok(snapshot)
}

pub fn commit_notebook(
    selected_root: &Path,
    history: &mut NotebookHistory,
    snapshot: NotebookSnapshot,
) -> Result<HistoryResult, StorageError> {
    commit_notebook_with_precondition(selected_root, history, snapshot, None)
}

/// Commit a normal page change only if it can be undone.
pub fn commit_notebook_with_undo(
    selected_root: &Path,
    history: &mut NotebookHistory,
    snapshot: NotebookSnapshot,
) -> Result<HistoryResult, StorageError> {
    commit_notebook_inner(selected_root, history, snapshot, None, true)
}

/// Apply a symbol endpoint against the revision the user started dragging from.
pub fn commit_group_stretch(
    selected_root: &Path,
    history: &mut NotebookHistory,
    request: &crate::stretch::StretchRequest,
) -> Result<HistoryResult, StorageError> {
    let root = canonical_root(selected_root)?;
    let (current, loaded) = open_loaded(&root, Some(&request.page_id))?;
    if current.page.revision != request.revision {
        return Err(StorageError::RevisionConflict {
            expected: request.revision,
            found: current.page.revision,
        });
    }
    ensure_current(history, &current, &loaded, request.revision)?;
    if current.page.calculation.is_some() {
        return Err(invalid_error(
            "computational pages use calculation transactions",
        ));
    }
    let mut snapshot = current.clone();
    if !crate::stretch::apply(&mut snapshot.page.objects, request).map_err(invalid_error)? {
        return Ok(history_result(current, history));
    }
    snapshot
        .manifest
        .modified_at
        .clone_from(&request.modified_at);
    commit_current_with_precondition(
        &root,
        history,
        (current, &loaded),
        &HashSet::new(),
        snapshot,
        None,
        true,
    )
}

/// Caller must hold the notebook lock throughout this operation.
pub fn commit_notebook_with_precondition(
    selected_root: &Path,
    history: &mut NotebookHistory,
    snapshot: NotebookSnapshot,
    precondition: Option<super::ProposalPrecondition>,
) -> Result<HistoryResult, StorageError> {
    commit_notebook_inner(selected_root, history, snapshot, precondition, false)
}

fn commit_notebook_inner(
    selected_root: &Path,
    history: &mut NotebookHistory,
    snapshot: NotebookSnapshot,
    precondition: Option<super::ProposalPrecondition>,
    require_undo: bool,
) -> Result<HistoryResult, StorageError> {
    let root = canonical_root(selected_root)?;
    let (current, loaded) = open_loaded(selected_root, Some(&snapshot.page.id))?;
    if current.page.calculation.is_some() {
        return Err(invalid_error(
            "computational pages use calculation transactions",
        ));
    }
    ensure_current(history, &current, &loaded, snapshot.page.revision)?;
    commit_current_with_precondition(
        &root,
        history,
        (current, &loaded),
        &HashSet::new(),
        snapshot,
        precondition,
        require_undo,
    )
}

/// `untouched_ink` names layers the change reused unaltered; see [`save_and_return`].
pub(super) fn commit_current_with_precondition(
    root: &Path,
    history: &mut NotebookHistory,
    (current, loaded): (NotebookSnapshot, &LoadedFiles),
    untouched_ink: &HashSet<String>,
    snapshot: NotebookSnapshot,
    precondition: Option<super::ProposalPrecondition>,
    require_undo: bool,
) -> Result<HistoryResult, StorageError> {
    if let Some(condition) = &precondition {
        super::check_proposal_base(root, &current, &condition.base)?;
    }
    let mut snapshot = prepared(&current, snapshot)?;
    snapshot.page.revision = next_revision(&current)?;
    if (require_undo
        || precondition
            .as_ref()
            .is_some_and(|condition| condition.require_retained_history))
        && !history_preflight(history, &current, &snapshot)
    {
        return Err(StorageError::HistoryNotRetained);
    }
    let saved = saved_or_forget(
        history,
        save_and_return(root, &current, loaded, untouched_ink, snapshot),
    )?;
    history.advance(current, &saved);
    Ok(history_result(saved.snapshot, history))
}

/// A save that found an outside change after the page was loaded leaves the stacks describing a
/// page that is no longer on disk, exactly as a failed fingerprint check does.
pub(crate) fn saved_or_forget(
    history: &mut NotebookHistory,
    result: Result<Saved, StorageError>,
) -> Result<Saved, StorageError> {
    if let Err(StorageError::ExternalChange(_)) = &result {
        history.forget();
    }
    result
}

/// What every page write does to a candidate before it lands on `current`: refs cleanup, version
/// checks, the notebook's own manifest and the schema the content needs.
fn prepared(
    current: &NotebookSnapshot,
    mut snapshot: NotebookSnapshot,
) -> Result<NotebookSnapshot, StorageError> {
    // A deleted object leaves every `refs` list in the same commit (ADR 0046).
    let kept = snapshot
        .page
        .objects
        .iter()
        .map(|object| object.fields().id.clone())
        .collect::<std::collections::HashSet<_>>();
    let deleted = current
        .page
        .objects
        .iter()
        .map(|object| object.fields().id.as_str())
        .filter(|id| !kept.contains(*id))
        .collect::<std::collections::HashSet<_>>();
    crate::addon_data::remove_refs(&mut snapshot.page.objects, &deleted);
    crate::stretch::reconcile(&current.page.objects, &mut snapshot.page.objects);
    validate_page_bundle_versions(&snapshot)?;
    // A preloaded neighbouring page may carry a timestamp from before another page saved.
    // Keep the current manifest and only advance its bookkeeping time.
    let requested_modified_at = snapshot.manifest.modified_at.clone();
    snapshot.manifest = current.manifest.clone();
    if requested_modified_at > snapshot.manifest.modified_at {
        snapshot.manifest.modified_at = requested_modified_at;
    }
    // A notebook rises to the version its content needs and never merely for being edited, so
    // this is the one place that can decide it: it holds both the notebook as it exists on disk
    // and the page about to be written. The manifest states the version and the page and its ink
    // layers move with it, so a partially upgraded notebook is not representable.
    raise_schema_version(&mut snapshot);
    Ok(snapshot)
}

/// Fold `snapshot` into the newest undo step instead of adding one (ADR 0046 reactions).
///
/// Only valid while that step is still the newest thing on the page: `snapshot` must be based on
/// the current revision, nothing may have been undone since, and there must be a step to amend.
/// Undo then returns to the state before the step, and redo to the amended state.
pub fn amend_notebook(
    selected_root: &Path,
    history: &mut NotebookHistory,
    snapshot: NotebookSnapshot,
) -> Result<HistoryResult, StorageError> {
    let root = canonical_root(selected_root)?;
    let (current, loaded) = open_loaded(selected_root, Some(&snapshot.page.id))?;
    if current.page.calculation.is_some() {
        return Err(invalid_error(
            "computational pages use calculation transactions",
        ));
    }
    ensure_current(history, &current, &loaded, snapshot.page.revision)?;
    if history.undo.is_empty() || !history.redo.is_empty() {
        return Err(invalid_error("there is no undo step to amend"));
    }
    let mut snapshot = prepared(&current, snapshot)?;
    snapshot.page.revision = next_revision(&current)?;
    let saved = saved_or_forget(
        history,
        save_and_return(&root, &current, &loaded, &HashSet::new(), snapshot),
    )?;
    history.record(&saved.snapshot, saved.fingerprint);
    Ok(history_result(saved.snapshot, history))
}

pub fn undo_notebook(
    selected_root: &Path,
    history: &mut NotebookHistory,
) -> Result<HistoryResult, StorageError> {
    restore_notebook(selected_root, history, true)
}

pub fn redo_notebook(
    selected_root: &Path,
    history: &mut NotebookHistory,
) -> Result<HistoryResult, StorageError> {
    restore_notebook(selected_root, history, false)
}

fn restore_notebook(
    selected_root: &Path,
    history: &mut NotebookHistory,
    undo: bool,
) -> Result<HistoryResult, StorageError> {
    let root = canonical_root(selected_root)?;
    let page_id = history
        .current_page_id
        .clone()
        .ok_or_else(|| invalid_error("page must be observed before undo or redo"))?;
    let (current, mut loaded) = open_loaded(&root, Some(&page_id))?;
    if current.page.calculation.is_some() {
        return Err(invalid_error("computational pages use calculation history"));
    }
    ensure_current(
        history,
        &current,
        &loaded,
        history.current_revision.unwrap_or(current.page.revision),
    )?;
    let mut target = if undo {
        history.undo.last()
    } else {
        history.redo.last()
    }
    .map(|entry| entry.snapshot.clone())
    .ok_or_else(|| StorageError::InvalidNotebook("nothing to undo or redo".into()))?;
    // Undo restores this page's content. Page ordering and the notebook-wide schema maximum may
    // have advanced since the entry was retained and must never be resurrected from old history.
    target.manifest = current.manifest.clone();
    target.page.revision = next_revision(&current)?;
    guard_returning_sources(&root, history, &current, &target, &mut loaded)?;
    let restored = saved_or_forget(
        history,
        save_and_return(&root, &current, &loaded, &HashSet::new(), target),
    )?;

    let lengths = Some(restored.previous_ink_bytes.as_slice());
    if undo {
        history.undo_bytes -= history.undo.pop().expect("checked undo entry").bytes;
        push_history(
            &mut history.redo,
            &mut history.redo_bytes,
            current.without_assets(),
            lengths,
        );
    } else {
        history.redo_bytes -= history.redo.pop().expect("checked redo entry").bytes;
        push_history(
            &mut history.undo,
            &mut history.undo_bytes,
            current.without_assets(),
            lengths,
        );
    }
    history.last_commit = None;
    history.record(&restored.snapshot, restored.fingerprint);
    Ok(history_result(restored.snapshot, history))
}

fn source_hash(path: &str, bytes: &[u8]) -> u64 {
    fingerprint_files(&[(path, bytes)])
}

/// Sources `target` references that `current` does not were left on disk when their objects
/// went, so the late guard of the save does not cover them. One that changed since this session
/// last loaded or wrote it is an outside edit and refuses the restore; the rest join the guarded
/// set so an edit landing during the save is refused as well.
fn guard_returning_sources(
    root: &Path,
    history: &mut NotebookHistory,
    current: &NotebookSnapshot,
    target: &NotebookSnapshot,
    loaded: &mut LoadedFiles,
) -> Result<(), StorageError> {
    let guarded = canonical_paths(current)?
        .into_iter()
        .map(|(path, _)| path)
        .collect::<HashSet<_>>();
    let returning = target
        .blocks
        .iter()
        .map(|file| (file, crate::SourceRole::Block))
        .chain(
            target
                .calculations
                .iter()
                .map(|file| (file, crate::SourceRole::Calculation)),
        )
        .filter(|(file, _)| !guarded.contains(&file.path));
    for (file, role) in returning {
        // An absent file has nothing to lose; the save creates it.
        let Ok(path) = resolve_existing(root, &file.path) else {
            continue;
        };
        let bytes = read_limited(path, role.max_bytes())?;
        if bytes != file.bytes
            && history.known_sources.get(&file.path) != Some(&source_hash(&file.path, &bytes))
        {
            history.forget();
            return Err(StorageError::ExternalChange(format!(
                "{} changed outside Goodtype; nothing was replaced, reopen the page before undoing",
                file.path
            )));
        }
        loaded.guard_also(file.path.clone(), role.max_bytes(), bytes);
    }
    Ok(())
}

/// The revision a write over `current` lands at. A stored page can carry any `u64`, so the
/// increment is checked and refuses before anything is staged instead of wrapping or panicking.
fn next_revision(current: &NotebookSnapshot) -> Result<u64, StorageError> {
    current
        .page
        .revision
        .checked_add(1)
        .ok_or_else(|| invalid_error("page revision overflow"))
}

/// `loaded` holds the bytes `current` was decoded from; their fingerprint is what must match.
pub(super) fn ensure_current(
    history: &mut NotebookHistory,
    current: &NotebookSnapshot,
    loaded: &LoadedFiles,
    expected: u64,
) -> Result<(), StorageError> {
    if history.current_page_id.as_deref() == Some(current.page.id.as_str())
        && current.page.revision == expected
        && history
            .current_revision
            .is_none_or(|revision| revision == current.page.revision)
    {
        let fingerprint = loaded.fingerprint()?;
        match history.current_fingerprint {
            Some(observed) if observed == fingerprint => return Ok(()),
            Some(_) => {
                history.forget();
                return Err(StorageError::ExternalChange(
                    "reopen the notebook before saving".into(),
                ));
            }
            None => {
                return Err(StorageError::InvalidNotebook(
                    "notebook must be observed before saving".into(),
                ));
            }
        }
    }
    history.forget();
    Err(StorageError::RevisionConflict {
        expected,
        found: current.page.revision,
    })
}

/// `ink_bytes` are the validated encoded lengths of `snapshot.ink_layers` when the write that
/// replaced it already established them.
fn push_history(
    stack: &mut Vec<HistoryEntry>,
    total: &mut usize,
    snapshot: NotebookSnapshot,
    ink_bytes: Option<&[usize]>,
) {
    push_history_bounded(stack, total, snapshot, ink_bytes, HISTORY_BYTES_LIMIT);
}

fn push_history_bounded(
    stack: &mut Vec<HistoryEntry>,
    total: &mut usize,
    snapshot: NotebookSnapshot,
    ink_bytes: Option<&[usize]>,
    byte_limit: usize,
) {
    // This is a bounded payload proxy, not a claim about allocator or `String` capacity. Counting
    // encoded ink avoids turning every retained sample into JSON merely to enforce the budget.
    let Some(bytes) = retainable_bytes(&snapshot, ink_bytes, byte_limit) else {
        // Replaying older entries would skip the snapshot that could not be retained.
        stack.clear();
        *total = 0;
        return;
    };
    while stack.len() == HISTORY_LIMIT || *total + bytes > byte_limit {
        *total -= stack.remove(0).bytes;
    }
    *total += bytes;
    stack.push(HistoryEntry { snapshot, bytes });
}

fn retained_size_fits(bytes: Result<usize, StorageError>, limit: usize) -> Option<usize> {
    bytes.ok().filter(|bytes| *bytes <= limit)
}

// Every accepted push evicts older entries until the new entry fits. A commit clears redo,
// so the candidate will be its first entry after undo. Assets are never retained.
fn retainable_bytes(
    snapshot: &NotebookSnapshot,
    ink_bytes: Option<&[usize]>,
    limit: usize,
) -> Option<usize> {
    retained_size_fits(payload_bytes(snapshot, true, ink_bytes), limit)
}

/// Whether the next commit can retain both its undo state and its redo state after undo.
/// Pass the normalized candidate (including its saved revision) for exact accounting.
pub fn history_preflight(
    _history: &NotebookHistory,
    current: &NotebookSnapshot,
    candidate: &NotebookSnapshot,
) -> bool {
    let retained = |snapshot: &NotebookSnapshot| {
        retained_size_fits(payload_bytes(snapshot, false, None), HISTORY_BYTES_LIMIT).is_some()
    };
    retained(current) && retained(candidate)
}

fn payload_bytes(
    snapshot: &NotebookSnapshot,
    include_assets: bool,
    ink_bytes: Option<&[usize]>,
) -> Result<usize, StorageError> {
    let mut bytes = serde_json::to_vec(&snapshot.manifest)?.len();
    bytes = bytes
        .checked_add(serde_json::to_vec(&snapshot.page)?.len())
        .ok_or_else(|| invalid_error("history payload size overflow"))?;
    for file in snapshot
        .blocks
        .iter()
        .chain(snapshot.assets.iter().filter(|_| include_assets))
        .chain(&snapshot.calculations)
    {
        bytes = bytes
            .checked_add(file.path.len())
            .and_then(|value| value.checked_add(file.bytes.len()))
            .ok_or_else(|| invalid_error("history payload size overflow"))?;
    }
    let known = ink_bytes.filter(|lengths| lengths.len() == snapshot.ink_layers.len());
    for (index, layer) in snapshot.ink_layers.iter().enumerate() {
        let length = match known {
            Some(lengths) => lengths[index],
            None => crate::ink_codec::encoded_len(layer)?,
        };
        bytes = bytes
            .checked_add(length)
            .ok_or_else(|| invalid_error("history payload size overflow"))?;
    }
    Ok(bytes)
}

#[cfg(test)]
fn retained_payload_bytes(snapshot: &NotebookSnapshot) -> Result<usize, StorageError> {
    payload_bytes(snapshot, true, None)
}

pub(crate) fn history_result(
    snapshot: NotebookSnapshot,
    history: &NotebookHistory,
) -> HistoryResult {
    HistoryResult {
        snapshot,
        can_undo: !history.undo.is_empty(),
        can_redo: !history.redo.is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::push_history_bounded;
    use crate::{
        PageObject, layout,
        storage::{fixtures::*, *},
    };
    use std::fs;

    #[test]
    fn computational_page_history_cannot_replace_a_shared_document() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path();
        create_notebook(root, &snapshot()).unwrap();
        let calculation = create_calculation_page(
            root,
            "2026-11-02T12:00:00Z",
            &PagePosition::Last,
            "Task",
            None,
        )
        .unwrap();
        let mut history = NotebookHistory::default();
        let observed = observe_page(root, &calculation.page.id, &mut history).unwrap();
        assert!(
            commit_notebook(root, &mut history, observed.clone())
                .unwrap_err()
                .to_string()
                .contains("calculation transactions")
        );
        push_history_bounded(
            &mut history.undo,
            &mut history.undo_bytes,
            observed.clone(),
            None,
            usize::MAX,
        );
        let before = fs::read(root.join(&observed.calculations[0].path)).unwrap();
        assert!(
            undo_notebook(root, &mut history)
                .unwrap_err()
                .to_string()
                .contains("calculation history")
        );
        assert_eq!(
            fs::read(root.join(&observed.calculations[0].path)).unwrap(),
            before
        );
    }

    /// A stored page at `u64::MAX` cannot advance. Commit, undo and redo must refuse with an
    /// error before staging anything, and must not panic, so the caller's history lock stays
    /// usable for the next command.
    #[test]
    fn maximum_revision_is_refused_on_commit_undo_and_redo_without_changing_bytes() {
        let overflow = |result: Result<HistoryResult, StorageError>| {
            assert!(
                result
                    .unwrap_err()
                    .to_string()
                    .contains("page revision overflow")
            );
        };
        let at = |revision: u64| {
            let temporary = tempfile::tempdir().unwrap();
            let root = temporary.path().join("notebook");
            let mut seeded = snapshot();
            seeded.page.revision = revision;
            create_notebook(&root, &seeded).unwrap();
            (temporary, root)
        };
        let history = std::sync::Mutex::new(NotebookHistory::default());

        // Commit and undo from the maximum.
        let (_commit_dir, root) = at(u64::MAX - 1);
        let working = observe_notebook(&root, &mut history.lock().unwrap()).unwrap();
        let landed = commit_notebook(&root, &mut history.lock().unwrap(), working).unwrap();
        assert_eq!(landed.snapshot.page.revision, u64::MAX);
        let before = tree_bytes(&root);
        overflow(commit_notebook(
            &root,
            &mut history.lock().unwrap(),
            landed.snapshot.clone(),
        ));
        assert_eq!(tree_bytes(&root), before);
        overflow(undo_notebook(&root, &mut history.lock().unwrap()));
        assert_eq!(tree_bytes(&root), before);

        // Redo from the maximum: undo itself lands on the next revision.
        let (_redo_dir, root) = at(u64::MAX - 2);
        let mut guard = history.lock().unwrap();
        let working = observe_notebook(&root, &mut guard).unwrap();
        commit_notebook(&root, &mut guard, working).unwrap();
        assert_eq!(
            undo_notebook(&root, &mut guard)
                .unwrap()
                .snapshot
                .page
                .revision,
            u64::MAX
        );
        let before = tree_bytes(&root);
        overflow(redo_notebook(&root, &mut guard));
        assert_eq!(tree_bytes(&root), before);
        drop(guard);

        // The history lock is not poisoned and the next command on a valid notebook succeeds.
        assert!(!history.is_poisoned());
        let (_valid_dir, root) = at(1);
        let mut guard = history.lock().unwrap();
        let working = observe_notebook(&root, &mut guard).unwrap();
        assert_eq!(
            commit_notebook(&root, &mut guard, working)
                .unwrap()
                .snapshot
                .page
                .revision,
            2
        );
    }

    #[test]
    fn valid_oversized_candidate_succeeds_without_history_requirement() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("notebook");
        create_notebook(&root, &snapshot()).unwrap();
        let mut history = NotebookHistory::default();
        let mut candidate = observe_notebook(&root, &mut history).unwrap();
        let base = proposal_base(&root, &candidate, &[]).unwrap();
        let template = candidate.ink_layers[0].clone();
        candidate.ink_layers.clear();
        candidate.page.ink_layers.clear();
        for index in 0..4 {
            let mut layer = template.clone();
            layer.id = format!("large-layer-{index}");
            layer.strokes[0].id = format!("large-stroke-{index}");
            layer.strokes[0].points =
                vec![layer.strokes[0].points[0].clone(); super::super::MAX_INK_POINTS_PER_LAYER];
            candidate.page.ink_layers.push(crate::InkLayerReference {
                id: layer.id.clone(),
                path: format!("ink/large-{index}.ink"),
            });
            candidate.ink_layers.push(layer);
        }
        assert!(!super::history_preflight(&history, &snapshot(), &candidate));
        let result = commit_notebook_with_precondition(
            &root,
            &mut history,
            candidate,
            Some(ProposalPrecondition {
                base,
                require_retained_history: false,
            }),
        )
        .unwrap();
        assert!(result.can_undo);
        assert_eq!(result.snapshot.page.revision, 2);
    }

    #[test]
    fn oversized_candidate_requires_retained_history_and_preflight_matches_push() {
        let mut candidate = snapshot().without_assets();
        // Exercise the real 128 MiB accounting, without needing an invalid on-disk source.
        candidate.blocks[0].bytes = vec![b' '; super::HISTORY_BYTES_LIMIT];
        let history = NotebookHistory::default();
        assert!(!super::history_preflight(&history, &snapshot(), &candidate));
        let mut stack = Vec::new();
        let mut bytes = 0;
        super::push_history(&mut stack, &mut bytes, candidate.clone(), None);
        assert!(stack.is_empty());
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("notebook");
        create_notebook(&root, &snapshot()).unwrap();
        let mut history = NotebookHistory::default();
        let current = observe_notebook(&root, &mut history).unwrap();
        let base = proposal_base(&root, &current, &[]).unwrap();
        let root = super::canonical_root(&root).unwrap();
        let before = super::canonical_fingerprint(&root, &current).unwrap();
        assert!(matches!(
            commit_notebook_with_precondition(
                &root,
                &mut history,
                candidate,
                Some(ProposalPrecondition {
                    base,
                    require_retained_history: true
                })
            ),
            Err(StorageError::HistoryNotRetained)
        ));
        assert_eq!(
            before,
            super::canonical_fingerprint(&root, &open_notebook(&root).unwrap()).unwrap()
        );
        // Without the requirement, an oversized snapshot cannot be retained in history.
        // A small synthetic budget exercises this without violating canonical source limits.
        let mut stack = Vec::new();
        let mut bytes = 0;
        push_history_bounded(&mut stack, &mut bytes, current, None, 1);
        assert!(stack.is_empty());
    }

    #[test]
    fn undo_and_redo_stop_at_an_oversized_predecessor() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("notebook");
        let a = snapshot();
        let mut b = a.clone();
        b.page.revision = 2;
        let mut c = b.clone();
        c.page.revision = 3;
        let mut d = b.clone();
        d.page.revision = 4;
        create_notebook(&root, &d).unwrap();
        let mut history = NotebookHistory::default();
        let d = observe_notebook(&root, &mut history).unwrap();

        let a = a.without_assets();
        let b = b.without_assets();
        let byte_limit =
            super::retained_payload_bytes(&a).unwrap() + super::retained_payload_bytes(&b).unwrap();
        c.blocks[0].bytes.resize(byte_limit + 1, b' ');
        for previous in [a, b, c.without_assets()] {
            push_history_bounded(
                &mut history.undo,
                &mut history.undo_bytes,
                previous,
                None,
                byte_limit,
            );
        }

        assert!(matches!(
            undo_notebook(&root, &mut history),
            Err(StorageError::InvalidNotebook(reason)) if reason == "nothing to undo or redo"
        ));
        assert!(matches!(
            redo_notebook(&root, &mut history),
            Err(StorageError::InvalidNotebook(reason)) if reason == "nothing to undo or redo"
        ));
        assert_eq!(history.undo_bytes, 0);
        assert_eq!(open_notebook(&root).unwrap().page.revision, d.page.revision);
    }

    #[test]
    fn history_evicts_old_snapshots_at_its_byte_budget() {
        let value = snapshot().without_assets();
        let one_snapshot = super::retained_payload_bytes(&value).unwrap();
        let mut stack = Vec::new();
        let mut bytes = 0;
        push_history_bounded(
            &mut stack,
            &mut bytes,
            value.clone(),
            None,
            one_snapshot + 1,
        );
        push_history_bounded(&mut stack, &mut bytes, value, None, one_snapshot + 1);
        assert_eq!(stack.len(), 1);
        assert!(bytes <= one_snapshot + 1);
    }

    #[test]
    fn committed_change_undoes_and_redoes_with_monotonic_revisions() {
        let temporary = tempfile::tempdir().unwrap();
        let notebook_root = temporary.path().join("notebook");
        create_notebook(&notebook_root, &snapshot()).unwrap();
        let mut history = NotebookHistory::default();
        let mut changed = observe_notebook(&notebook_root, &mut history).unwrap();
        let PageObject::Image { fields, .. } = &mut changed.page.objects[1] else {
            panic!("image object missing");
        };
        fields.x = 144.0;

        let committed = commit_notebook(&notebook_root, &mut history, changed).unwrap();
        assert_eq!(committed.snapshot.page.revision, 2);
        assert!(committed.can_undo && !committed.can_redo);

        let undone = undo_notebook(&notebook_root, &mut history).unwrap();
        let PageObject::Image { fields, .. } = &undone.snapshot.page.objects[1] else {
            panic!("image object missing");
        };
        assert_eq!((undone.snapshot.page.revision, fields.x), (3, 72.0));
        assert!(!undone.can_undo && undone.can_redo);

        let redone = redo_notebook(&notebook_root, &mut history).unwrap();
        let PageObject::Image { fields, .. } = &redone.snapshot.page.objects[1] else {
            panic!("image object missing");
        };
        assert_eq!((redone.snapshot.page.revision, fields.x), (4, 144.0));
        assert!(redone.can_undo && !redone.can_redo);
    }

    #[test]
    fn rejects_an_external_change_without_overwriting_it() {
        let temporary = tempfile::tempdir().unwrap();
        let notebook_root = temporary.path().join("notebook");
        create_notebook(&notebook_root, &snapshot()).unwrap();
        let mut history = NotebookHistory::default();
        let mut changed = observe_notebook(&notebook_root, &mut history).unwrap();
        let PageObject::Image { fields, .. } = &mut changed.page.objects[1] else {
            panic!("image object missing");
        };
        fields.x = 144.0;

        let external_source = b"$ external = true $";
        fs::write(
            notebook_root.join("blocks").join("equation.typ"),
            external_source,
        )
        .unwrap();

        let error = commit_notebook(&notebook_root, &mut history, changed).unwrap_err();
        assert!(matches!(error, StorageError::ExternalChange(_)));
        assert_eq!(
            fs::read(notebook_root.join("blocks").join("equation.typ")).unwrap(),
            external_source
        );
        assert_eq!(open_notebook(&notebook_root).unwrap().page.revision, 1);
    }

    #[test]
    fn commit_rejects_invalid_submitted_versions_before_normalizing() {
        let cases = [
            (0, 0),
            (crate::SCHEMA_VERSION + 1, crate::SCHEMA_VERSION + 1),
            (3, 2),
        ];
        for (page_version, layer_version) in cases {
            let temporary = tempfile::tempdir().unwrap();
            let root = temporary.path().join("notebook");
            create_notebook(&root, &snapshot()).unwrap();
            let ink_path = root.join("ink/page-001-layer-001.ink");
            let original_ink = fs::read(&ink_path).unwrap();
            let mut history = NotebookHistory::default();
            let mut candidate = observe_notebook(&root, &mut history).unwrap();
            candidate.page.schema_version = page_version;
            candidate.ink_layers[0].schema_version = layer_version;

            assert!(matches!(
                commit_notebook(&root, &mut history, candidate),
                Err(StorageError::InvalidNotebook(_))
            ));
            assert_eq!(open_notebook(&root).unwrap().page.revision, 1);
            assert_eq!(fs::read(&ink_path).unwrap(), original_ink);
        }
    }

    #[test]
    fn different_pages_can_commit_after_the_shared_modified_time_changes() {
        let temporary = tempfile::tempdir().unwrap();
        let notebook_root = temporary.path().join("notebook");
        create_notebook(&notebook_root, &snapshot()).unwrap();
        create_page(
            &notebook_root,
            "2026-07-30T10:00:00Z",
            &PagePosition::Last,
            None,
            None,
        )
        .unwrap();

        let mut first_history = NotebookHistory::default();
        let mut second_history = NotebookHistory::default();
        let mut first = observe_page(&notebook_root, "page-001", &mut first_history).unwrap();
        let mut second = observe_page(&notebook_root, "page-002", &mut second_history).unwrap();

        first.manifest.modified_at = "2026-07-30T10:01:00Z".into();
        first.ink_layers[0].strokes[0].points[0].x = 81.0;
        commit_notebook(&notebook_root, &mut first_history, first).unwrap();

        let mut stroke = snapshot().ink_layers[0].strokes[0].clone();
        stroke.id = "page-002-stroke-001".into();
        second.ink_layers[0].strokes.push(stroke);
        let committed = commit_notebook(&notebook_root, &mut second_history, second).unwrap();

        assert_eq!(committed.snapshot.page.revision, 2);
        assert_eq!(
            committed.snapshot.manifest.modified_at,
            "2026-07-30T10:01:00Z"
        );
    }

    #[test]
    fn observed_legacy_sibling_can_commit_after_another_page_migrates() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("notebook");
        create_notebook(&root, &legacy_snapshot()).unwrap();
        create_page(
            &root,
            "2026-09-10T08:00:00Z",
            &PagePosition::Last,
            None,
            None,
        )
        .unwrap();

        let mut first_history = NotebookHistory::default();
        let mut second_history = NotebookHistory::default();
        let first = observe_page(&root, "page-001", &mut first_history).unwrap();
        let second = observe_page(&root, "page-002", &mut second_history).unwrap();
        commit_notebook(&root, &mut first_history, first).unwrap();
        let second = commit_notebook(&root, &mut second_history, second)
            .unwrap()
            .snapshot;

        assert_eq!(
            second.manifest.schema_version,
            crate::BINARY_INK_SCHEMA_VERSION
        );
        assert_eq!(second.page.schema_version, crate::BINARY_INK_SCHEMA_VERSION);
        assert!(second.page.ink_layers[0].path.ends_with(".ink"));
    }

    #[test]
    fn undo_after_legacy_migration_keeps_schema_and_binary_reference() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("notebook");
        create_notebook(&root, &legacy_snapshot()).unwrap();
        let mut history = NotebookHistory::default();
        let mut candidate = observe_notebook(&root, &mut history).unwrap();
        candidate.ink_layers[0].strokes[0].points[0].x = 123.0;
        commit_notebook(&root, &mut history, candidate).unwrap();

        let undone = undo_notebook(&root, &mut history).unwrap().snapshot;
        assert_eq!(
            undone.manifest.schema_version,
            crate::BINARY_INK_SCHEMA_VERSION
        );
        assert_eq!(undone.page.schema_version, crate::BINARY_INK_SCHEMA_VERSION);
        assert!(undone.page.ink_layers[0].path.ends_with(".ink"));
        assert_eq!(undone.ink_layers[0].strokes[0].points[0].x, 80.0);
        assert!(root.join("ink/page-001-layer-001.json").is_file());
    }

    #[test]
    fn changing_manifest_content_is_still_an_external_change() {
        let temporary = tempfile::tempdir().unwrap();
        let notebook_root = temporary.path().join("notebook");
        create_notebook(&notebook_root, &snapshot()).unwrap();
        let mut history = NotebookHistory::default();
        let mut changed = observe_notebook(&notebook_root, &mut history).unwrap();
        changed.ink_layers[0].strokes[0].points[0].x = 81.0;

        let manifest_path = notebook_root.join(layout::MANIFEST);
        let mut manifest: crate::NotebookManifest =
            serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
        manifest.title = "Changed outside Goodtype".into();
        fs::write(
            &manifest_path,
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();

        let error = commit_notebook(&notebook_root, &mut history, changed).unwrap_err();
        assert!(matches!(error, StorageError::ExternalChange(_)));
        assert_eq!(
            open_notebook(&notebook_root).unwrap().manifest.title,
            "Changed outside Goodtype"
        );
    }

    /// The Phase 1 gate: a page carrying five thousand strokes must commit, reopen, and
    /// still be readable. This is the check that the 8 MiB `MAX_JSON_BYTES` ceiling used
    /// to fail — after the write had already landed, leaving the notebook unopenable.
    #[test]
    fn commits_and_reopens_a_five_thousand_stroke_page() {
        const STROKES: usize = 5_000;
        const POINTS: usize = 60;

        let temporary = tempfile::tempdir().unwrap();
        let notebook_root = temporary.path().join("notebook");
        create_notebook(&notebook_root, &snapshot()).unwrap();

        let mut history = NotebookHistory::default();
        let mut heavy = observe_notebook(&notebook_root, &mut history).unwrap();
        heavy.ink_layers = vec![handwriting_layer(STROKES, POINTS)];
        commit_notebook(&notebook_root, &mut history, heavy).unwrap();

        let reopened = open_notebook(&notebook_root).unwrap();
        assert_eq!(reopened.page.revision, 2);
        assert_eq!(reopened.ink_layers[0].strokes.len(), STROKES);
        assert_eq!(reopened.ink_layers[0].strokes[0].points.len(), POINTS);
        assert_eq!(
            reopened.ink_layers[0].strokes[STROKES - 1].id,
            format!("stroke-{:06}", STROKES - 1)
        );

        let written = fs::metadata(notebook_root.join("ink/page-001-layer-001.ink"))
            .unwrap()
            .len();
        assert!(
            written < MAX_INK_BYTES as u64,
            "a {STROKES}-stroke layer serialized to {written} bytes, at or above the \
             {MAX_INK_BYTES}-byte read ceiling; it would reopen as a broken notebook"
        );
        assert!(
            written > MAX_JSON_BYTES as u64,
            "a {STROKES}-stroke layer now serializes to {written} bytes, inside the \
             {MAX_JSON_BYTES}-byte structural ceiling. If the ink format got smaller, \
             retune the ink ceilings and drop this assertion."
        );
    }
}
