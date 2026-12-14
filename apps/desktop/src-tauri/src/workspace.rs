use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use serde_json::Value;
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

use crate::settings::{
    active_recent_root, clear_active_recent, is_recent_notebook, recent_session, record_recent,
    record_recent_page, record_recent_session,
};

/// Notebook roots the user has explicitly selected in this process, plus the default local
/// notebook. Commands only operate on member roots, so the frontend can never point Rust at an
/// arbitrary directory (Pillar 4).
#[derive(Default)]
pub struct AllowedRoots(pub Arc<Mutex<HashSet<PathBuf>>>);

pub fn allow_root(roots: &AllowedRoots, root: &Path) -> Result<PathBuf, String> {
    let canonical = fs::canonicalize(root).map_err(|error| error.to_string())?;
    roots
        .0
        .lock()
        .map_err(|error| error.to_string())?
        .insert(canonical.clone());
    Ok(canonical)
}

pub fn ensure_allowed(roots: &AllowedRoots, root: &str) -> Result<PathBuf, String> {
    let canonical = fs::canonicalize(Path::new(root)).map_err(|error| error.to_string())?;
    let allowed = roots.0.lock().map_err(|error| error.to_string())?;
    if allowed.contains(&canonical) {
        Ok(canonical)
    } else {
        Err("this directory was not selected as a notebook root".to_owned())
    }
}

/// The library folder the user chose, held apart from [`AllowedRoots`] (ADR 0044 §1).
///
/// A library may be a whole home folder, so it must never pass as a notebook root for storage,
/// compilation or the analyzer. Notebooks below it join `AllowedRoots` one at a time, after Rust
/// has checked that the folder holds a manifest.
pub struct LibraryRoot(Mutex<Option<PathBuf>>);

impl LibraryRoot {
    pub const fn new() -> Self {
        Self(Mutex::new(None))
    }

    pub fn admit(&self, root: &Path) -> Result<PathBuf, String> {
        let canonical = fs::canonicalize(root).map_err(|error| error.to_string())?;
        *self.0.lock().map_err(|error| error.to_string())? = Some(canonical.clone());
        Ok(canonical)
    }

    pub fn ensure(&self, root: &str) -> Result<PathBuf, String> {
        let canonical = fs::canonicalize(Path::new(root)).map_err(|error| error.to_string())?;
        if self.0.lock().map_err(|error| error.to_string())?.as_ref() == Some(&canonical) {
            Ok(canonical)
        } else {
            Err("this directory was not selected as the library".to_owned())
        }
    }
}

/// A real path as the string the frontend and the recents file carry.
///
/// One conversion rather than the five that had accumulated, each with its own wording for the
/// same refusal — the message a writer sees should not depend on which command reached it.
pub(crate) fn path_string(path: PathBuf) -> Result<String, String> {
    path.into_os_string()
        .into_string()
        .map_err(|_| "that path is not valid Unicode".to_owned())
}

#[tauri::command]
pub fn phase0_notebook_root(
    app: tauri::AppHandle,
    roots: tauri::State<'_, AllowedRoots>,
) -> Result<String, String> {
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|error| error.to_string())?
        .join("phase0-notebook");
    fs::create_dir_all(&root).map_err(|error| error.to_string())?;
    path_string(allow_root(&roots, &root)?)
}

/// Let the user pick an existing notebook directory with the native dialog. The chosen
/// directory joins the allowlist only when it actually contains a notebook manifest.
#[tauri::command]
pub async fn pick_notebook_root(
    app: tauri::AppHandle,
    roots: tauri::State<'_, AllowedRoots>,
    ui_language: Option<String>,
) -> Result<Option<String>, String> {
    let Some(picked) = app
        .dialog()
        .file()
        .set_title(crate::settings::dialog_label(
            ui_language.as_deref(),
            "Open notebook",
            "Notizbuch öffnen",
        ))
        .blocking_pick_folder()
    else {
        return Ok(None);
    };
    let picked = picked.into_path().map_err(|error| error.to_string())?;
    if !picked.join("goodtype.json").is_file() {
        return Err("that folder does not contain a Goodtype notebook".to_owned());
    }
    path_string(allow_root(&roots, &picked)?).map(Some)
}

/// Re-admit a notebook chosen in an earlier session (from the recents list). The path must
/// still contain a manifest; missing notebooks stay visible in the list but cannot open.
fn admit_recent_root(
    app: &tauri::AppHandle,
    roots: &AllowedRoots,
    root: &str,
) -> Result<String, String> {
    if !is_recent_notebook(app, root)? {
        return Err("this notebook was not opened by Goodtype before".to_owned());
    }
    let path = Path::new(&root);
    if !path.join("goodtype.json").is_file() {
        return Err("this notebook is missing or was moved".to_owned());
    }
    path_string(allow_root(roots, path)?)
}

