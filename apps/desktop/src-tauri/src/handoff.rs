//! Vendor-neutral, host-owned PDF handoff transport and confirmed imports.
use crate::addons::handoffs::Source;
#[cfg(any(windows, test))]
use crate::addons::handoffs::{Declaration, Detail};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::Path,
    time::{Duration, Instant},
};
use tauri::Manager;
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    #[serde(skip_serializing)]
    pub file: String,
    pub group: String,
    pub group_title: String,
    pub title: String,
    pub details: Vec<(String, Option<u32>)>,
    pub subgroup: Option<String>,
    pub subgroup_label: Option<String>,
}
#[cfg(any(windows, test))]
fn decode(value: &str) -> Result<String, String> {
    let mut bytes = Vec::new();
    let mut input = value.bytes();
    while let Some(b) = input.next() {
        if b == b'%' {
            let a = input.next().and_then(|v| (v as char).to_digit(16));
            let b = input.next().and_then(|v| (v as char).to_digit(16));
            bytes.push((a.ok_or("handoff.invalid")? * 16 + b.ok_or("handoff.invalid")?) as u8);
        } else {
            bytes.push(b);
        }
    }
    String::from_utf8(bytes).map_err(|_| "handoff.invalid".into())
}
#[cfg(any(windows, test))]
pub fn valid_filename(file: &str) -> bool {
    file.len() == 20
        && file.ends_with(".pdf")
        && file.as_bytes()[..16]
            .iter()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
}
#[cfg(any(windows, test))]
pub fn route(raw: &str) -> Result<&str, String> {
    if raw.chars().count() > 2000 || raw.len() > 4096 {
        return Err("handoff.invalid".into());
    }
    let (route, _) = raw
        .strip_prefix("goodtype://")
        .and_then(|s| s.split_once('?'))
        .ok_or("handoff.invalid")?;
    // Windows URL handling may add one slash after the host (`goodtype://import/?…`).
    let route = route.strip_suffix('/').unwrap_or(route);
    if !crate::addons::valid_addon_identifier(route) {
        return Err("handoff.invalid".into());
    }
    Ok(route)
}
#[cfg(any(windows, test))]
pub fn parse(raw: &str, declaration: &Declaration) -> Result<Link, String> {
    if route(raw)? != declaration.route {
        return Err("handoff.noOwner".into());
    }
    let query = raw.split_once('?').ok_or("handoff.invalid")?.1;
    let mut known = vec![
        declaration.version.param.as_str(),
        declaration.file.param.as_str(),
        declaration.group.param.as_str(),
    ];
    for text in declaration
        .group_title
        .iter()
        .chain(declaration.title.iter())
    {
        known.push(&text.param);
    }
    for detail in &declaration.details {
        known.push(match detail {
            Detail::Enum(d) => &d.param,
            Detail::Integer(d) => &d.param,
        });
    }
    let mut params = BTreeMap::new();
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = decode(key)?;
        if known.contains(&key.as_str()) && params.insert(key, decode(value)?).is_some() {
            return Err("handoff.invalid".into());
        }
    }
    if params.get(&declaration.version.param) != Some(&declaration.version.value) {
        return Err("handoff.version".into());
    }
    let file = params
        .remove(&declaration.file.param)
        .ok_or("handoff.invalid")?;
    if !valid_filename(&file) {
        return Err("handoff.invalid".into());
    }
    let mut text = |rule: &crate::addons::handoffs::Text| -> Result<String, String> {
        let value = params.remove(&rule.param).unwrap_or_default();
        if value.chars().count() > rule.max_length {
            Err("handoff.invalid".into())
        } else {
            Ok(value)
        }
    };
    let group = text(&declaration.group)?;
    if group.is_empty() {
        return Err("handoff.invalid".into());
    }
    let group_title = declaration
        .group_title
        .as_ref()
        .map(&mut text)
        .transpose()?
        .unwrap_or_default();
    let title = declaration
        .title
        .as_ref()
        .map(&mut text)
        .transpose()?
        .unwrap_or_default();
    let mut details = Vec::new();
    let mut subgroup = None;
    let mut subgroup_label = None;
    for detail in &declaration.details {
        match detail {
            Detail::Enum(d) => {
                if let Some(value) = params.remove(&d.param) {
                    let label = d.r#enum.get(&value).ok_or("handoff.invalid")?.clone();
                    if declaration
                        .subgroup
                        .as_ref()
                        .is_some_and(|s| s.param == d.param)
                    {
                        subgroup = Some(value);
                        subgroup_label = Some(label.clone());
                    }
                    details.push((label, None));
                }
            }
            Detail::Integer(d) => {
                if let Some(value) = params.remove(&d.param) {
                    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
                        return Err("handoff.invalid".into());
                    }
                    let n = value
                        .parse::<u32>()
                        .ok()
                        .filter(|n| (d.integer[0]..=d.integer[1]).contains(n))
                        .ok_or("handoff.invalid")?;
                    details.push((d.label.clone(), Some(n)));
                }
            }
        }
    }
    Ok(Link {
        file,
        group,
        group_title,
        title,
        details,
        subgroup,
        subgroup_label,
    })
}
#[cfg(any(windows, test))]
pub fn command(exe: &str) -> String {
    format!("\"{exe}\" \"%1\"")
}
#[cfg(any(windows, test))]
pub fn is_ours(command: &str) -> bool {
    let Some(rest) = command.strip_prefix('"') else {
        return false;
    };
    let Some((exe, args)) = rest.split_once('"') else {
        return false;
    };
    args == " \"%1\""
        && exe.rsplit(['\\', '/']).next().is_some_and(|name| {
            name.eq_ignore_ascii_case("goodtype.exe")
                || name.eq_ignore_ascii_case("goodtype-desktop.exe")
        })
}
#[cfg(any(windows, test))]
fn finished(size: u64, previous: Option<u64>, chromium: bool, firefox: bool) -> bool {
    size > 0 && previous == Some(size) && !chromium && !firefox
}

