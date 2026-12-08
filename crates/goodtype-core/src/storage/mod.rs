//! Reading and writing a notebook on disk.
//!
//! The module is layered, bottom to top: [`paths`] decides whether a path may be touched at all,
//! [`files`] moves bytes without tearing them, [`validate`] decides whether a snapshot is a
//! notebook, [`write`] persists one and fingerprints what it wrote, and [`pages`], [`history`],
//! [`recovery`], and [`search`] are the operations built on top of those. Callers outside the
//! crate see only the re-exports below.

use std::{error::Error, fmt, io};

use serde::{Deserialize, Serialize};

use crate::{InkLayer, NotebookManifest, Page};

mod calculation_import;
mod calculations;
mod delta;
pub mod files;
mod history;
mod pages;
mod paths;
mod proposal;
mod recognition;
mod recovery;
mod search;
mod validate;
mod write;

#[cfg(test)]
mod addon_data_tests;
#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod save_gate_tests;

pub use crate::object::{MAX_IMAGE_BYTES, MAX_PDF_BYTES};
pub use calculations::{
    CalculationHistory, CalculationResult, CellOperation, calculation_history,
    commit_calculation_outputs, edit_calculation, read_calculation,
};
pub use delta::{PageDelta, commit_page_delta, commit_page_delta_with_precondition};
pub use history::{
    HistoryResult, NotebookHistory, amend_notebook, commit_group_stretch, commit_notebook,
    commit_notebook_with_precondition, commit_notebook_with_undo, focus_page, history_preflight,
    observe_notebook, observe_page, redo_notebook, undo_notebook,
};
pub use pages::{
    CalculationExecutionPlan, CalculationStep, GeneratedPage, NotebookStructureHistory,
    PagePosition, StructureHistoryResult, add_generated_pages, advance_structure,
    calculation_execution_plan, create_calculation_page, create_notebook, create_page,
    create_page_with_text, delete_page, delete_pages, duplicate_page, import_calculation_page,
    import_pdf_pages, observe_structure, open_notebook, open_page, redo_structure, reorder_pages,
    save_notebook, undo_structure,
};
pub use proposal::*;
pub use recognition::{
    InkRecognition, PageRecognition, RECOGNITION_SCHEMA_VERSION, RecognitionInk, RecognitionStroke,
    RecognizedLine, RecognizedRegion, RecognizedWord, read_recognition, recognition_ink,
    stale_recognition_pages, store_recognition,
};
pub use recovery::{
    RecoveryCandidate, discard_recovery_candidate, list_recovery_candidates,
    restore_recovery_candidate,
};
pub use search::{
    MatchBox, PdfBackgroundPage, SearchHit, match_excerpt, pdf_background_pages, search_needle,
    search_notebook, search_page_handwriting,
};
pub use validate::raise_schema_version;
pub(crate) use validate::validate_ink_layer;
pub use write::{
    TypstStyleEntry, install_reviewed_typst_style, install_typst_style, list_typst_style_entries,
    list_typst_styles, read_pdf_reference, read_pdf_reference_bounded, remove_typst_style,
    store_pasted_image, store_pdf_reference, update_typst_style, write_typst_style,
};

/// The store's size budget, in one place.
///
/// Structure and handwriting grow for different reasons, so they get separate ceilings.
/// `MAX_JSON_BYTES` bounds a manifest or page file. Ink is bounded by
/// `MAX_INK_POINTS_PER_LAYER` — the limit actually enforced before a write — with
/// `MAX_INK_BYTES` only having to stay above what that many quantized samples serialize to.
pub(crate) const MAX_JSON_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_INK_BYTES: usize = 64 * 1024 * 1024;
pub(crate) const MAX_INK_STROKES_PER_LAYER: usize = 20_000;
pub(crate) const MAX_INK_POINTS_PER_LAYER: usize = 750_000;
pub(crate) const MAX_RECOVERY_BYTES: usize = 192 * 1024 * 1024;
pub(crate) const HISTORY_LIMIT: usize = 100;
/// Per undo or redo stack. A large ink page must not multiply without a memory ceiling.
pub(crate) const HISTORY_BYTES_LIMIT: usize = 128 * 1024 * 1024;
pub(crate) const RECOVERY_CANDIDATE_LIMIT: usize = 10;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotebookSnapshot {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calculations: Vec<StoredFile>,
    pub manifest: NotebookManifest,
    pub page: Page,
    pub blocks: Vec<StoredFile>,
    pub assets: Vec<StoredFile>,
    pub ink_layers: Vec<InkLayer>,
}

impl NotebookSnapshot {
    /// The form kept in an undo stack or a recovery intent.
    ///
    /// Assets are write-once and still on disk, so carrying their bytes in every retained
    /// snapshot would multiply a notebook's memory by its undo depth for no gain — they are read
    /// back from their canonical paths whenever a snapshot is handed out again.
    pub(crate) fn without_assets(mut self) -> Self {
        self.assets.clear();
        self
    }
}

#[derive(Debug)]
pub enum StorageError {
    ProposalStale(Vec<ChangedDependency>),
    HistoryNotRetained,
    Io(io::Error),
    Json(serde_json::Error),
    InvalidPath(String),
    InvalidNotebook(String),
    AlreadyExists(String),
    ExternalChange(String),
    RevisionConflict { expected: u64, found: u64 },
    RecoveryLimit { maximum: usize },
    ImageTooLarge { size: usize, maximum: usize },
}

impl fmt::Display for StorageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ProposalStale(changed) => {
                write!(formatter, "proposal dependencies changed: {changed:?}")
            }
            Self::HistoryNotRetained => {
                write!(formatter, "proposal undo or redo would not be retained")
            }
            Self::Io(error) => write!(formatter, "{error}"),
            Self::Json(error) => write!(formatter, "{error}"),
            Self::InvalidPath(path) => write!(formatter, "invalid notebook path: {path}"),
            Self::InvalidNotebook(message) => write!(formatter, "invalid notebook: {message}"),
            Self::AlreadyExists(path) => write!(formatter, "file already exists: {path}"),
            Self::ExternalChange(details) => {
                write!(formatter, "external change detected; {details}")
            }
            Self::RevisionConflict { expected, found } => {
                write!(
                    formatter,
                    "revision conflict: expected {expected}, found {found}"
                )
            }
            Self::RecoveryLimit { maximum } => {
                write!(
                    formatter,
                    "recovery contains {maximum} unresolved candidates"
                )
            }
            Self::ImageTooLarge { size, maximum } => {
                write!(formatter, "image is {size} bytes; maximum is {maximum}")
            }
        }
    }
}

impl Error for StorageError {}

impl From<io::Error> for StorageError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for StorageError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

pub(crate) fn invalid<T>(message: &str) -> Result<T, StorageError> {
    Err(invalid_error(message))
}

pub(crate) fn invalid_error(message: &str) -> StorageError {
    StorageError::InvalidNotebook(message.into())
}