/// Re-admit the notebook that was still open before a reload or application exit.
/// A stale marker is cleared so a missing notebook cannot fail every future launch.
#[tauri::command]
pub fn resume_notebook_root(
    app: tauri::AppHandle,
    roots: tauri::State<'_, AllowedRoots>,
) -> Result<Option<String>, String> {
    let Some(root) = active_recent_root(&app)? else {
        return Ok(None);
    };
    match admit_recent_root(&app, &roots, &root) {
        Ok(root) => Ok(Some(root)),
        Err(error) => {
            clear_active_recent(&app, &root)?;
            Err(error)
        }
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotebookSession {
    open_roots: Vec<String>,
    active_root: Option<String>,
}

/// Re-admit every notebook tab saved by the previous app session. Invalid roots are dropped;
/// they remain ordinary recents and can still surface in the library as missing entries.
#[tauri::command]
pub fn resume_notebook_session(
    app: tauri::AppHandle,
    roots: tauri::State<'_, AllowedRoots>,
) -> Result<NotebookSession, String> {
    let (stored_roots, stored_active) = recent_session(&app)?;
    let mut open_roots = Vec::new();
    let mut active_root = None;
    for stored in stored_roots {
        if let Ok(admitted) = admit_recent_root(&app, &roots, &stored) {
            if stored_active.as_deref() == Some(stored.as_str()) {
                active_root = Some(admitted.clone());
            }
            if !open_roots.contains(&admitted) {
                open_roots.push(admitted);
            }
        }
    }
    if active_root.is_none() {
        active_root = open_roots.first().cloned();
    }
    record_recent_session(&app, open_roots.clone(), active_root.clone())?;
    Ok(NotebookSession {
        open_roots,
        active_root,
    })
}

/// Persist only tab order and the active root. Every supplied root must already be admitted by
/// Rust and known to recents, so restoring tabs never widens filesystem authority.
#[tauri::command]
pub fn record_notebook_session(
    app: tauri::AppHandle,
    roots: tauri::State<'_, AllowedRoots>,
    histories: tauri::State<'_, crate::notebook::NotebookHistories>,
    open_roots: Vec<String>,
    active_root: Option<String>,
) -> Result<(), String> {
    if open_roots.len() > 30 {
        return Err("at most 30 notebook tabs can be restored".to_owned());
    }
    let mut canonical_roots = Vec::new();
    let mut retained_roots = HashSet::new();
    for root in open_roots {
        let canonical_path = ensure_allowed(&roots, &root)?;
        let canonical = path_string(canonical_path.clone())?;
        if !is_recent_notebook(&app, &canonical)? {
            return Err("an open notebook is not in recents".to_owned());
        }
        if !canonical_roots.contains(&canonical) {
            retained_roots.insert(canonical_path);
            canonical_roots.push(canonical);
        }
    }
    let active_root = match active_root {
        Some(root) => {
            let canonical = path_string(ensure_allowed(&roots, &root)?)?;
            if !canonical_roots.contains(&canonical) {
                return Err("the active notebook must be an open tab".to_owned());
            }
            Some(canonical)
        }
        None => None,
    };
    record_recent_session(&app, canonical_roots, active_root)?;
    histories.retain_roots(&retained_roots)
}

/// Record a successful open in the recents list.
#[tauri::command]
pub fn record_notebook_opened(
    app: tauri::AppHandle,
    roots: tauri::State<'_, AllowedRoots>,
    root: String,
    title: String,
    opened_at: String,
) -> Result<(), String> {
    let canonical = ensure_allowed(&roots, &root)?;
    record_recent(&app, &path_string(canonical)?, &title, &opened_at)
}

/// Store view state beside recents, never in the canonical notebook.
#[tauri::command]
pub async fn record_notebook_page(
    app: tauri::AppHandle,
    roots: tauri::State<'_, AllowedRoots>,
    root: String,
    page_id: String,
) -> Result<(), String> {
    let roots = AllowedRoots(roots.0.clone());
    let permit = crate::settings::PAGE_WRITES.lock().await;
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let canonical = ensure_allowed(&roots, &root)?;
        record_recent_page(&app, &path_string(canonical)?, &page_id)
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Mark an explicit return to the library. Application exit deliberately does not call this:
/// leaving a notebook open is what makes it eligible for startup restoration.
pub fn close_notebook_session(
    app: tauri::AppHandle,
    roots: tauri::State<'_, AllowedRoots>,
    histories: tauri::State<'_, crate::notebook::NotebookHistories>,
    computation: tauri::State<'_, crate::computation::RuntimeState>,
    root: String,
) -> Result<(), String> {
    let canonical = ensure_allowed(&roots, &root)?;
    crate::computation::end_root_sessions(&computation, &canonical)?;
    app.state::<crate::addons::selection::Proposals>()
        .forget_root(&canonical);
    if let Some(forms) = app.try_state::<crate::addons::contributions::PendingForms>() {
        forms.forget_root(&canonical);
    }
    clear_active_recent(&app, &path_string(canonical.clone())?)?;
    histories.forget_root(&canonical)
}

#[tauri::command]
pub fn write_phase0_metrics(
    roots: tauri::State<'_, AllowedRoots>,
    root: String,
    metrics: Value,
) -> Result<(), String> {
    let root = ensure_allowed(&roots, &root)?;
    if !root.is_dir() {
        return Err("the notebook root is not a directory".to_owned());
    }

    let metrics_dir = root.join(goodtype_core::layout::INTERNAL_DIR);
    let metrics_dir =
        goodtype_core::paths::ensure_dir(&root, &metrics_dir, goodtype_core::layout::INTERNAL_DIR)
            .map_err(|_| "the metrics directory escapes the notebook root".to_owned())?;

    let target = metrics_dir.join("phase0-metrics.json");
    crate::store::write_json(&target, &metrics, MAX_METRICS_BYTES)
}

const MAX_METRICS_BYTES: usize = 64 * 1024;