#[derive(Clone)]
struct ImportConfirmation {
    root: std::path::PathBuf,
    source_path: String,
    link: Option<FolderLink>,
}
struct Proposal {
    confirmation: Option<ImportConfirmation>,
    created: Instant,
    bytes: Vec<u8>,
    file: String,
    addon_id: String,
}
#[derive(Default)]
pub struct Intake(
    std::sync::Mutex<BTreeMap<String, Proposal>>,
    std::sync::Mutex<BTreeMap<String, (Instant, Display)>>,
    std::sync::Mutex<Option<String>>,
    std::sync::Mutex<Option<String>>,
    std::sync::Mutex<Option<StartFolder>>,
);
fn expired(created: Instant, now: Instant) -> bool {
    now.duration_since(created) >= Duration::from_secs(300)
}
#[derive(Clone)]
struct StartFolder {
    library: std::path::PathBuf,
    path: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Display {
    #[serde(skip_serializing)]
    pub raw: String,
    pub id: String,
    pub source: Source,
    pub link: Link,
    pub status: String,
    pub folder: String,
    pub error: Option<String>,
    #[serde(skip_serializing)]
    start_folder: Option<StartFolder>,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeviceState {
    pub folder: Option<String>,
    #[serde(default, rename = "lastFolder", skip_serializing)]
    _last_folder: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub followers: BTreeMap<String, bool>,
    pub targets: BTreeMap<String, Target>,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Target {
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub subgroup: Option<String>,
    #[serde(default)]
    pub subgroup_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(default, rename = "root", skip_serializing_if = "Option::is_none")]
    legacy_root: Option<String>,
    pub group_title: String,
}
impl Intake {
    #[cfg(any(windows, test))]
    fn take_start_folder(&self) -> Option<StartFolder> {
        self.4.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    fn display(&self, id: &str) -> Result<Display, String> {
        self.sweep();
        self.1
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .map(|(_, display)| display.clone())
            .ok_or_else(|| "handoff.expired".into())
    }

    fn sweep(&self) {
        let now = Instant::now();
        let mut proposals = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let mut displays = self.1.lock().unwrap_or_else(|e| e.into_inner());
        displays.retain(|_, (created, _)| !expired(*created, now));
        while displays.len() > 8 {
            let oldest = displays
                .iter()
                .filter(|(_, (_, d))| d.status != "waiting")
                .min_by_key(|(_, (created, _))| *created)
                .map(|(id, _)| id.clone());
            if let Some(id) = oldest {
                displays.remove(&id);
            } else {
                break;
            }
        }
        proposals.retain(|id, p| !expired(p.created, now) && displays.contains_key(id));
    }
}
pub fn refresh(app: &tauri::AppHandle) {
    let owners = crate::addons::handoffs::owners(app).unwrap_or_default();
    let state = app.state::<Intake>();
    {
        let mut proposals = state.0.lock().unwrap_or_else(|e| e.into_inner());
        let mut displays = state.1.lock().unwrap_or_else(|e| e.into_inner());
        proposals.retain(|_, p| owners.iter().any(|s| s.addon_id == p.addon_id));
        displays.retain(|_, (_, d)| owners.iter().any(|s| s.addon_id == d.source.addon_id));
    }
    let _ = apply(app, !owners.is_empty());
}
/// Setup never waits for package hashing or route registration. The initial link is
/// processed by this same worker only after refresh; frontend pickup remains managed state.
pub fn startup(app: tauri::AppHandle, initial_link: Option<String>) {
    tauri::async_runtime::spawn_blocking(move || {
        refresh(&app);
        if let Some(link) = initial_link {
            receive(app, link);
        }
    });
}

fn target_key(group: &str, subgroup: Option<&str>) -> String {
    serde_json::to_string(&(group, subgroup)).expect("string tuple")
}
impl DeviceState {
    /// Returns whether legacy entries were converted or dropped.
    pub(crate) fn migrate_targets(&mut self, library: &Path) -> bool {
        if !self
            .targets
            .values()
            .any(|target| target.legacy_root.is_some())
        {
            return false;
        }
        let mut migrated = BTreeMap::new();
        self.targets.retain(|key, target| {
            let Some(root) = target.legacy_root.take() else {
                return true;
            };
            let Ok((_, folder)) =
                crate::library::contained_handoff_location(library, Path::new(&root))
            else {
                return false;
            };
            if validate_folder(library, &folder).is_err() {
                return false;
            }
            if target.group.is_empty() {
                target.group.clone_from(key);
            }
            target.folder = Some(folder);
            migrated.insert(
                target_key(&target.group, target.subgroup.as_deref()),
                target.clone(),
            );
            false
        });
        for (key, target) in migrated {
            self.targets.entry(key).or_insert(target);
        }
        true
    }

    pub(crate) fn retain_valid_targets(&mut self, library: &Path) {
        self.targets.retain(|_, target| {
            target
                .folder
                .as_deref()
                .is_some_and(|path| validate_folder(library, path).is_ok())
        });
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetLookup {
    folder: String,
    start_folder: Option<String>,
    linked: Option<String>,
    key: String,
    link_label: Option<String>,
}
#[derive(Clone)]
pub(crate) struct FolderLink {
    pub addon_id: String,
    pub key: String,
    pub target: Target,
}
impl Intake {
    pub(crate) fn consume_import(
        &self,
        id: &str,
        root: &Path,
        source_path: &str,
    ) -> Result<Option<FolderLink>, String> {
        self.sweep();
        let mut proposals = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let proposal = proposals.get_mut(id).ok_or("handoff.expired")?;
        if !proposal
            .confirmation
            .as_ref()
            .is_some_and(|c| c.root == root && c.source_path == source_path)
        {
            return Err("handoff.invalid".into());
        }
        Ok(proposal
            .confirmation
            .take()
            .and_then(|confirmation| confirmation.link))
    }
}

#[tauri::command]
pub fn handoff_proposals(state: tauri::State<'_, Intake>) -> Vec<Display> {
    state.sweep();
    state
        .1
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .map(|(_, d)| d.clone())
        .collect()
}
#[tauri::command]
pub fn handoff_error(state: tauri::State<'_, Intake>) -> Option<String> {
    state.2.lock().unwrap_or_else(|e| e.into_inner()).take()
}
#[tauri::command]
pub fn handoff_registration_status(state: tauri::State<'_, Intake>) -> Option<String> {
    state.3.lock().unwrap_or_else(|e| e.into_inner()).clone()
}
#[tauri::command]
pub fn handoff_retry(app: tauri::AppHandle, proposal_id: String) -> Result<(), String> {
    app.state::<Intake>().sweep();
    let display = app.state::<Intake>().display(&proposal_id)?;
    if display.status != "failed" {
        return Err("handoff.invalid".into());
    }
    handoff_dismiss(app.state(), proposal_id);
    #[cfg(windows)]
    windows::receive_with_start(app, display.raw, |_| display.start_folder);
    #[cfg(not(windows))]
    receive(app, display.raw);
    Ok(())
}
#[tauri::command]
pub fn handoff_dismiss(state: tauri::State<'_, Intake>, proposal_id: String) {
    state.sweep();
    let mut proposals = state.0.lock().unwrap_or_else(|e| e.into_inner());
    let mut displays = state.1.lock().unwrap_or_else(|e| e.into_inner());
    proposals.remove(&proposal_id);
    displays.remove(&proposal_id);
}
/// Decrypt a waiting proposal in memory, before any notebook is created or touched. The download
/// itself stays as it is.
#[tauri::command]
pub async fn handoff_unlock(
    app: tauri::AppHandle,
    proposal_id: String,
    password: Option<String>,
) -> Result<bool, String> {
    app.state::<Intake>().sweep();
    let bytes = app
        .state::<Intake>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&proposal_id)
        .map(|p| p.bytes.clone())
        .ok_or("handoff.expired")?;
    let unlocked = tauri::async_runtime::spawn_blocking(move || {
        if !crate::pdf_unlock::needs_password(&bytes) {
            return Ok(None);
        }
        let password = password.ok_or(crate::pdf_unlock::PASSWORD_REQUIRED)?;
        crate::pdf_unlock::unlock(&bytes, &password).map(Some)
    })
    .await
    .map_err(|e| e.to_string())??;
    if let Some(bytes) = unlocked {
        app.state::<Intake>()
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(&proposal_id)
            .ok_or("handoff.expired")?
            .bytes = bytes;
    }
    Ok(true)
}
#[tauri::command]
pub async fn handoff_accept(
    app: tauri::AppHandle,
    root: String,
    proposal_id: String,
    link_folder: Option<String>,
) -> Result<String, String> {
    app.state::<Intake>().sweep();
    let (bytes, file, addon_id) = {
        let state = app.state::<Intake>();
        let proposals = state.0.lock().unwrap_or_else(|e| e.into_inner());
        let p = proposals.get(&proposal_id).ok_or("handoff.expired")?;
        (p.bytes.clone(), p.file.clone(), p.addon_id.clone())
    };
    let check_app = app.clone();
    let check_root = root.clone();
    let check_id = proposal_id.clone();
    let link = tauri::async_runtime::spawn_blocking(move || {
        let source = enabled_source(&check_app, &addon_id)?;
        let library = crate::library::current_root(&check_app, &check_app.state())?;
        crate::library::contained_handoff_location(&library, Path::new(&check_root))?;
        link_folder
            .map(|folder| {
                let display = check_app.state::<Intake>().display(&check_id)?;
                let state =
                    crate::addons::handoffs::library_state(&check_app, &source.addon_id, &library)?;
                folder_link(&source, &display.link, &state, &library, folder)
            })
            .transpose()
    })
    .await
    .map_err(|e| e.to_string())??;
    let reference =
        crate::notebook::store_imported_pdf(&app.state(), &app.state(), root.clone(), file, bytes)
            .await
            .map_err(|e| e.to_string())?;
    // Copying a reference does not prove PDF parsing or page publication succeeded.
    let confirmed_root = crate::workspace::ensure_allowed(&app.state(), &root)?;
    let state = app.state::<Intake>();
    let mut proposals = state.0.lock().unwrap_or_else(|e| e.into_inner());
    let proposal = proposals.get_mut(&proposal_id).ok_or("handoff.expired")?;
    proposal.confirmation = Some(ImportConfirmation {
        root: confirmed_root,
        source_path: reference.clone(),
        link,
    });

    Ok(reference)
}
fn enabled_source(app: &tauri::AppHandle, addon_id: &str) -> Result<Source, String> {
    crate::addons::handoffs::owners(app)?
        .into_iter()
        .find(|source| source.addon_id == addon_id)
        .ok_or_else(|| "handoff.noOwner".into())
}

fn link_subgroup<'a>(
    source: &'a Source,
    link: &'a Link,
    state: &DeviceState,
) -> (Option<&'a str>, Option<&'a str>) {
    let subgroup = link.subgroup.as_deref();
    source
        .declaration
        .followers
        .iter()
        .find(|follower| {
            state
                .followers
                .get(&follower.subgroup)
                .copied()
                .unwrap_or(true)
                && (subgroup == Some(&follower.subgroup) || subgroup == Some(&follower.follows))
        })
        .map_or((subgroup, link.subgroup_label.as_deref()), |follower| {
            (
                Some(follower.follows.as_str()),
                Some(follower.combined_label.as_str()),
            )
        })
}

fn lookup_targets(
    state: &DeviceState,
    source: &Source,
    link: &Link,
    start_folder: Option<String>,
) -> TargetLookup {
    let (subgroup, label) = link_subgroup(source, link, state);
    let key = target_key(&link.group, subgroup);
    let linked = state
        .targets
        .get(&key)
        .and_then(|target| target.folder.clone());
    let folder = linked
        .clone()
        .or_else(|| start_folder.clone())
        .or_else(|| {
            state
                .targets
                .values()
                .find(|target| target.group == link.group)
                .and_then(|target| target.folder.clone())
        })
        .unwrap_or_default();
    TargetLookup {
        folder,
        start_folder,
        linked,
        key,
        link_label: label.map(str::to_owned),
    }
}

fn folder_link(
    source: &Source,
    link: &Link,
    state: &DeviceState,
    library: &Path,
    folder: String,
) -> Result<FolderLink, String> {
    validate_folder(library, &folder)?;
    let (subgroup, _) = link_subgroup(source, link, state);
    Ok(FolderLink {
        addon_id: source.addon_id.clone(),
        key: target_key(&link.group, subgroup),
        target: Target {
            group: link.group.clone(),
            group_title: link.group_title.clone(),
            subgroup: subgroup.map(str::to_owned),
            subgroup_label: subgroup
                .and_then(|subgroup| source.declaration.subgroups()?.get(subgroup).cloned()),
            folder: Some(folder),
            ..Default::default()
        },
    })
}

#[tauri::command]
pub async fn handoff_destination(
    app: tauri::AppHandle,
    proposal_id: String,
) -> Result<TargetLookup, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let display = app.state::<Intake>().display(&proposal_id)?;
        let source = enabled_source(&app, &display.source.addon_id)?;
        let library =
            crate::library::current_root(&app, &app.state()).map_err(|_| "handoff.noLibrary")?;
        let state = crate::addons::handoffs::library_state(&app, &source.addon_id, &library)?;
        let start = display.start_folder.filter(|start| {
            start.library == library && validate_folder(&library, &start.path).is_ok()
        });
        Ok(lookup_targets(
            &state,
            &source,
            &display.link,
            start.map(|start| start.path),
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn handoff_forget(
    app: tauri::AppHandle,
    addon_id: String,
    key: String,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::addons::handoffs::forget(&app, &addon_id, &key)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn handoff_change_link(
    app: tauri::AppHandle,
    addon_id: String,
    key: String,
    folder: String,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::addons::handoffs::change_link(&app, &addon_id, &key, folder)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn handoff_set_follower(
    app: tauri::AppHandle,
    addon_id: String,
    subgroup: String,
    enabled: bool,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::addons::handoffs::set_follower(&app, &addon_id, subgroup, enabled)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn handoff_state(app: tauri::AppHandle, addon_id: String) -> Result<DeviceState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if let Ok(library) = crate::library::current_root(&app, &app.state()) {
            return crate::addons::handoffs::library_state(&app, &addon_id, &library);
        }
        let mut state = crate::addons::handoffs::state(&app, &addon_id)?;
        state.targets.clear();
        Ok(state)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
/// Clear an addon's folder override. Setting one goes only through [`handoff_pick_folder`], so the
/// webview can never name a folder the user did not choose in the native dialog.
pub async fn handoff_set_folder(app: tauri::AppHandle, addon_id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::addons::handoffs::set_folder(&app, &addon_id, None)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn handoff_sources(app: tauri::AppHandle) -> Result<Vec<Source>, String> {
    tauri::async_runtime::spawn_blocking(move || crate::addons::handoffs::sources(&app, true))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
/// Let the user choose an addon's handoff folder in the native dialog and store it here, in Rust.
pub async fn handoff_pick_folder(
    app: tauri::AppHandle,
    addon_id: String,
    ui_language: Option<String>,
) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    tauri::async_runtime::spawn_blocking(move || {
        crate::addons::handoffs::state(&app, &addon_id)?;
        let Some(file) = app
            .dialog()
            .file()
            .set_title(crate::settings::dialog_label(
                ui_language.as_deref(),
                "Choose handoff folder",
                "Übergabeordner auswählen",
            ))
            .blocking_pick_folder()
        else {
            return Ok(None);
        };
        let folder = file
            .into_path()
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .into_owned();
        crate::addons::handoffs::set_folder(&app, &addon_id, Some(folder.clone()))?;
        Ok(Some(folder))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{apply, forward, receive};
#[cfg(not(windows))]
pub fn apply(_: &tauri::AppHandle, _: bool) -> Result<(), String> {
    Ok(())
}
#[cfg(not(windows))]
pub fn forward(_: Option<&str>) -> bool {
    false
}
#[cfg(not(windows))]
pub fn receive(_: tauri::AppHandle, _: String) {}

#[tauri::command]
pub async fn handoff_open_entries(app: tauri::AppHandle) -> Result<Vec<Source>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        Ok(crate::addons::handoffs::owners(&app)?
            .into_iter()
            .filter(|s| s.declaration.open.is_some())
            .collect())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn handoff_open_source(
    app: tauri::AppHandle,
    addon_id: String,
    folder: String,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let source = crate::addons::handoffs::owners(&app)?
            .into_iter()
            .find(|s| s.addon_id == addon_id)
            .ok_or("handoff.noOwner")?;
        let open = source.declaration.open.ok_or("handoff.noOwner")?;
        let library = crate::library::current_root(&app, &app.state())?;
        validate_folder(&library, &folder)?;
        #[cfg(not(windows))]
        {
            let _ = open;
            Err("handoff.openSourceFailed".into())
        }
        #[cfg(windows)]
        {
            let intake = app.state::<Intake>();
            let mut start = intake.4.lock().unwrap_or_else(|e| e.into_inner());
            windows::open_source(&open.url)?;
            // The Library root (also sent from Recent and Favourites) is no place to link a course.
            *start = (!folder.is_empty()).then_some(StartFolder {
                library,
                path: folder,
            });
            Ok(())
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

pub(crate) fn validate_folder(library: &Path, folder: &str) -> Result<(), String> {
    let path = crate::library::resolve(library, folder).map_err(|_| "handoff.outsideLibrary")?;
    if !path.is_dir() || crate::library::is_notebook(&path) {
        return Err("handoff.outsideLibrary".into());
    }
    crate::library::reject_notebook_internals(library, &path)
        .map_err(|_| "handoff.outsideLibrary".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (Declaration, serde_json::Value) {
        (
            serde_json::from_str(include_str!(
                "../../../../fixtures/addon-handoff/opal-handoff/content/handoffs/opal.json"
            ))
            .unwrap(),
            serde_json::from_str(include_str!(
                "../../../../fixtures/addon-handoff/links.json"
            ))
            .unwrap(),
        )
    }
    fn source_fixture() -> (Source, Link) {
        let (declaration, fixture) = fixture();
        let link = parse(fixture["real"].as_str().unwrap(), &declaration).unwrap();
        let source = Source {
            addon_id: "source".into(),
            declaration,
            strings: crate::addons::handoffs::Tables {
                en: BTreeMap::new(),
                de: BTreeMap::new(),
            },
        };
        (source, link)
    }

    #[test]
    fn handoff_migrates_legacy_notebook_roots_and_ignores_last_folder() {
        let temp = tempfile::tempdir().unwrap();
        let book = temp.path().join("subject/book");
        std::fs::create_dir_all(&book).unwrap();
        std::fs::write(book.join("goodtype.json"), "{}").unwrap();
        let mut state: DeviceState = serde_json::from_value(serde_json::json!({
            "lastFolder": "unrelated",
            "targets": {
                "group": { "root": book, "groupTitle": "Group" },
                "gone": { "root": temp.path().join("missing"), "groupTitle": "Missing" }
            }
        }))
        .unwrap();
        assert!(state.migrate_targets(temp.path()));
        assert!(!state.migrate_targets(temp.path()));
        assert_eq!(state.targets.len(), 1);
        assert_eq!(
            state.targets[&target_key("group", None)].folder.as_deref(),
            Some("subject")
        );
        let saved = serde_json::to_value(state).unwrap();
        assert!(saved.get("lastFolder").is_none());
        assert!(
            saved["targets"][target_key("group", None)]
                .get("root")
                .is_none()
        );
        for path in ["missing", "../outside", "subject/book"] {
            assert!(validate_folder(temp.path(), path).is_err());
        }
    }

    #[test]
    fn handoff_destination_prioritizes_exact_then_start_then_same_group_then_root() {
        let (source, link) = source_fixture();
        let mut state = DeviceState::default();
        assert_eq!(lookup_targets(&state, &source, &link, None).folder, "");
        state.targets.insert(
            target_key(&link.group, Some("lecture")),
            Target {
                group: link.group.clone(),
                folder: Some("lectures".into()),
                ..Default::default()
            },
        );
        let suggested = lookup_targets(&state, &source, &link, None);
        assert_eq!(suggested.folder, "lectures");
        assert!(suggested.linked.is_none());
        assert_eq!(
            lookup_targets(&state, &source, &link, Some(String::new())).folder,
            ""
        );
        state.targets.insert(
            suggested.key,
            Target {
                group: link.group.clone(),
                folder: Some("exercises".into()),
                ..Default::default()
            },
        );
        assert_eq!(
            lookup_targets(&state, &source, &link, Some("start".into())).folder,
            "exercises"
        );
    }

    #[test]
    fn handoff_start_folder_is_one_shot_and_replaced_by_a_new_open() {
        let state = Intake::default();
        *state.4.lock().unwrap() = Some(StartFolder {
            library: "library".into(),
            path: "old".into(),
        });
        *state.4.lock().unwrap() = Some(StartFolder {
            library: "library".into(),
            path: "new".into(),
        });
        assert_eq!(state.take_start_folder().unwrap().path, "new");
        assert!(state.take_start_folder().is_none());
    }

    #[test]
    fn handoff_followers_share_the_target_unless_disabled() {
        let (source, mut link) = source_fixture();
        let mut state = DeviceState::default();
        let exercise = lookup_targets(&state, &source, &link, None);
        assert_eq!(exercise.link_label.as_deref(), Some("exerciseSolution"));
        state.targets.insert(
            exercise.key.clone(),
            Target {
                group: link.group.clone(),
                folder: Some("exercises".into()),
                ..Default::default()
            },
        );
        link.subgroup = Some("solution".into());
        link.subgroup_label = Some("solution".into());
        let solution = lookup_targets(&state, &source, &link, None);
        assert_eq!(solution.key, exercise.key);
        assert_eq!(solution.linked.as_deref(), Some("exercises"));
        state.followers.insert("solution".into(), false);
        let independent = lookup_targets(&state, &source, &link, None);
        assert_ne!(independent.key, exercise.key);
        assert_eq!(independent.link_label.as_deref(), Some("solution"));
        assert!(independent.linked.is_none());
    }
    #[test]
    fn handoff_confirmation_is_one_shot_and_bound_to_root_and_reference() {
        let (declaration, fixture) = fixture();
        let link = parse(fixture["real"].as_str().unwrap(), &declaration).unwrap();
        let source = Source {
            addon_id: "source".into(),
            declaration,
            strings: crate::addons::handoffs::Tables {
                en: BTreeMap::new(),
                de: BTreeMap::new(),
            },
        };
        let state = Intake::default();
        let now = Instant::now();
        let root = tempfile::tempdir().unwrap();
        let root = root.path().to_path_buf();
        state.1.lock().unwrap().insert(
            "id".into(),
            (
                now,
                Display {
                    raw: String::new(),
                    id: "id".into(),
                    source,
                    link: link.clone(),
                    status: "ready".into(),
                    folder: String::new(),
                    error: None,
                    start_folder: None,
                },
            ),
        );
        state.0.lock().unwrap().insert(
            "id".into(),
            Proposal {
                confirmation: Some(ImportConfirmation {
                    root: root.clone(),
                    source_path: "references/copied.pdf".into(),
                    link: None,
                }),
                created: now,
                bytes: vec![],
                file: link.file,
                addon_id: "source".into(),
            },
        );
        assert!(
            state
                .consume_import("id", &root.join("other"), "references/copied.pdf")
                .is_err()
        );
        assert!(
            state
                .consume_import("id", &root, "references/other.pdf")
                .is_err()
        );
        let confirmed = state
            .consume_import("id", &root, "references/copied.pdf")
            .unwrap();
        assert!(confirmed.is_none());
        assert!(
            state
                .consume_import("id", &root, "references/copied.pdf")
                .is_err()
        );
    }

    #[test]
    fn handoff_display_entries_are_bounded_and_expire_on_access() {
        let (declaration, fixture) = fixture();
        let link = parse(fixture["real"].as_str().unwrap(), &declaration).unwrap();
        let source = Source {
            addon_id: "source".into(),
            declaration,
            strings: crate::addons::handoffs::Tables {
                en: BTreeMap::new(),
                de: BTreeMap::new(),
            },
        };
        let state = Intake::default();
        let now = Instant::now();
        for n in 0..12 {
            let id = n.to_string();
            state.1.lock().unwrap().insert(
                id.clone(),
                (
                    now,
                    Display {
                        raw: fixture["real"].as_str().unwrap().into(),
                        id,
                        source: source.clone(),
                        link: link.clone(),
                        status: "failed".into(),
                        folder: String::new(),
                        error: Some("handoff.pdf".into()),
                        start_folder: None,
                    },
                ),
            );
        }
        state.sweep();
        assert_eq!(state.1.lock().unwrap().len(), 8);
        for (created, _) in state.1.lock().unwrap().values_mut() {
            *created = now - Duration::from_secs(301);
        }
        state.sweep();
        assert!(state.1.lock().unwrap().is_empty());
    }
    #[test]
    fn handoff_real_extension_fixture_and_optional_titles() {
        let (decl, fixture) = fixture();
        let parsed = parse(fixture["real"].as_str().unwrap(), &decl).unwrap();
        let value = serde_json::to_value(parsed).unwrap();
        assert_eq!(value, fixture["expected"]);
        let absent = parse(fixture["missingTitles"].as_str().unwrap(), &decl).unwrap();
        assert!(absent.title.is_empty() && absent.group_title.is_empty());
        let raw = fixture["real"].as_str().unwrap();
        let slashed = raw.replacen("goodtype://import?", "goodtype://import/?", 1);
        assert_eq!(parse(&slashed, &decl).unwrap(), parse(raw, &decl).unwrap());
        assert!(route("goodtype://import//?v=1").is_err());
    }
    #[test]
    fn handoff_generic_params_and_limits() {
        let (mut decl, fixture) = fixture();
        let raw = fixture["real"].as_str().unwrap();
        for name in [
            "../512a05ec1a76d1f8.pdf",
            "C:%5c512a05ec1a76d1f8.pdf",
            "%2f512a05ec1a76d1f8.pdf",
            "512A05ec1a76d1f8.pdf",
        ] {
            assert!(parse(&raw.replace("512a05ec1a76d1f8.pdf", name), &decl).is_err());
        }
        assert!(parse(&format!("{raw}&{}=duplicate", decl.group.param), &decl).is_err());
        assert!(parse(&format!("{raw}&ignored=value"), &decl).is_ok());
        assert!(parse(&raw.replace("v=1", "v=2"), &decl).is_err());
        assert!(parse(&raw.replace("item=6", "item=10000"), &decl).is_err());
        assert!(parse(&raw.replace("category=exercise", "category=unknown"), &decl).is_err());
        assert!(parse(&"x".repeat(2001), &decl).is_err());
        decl.route = "receive".into();
        decl.group.param = "cohort".into();
        assert!(
            parse(
                &raw.replace("//import?", "//receive?")
                    .replace("course=", "cohort="),
                &decl
            )
            .is_ok()
        );
        decl.group_title = None;
        decl.title = None;
        let parsed = parse(
            &raw.replace("//import?", "//receive?")
                .replace("course=", "cohort="),
            &decl,
        )
        .unwrap();
        assert!(parsed.title.is_empty() && parsed.group_title.is_empty());
    }
    #[test]
    fn handoff_registration_download_states_and_expiry() {
        assert!(is_ours(&command(r"C:\Apps\Goodtype.exe")));
        assert!(!is_ours(&command(r"C:\Apps\foreign.exe")));
        assert!(!finished(0, Some(0), false, false));
        assert!(!finished(2, Some(2), true, false));
        assert!(!finished(2, Some(2), false, true));
        assert!(!finished(2, Some(1), false, false));
        assert!(finished(2, Some(2), false, false));
        let now = Instant::now();
        assert!(!expired(now, now + Duration::from_secs(299)));
        assert!(expired(now, now + Duration::from_secs(300)));
    }
}
