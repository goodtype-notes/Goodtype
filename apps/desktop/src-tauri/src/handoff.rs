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
    new_folder: Option<String>,
}
struct Proposal {
    confirmation: Option<ImportConfirmation>,
    created: Instant,
    bytes: Vec<u8>,
    link: Link,
    addon_id: String,
}
#[derive(Default)]
pub struct Intake(
    std::sync::Mutex<BTreeMap<String, Proposal>>,
    std::sync::Mutex<BTreeMap<String, (Instant, Display)>>,
    std::sync::Mutex<Option<String>>,
    std::sync::Mutex<Option<String>>,
);
fn expired(created: Instant, now: Instant) -> bool {
    now.duration_since(created) >= Duration::from_secs(300)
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
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeviceState {
    pub folder: Option<String>,
    #[serde(default)]
    pub last_folder: String,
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
    pub root: String,
    pub group_title: String,
    #[serde(default, skip_deserializing, skip_serializing_if = "String::is_empty")]
    pub notebook_title: String,
}
impl Intake {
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
fn same_group(key: &str, target: &Target, group: &str) -> bool {
    target.group == group || (target.group.is_empty() && key == group)
}
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetLookup {
    path: Option<String>,
    folder: Option<String>,
    notebook_title: Option<String>,
    has_group: bool,
}
pub(crate) struct ConfirmedImport {
    pub addon_id: String,
    pub group: String,
    pub target: Option<Target>,
    pub last_folder: Option<String>,
}
impl Intake {
    pub(crate) fn consume_import(
        &self,
        id: &str,
        root: &Path,
        source_path: &str,
    ) -> Result<ConfirmedImport, String> {
        self.sweep();
        let mut proposals = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let proposal = proposals.get_mut(id).ok_or("handoff.expired")?;
        let confirmation = proposal
            .confirmation
            .as_ref()
            .filter(|c| c.root == root && c.source_path == source_path)
            .ok_or("handoff.invalid")?;
        let target = Some(Target {
            root: root.to_string_lossy().into_owned(),
            group: proposal.link.group.clone(),
            subgroup: proposal.link.subgroup.clone(),
            subgroup_label: proposal.link.subgroup_label.clone(),
            group_title: proposal.link.group_title.clone(),
            notebook_title: String::new(),
        });
        let last_folder = confirmation.new_folder.clone();
        proposal.confirmation = None;
        Ok(ConfirmedImport {
            addon_id: proposal.addon_id.clone(),
            group: target_key(&proposal.link.group, proposal.link.subgroup.as_deref()),
            target,
            last_folder,
        })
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
    let raw = app
        .state::<Intake>()
        .1
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&proposal_id)
        .filter(|(_, d)| d.status == "failed")
        .map(|(_, d)| d.raw.clone())
        .ok_or("handoff.expired")?;
    handoff_dismiss(app.state(), proposal_id);
    receive(app, raw);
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
#[tauri::command]
pub async fn handoff_accept(
    app: tauri::AppHandle,
    root: String,
    proposal_id: String,
    new_notebook: Option<bool>,
) -> Result<String, String> {
    app.state::<Intake>().sweep();
    let (bytes, link, addon_id) = {
        let state = app.state::<Intake>();
        let proposals = state.0.lock().unwrap_or_else(|e| e.into_inner());
        let p = proposals.get(&proposal_id).ok_or("handoff.expired")?;
        (p.bytes.clone(), p.link.clone(), p.addon_id.clone())
    };
    let check_app = app.clone();
    let check_id = addon_id.clone();
    let enabled = tauri::async_runtime::spawn_blocking(move || {
        crate::addons::handoffs::owners(&check_app)
            .is_ok_and(|sources| sources.iter().any(|s| s.addon_id == check_id))
    })
    .await
    .map_err(|e| e.to_string())?;
    if !enabled {
        return Err("handoff.noOwner".into());
    }
    let check_app = app.clone();
    let check_root = root.clone();
    let (_, parent) = tauri::async_runtime::spawn_blocking(move || {
        crate::library::handoff_location(&check_app, &check_app.state(), Path::new(&check_root))
    })
    .await
    .map_err(|e| e.to_string())??;
    let reference = crate::notebook::store_imported_pdf(
        &app.state(),
        &app.state(),
        root.clone(),
        link.file,
        bytes,
    )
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
        new_folder: new_notebook.unwrap_or(false).then_some(parent),
    });

    Ok(reference)
}
fn lookup_targets(
    targets: &BTreeMap<String, Target>,
    group: &str,
    subgroup: Option<&str>,
    mut location: impl FnMut(&Target) -> Option<(String, String)>,
) -> TargetLookup {
    let mut result = TargetLookup::default();
    let exact = target_key(group, subgroup);
    let mut candidates: Vec<_> = targets
        .iter()
        .filter(|(k, t)| same_group(k, t, group))
        .collect();
    candidates.sort_by_key(|(key, _)| *key != &exact);
    for (key, target) in candidates {
        result.has_group = true;
        let Some((path, folder)) = location(target) else {
            continue;
        };
        if target.subgroup.as_deref() == subgroup && (key == &exact || target.group.is_empty()) {
            result.path = Some(path);
            result.folder = Some(folder);
            result.notebook_title = Some(
                target
                    .root
                    .rsplit(['\\', '/'])
                    .next()
                    .unwrap_or_default()
                    .into(),
            );
            return result;
        }
        if result.folder.is_none() {
            result.folder = Some(folder);
        }
    }
    result
}

#[tauri::command]
pub async fn handoff_linked_notebook(
    app: tauri::AppHandle,
    roots: tauri::State<'_, crate::workspace::AllowedRoots>,
    addon_id: String,
    group: String,
    subgroup: Option<String>,
) -> Result<TargetLookup, String> {
    let roots = crate::workspace::AllowedRoots(roots.0.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let state = crate::addons::handoffs::state(&app, &addon_id)?;
        let mut result = lookup_targets(&state.targets, &group, subgroup.as_deref(), |target| {
            crate::library::handoff_location(&app, &roots, Path::new(&target.root)).ok()
        });
        if result.folder.is_none() {
            let library = crate::library::current_root(&app, &roots)?;
            result.folder = Some(valid_last_folder(&library, &state.last_folder));
        }
        Ok(result)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn handoff_forget(
    app: tauri::AppHandle,
    addon_id: String,
    group: String,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::addons::handoffs::forget(&app, &addon_id, &group)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn handoff_state(app: tauri::AppHandle, addon_id: String) -> Result<DeviceState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut state = crate::addons::handoffs::state(&app, &addon_id)?;
        for target in state.targets.values_mut() {
            let root = Path::new(&target.root);
            target.notebook_title =
                crate::store::read_bounded(&root.join("goodtype.json"), 1024 * 1024)
                    .ok()
                    .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
                    .and_then(|value| {
                        value
                            .get("title")
                            .and_then(|v| v.as_str())
                            .map(str::to_owned)
                    })
                    .unwrap_or_else(|| {
                        root.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned()
                    });
        }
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
        let target = crate::library::resolve(&library, &folder)?;
        if !target.is_dir() || crate::library::is_notebook(&target) {
            return Err("handoff.outsideLibrary".into());
        }
        #[cfg(windows)]
        windows::open_source(&open.url)?;
        #[cfg(not(windows))]
        {
            let _ = open;
            return Err("handoff.openSourceFailed".into());
        }
        #[cfg(windows)]
        {
            crate::addons::handoffs::set_last_folder(&app, &addon_id, folder)?;
            Ok(())
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

fn valid_last_folder(library: &Path, folder: &str) -> String {
    if crate::library::resolve(library, folder)
        .is_ok_and(|p| p.is_dir() && !crate::library::is_notebook(&p))
    {
        folder.into()
    } else {
        String::new()
    }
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
    #[test]
    fn handoff_subgroups_have_exact_targets_and_group_folder_fallbacks() {
        let mut targets = BTreeMap::new();
        for (subgroup, root) in [
            ("lecture", "subject/lectures"),
            ("exercise", "subject/exercises"),
        ] {
            targets.insert(
                target_key("group", Some(subgroup)),
                Target {
                    group: "group".into(),
                    subgroup: Some(subgroup.into()),
                    root: root.into(),
                    ..Default::default()
                },
            );
        }
        let locate = |t: &Target| Some((t.root.clone(), "subject".into()));
        assert_eq!(
            lookup_targets(&targets, "group", Some("exercise"), locate)
                .path
                .as_deref(),
            Some("subject/exercises")
        );
        let other = lookup_targets(&targets, "group", Some("exam"), locate);
        assert!(other.has_group);
        assert!(other.path.is_none());
        assert_eq!(other.folder.as_deref(), Some("subject"));
        assert!(!lookup_targets(&targets, "unknown", Some("exam"), locate).has_group);
        targets.insert(
            "group".into(),
            serde_json::from_str(r#"{"root":"subject/legacy","groupTitle":"Group"}"#).unwrap(),
        );
        assert_eq!(
            lookup_targets(&targets, "group", None, locate)
                .path
                .as_deref(),
            Some("subject/legacy")
        );
        targets.insert(
            target_key("group", None),
            Target {
                group: "group".into(),
                root: "subject/new-group".into(),
                ..Default::default()
            },
        );
        assert_eq!(
            lookup_targets(&targets, "group", None, locate)
                .path
                .as_deref(),
            Some("subject/new-group")
        );
        let (decl, fixture) = fixture();
        let link = parse(fixture["missingTitles"].as_str().unwrap(), &decl).unwrap();
        assert!(link.subgroup.is_none());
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
                },
            ),
        );
        state.0.lock().unwrap().insert(
            "id".into(),
            Proposal {
                confirmation: Some(ImportConfirmation {
                    root: root.clone(),
                    source_path: "references/copied.pdf".into(),
                    new_folder: None,
                }),
                created: now,
                bytes: vec![],
                link,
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
        assert!(confirmed.target.is_some());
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

#[cfg(test)]
#[test]
fn handoff_last_folder_is_persisted_and_validated_at_use() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir(home.path().join("subject")).unwrap();
    assert_eq!(valid_last_folder(home.path(), "subject"), "subject");
    for folder in ["missing", "../escape", "C:/outside"] {
        assert_eq!(valid_last_folder(home.path(), folder), "");
    }
    std::fs::remove_dir(home.path().join("subject")).unwrap();
    assert_eq!(valid_last_folder(home.path(), "subject"), "");
    let state = DeviceState {
        last_folder: "subject".into(),
        ..Default::default()
    };
    let encoded = serde_json::to_string(&state).unwrap();
    assert_eq!(
        serde_json::from_str::<DeviceState>(&encoded)
            .unwrap()
            .last_folder,
        "subject"
    );
}
