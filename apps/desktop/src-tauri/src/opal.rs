//! ADR 0051: bounded, local PDF handoff proposals. No network authority.
use serde::Serialize;
use std::{
    collections::BTreeMap,
    path::Path,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    #[serde(skip_serializing)]
    pub file: String,
    pub course: String,
    pub course_title: String,
    pub title: String,
    pub category: Option<String>,
    pub item: Option<u16>,
}
fn decode(value: &str) -> Result<String, String> {
    let mut bytes = Vec::new();
    let mut input = value.bytes();
    while let Some(b) = input.next() {
        if b == b'%' {
            let a = input.next().and_then(|v| (v as char).to_digit(16));
            let b = input.next().and_then(|v| (v as char).to_digit(16));
            bytes.push((a.ok_or("opal.invalid")? * 16 + b.ok_or("opal.invalid")?) as u8);
        } else {
            bytes.push(b);
        }
    }
    String::from_utf8(bytes).map_err(|_| "opal.invalid".into())
}
pub fn valid_filename(file: &str) -> bool {
    file.len() == 20
        && file.ends_with(".pdf")
        && file.as_bytes()[..16]
            .iter()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
}
pub fn parse(raw: &str) -> Result<Link, String> {
    if raw.chars().count() > 2000 || raw.len() > 4096 {
        return Err("opal.invalid".into());
    }
    let query = raw
        .strip_prefix("goodtype://import?")
        .ok_or("opal.invalid")?;
    let mut params = BTreeMap::new();
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').ok_or("opal.invalid")?;
        let key = decode(key)?;
        if [
            "v",
            "file",
            "course",
            "courseTitle",
            "title",
            "category",
            "item",
        ]
        .contains(&key.as_str())
            && params.insert(key, decode(value)?).is_some()
        {
            return Err("opal.invalid".into());
        }
    }
    if params.get("v").map(String::as_str) != Some("1") {
        return Err("opal.version".into());
    }
    let file = params.remove("file").ok_or("opal.invalid")?;
    if !valid_filename(&file) {
        return Err("opal.invalid".into());
    }
    let course = params.remove("course").ok_or("opal.invalid")?;
    if !(1..=200).contains(&course.chars().count()) {
        return Err("opal.invalid".into());
    }
    let course_title = params.remove("courseTitle").unwrap_or_default();
    let title = params.remove("title").unwrap_or_default();
    if course_title.chars().count() > 200 || title.chars().count() > 200 {
        return Err("opal.invalid".into());
    }
    let category = params.remove("category");
    if category.as_ref().is_some_and(|c| {
        !["lecture", "exercise", "solution", "exam", "other"].contains(&c.as_str())
    }) {
        return Err("opal.invalid".into());
    }
    let item = params
        .remove("item")
        .map(|s| {
            if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
                return Err("opal.invalid");
            }
            s.parse::<u16>()
                .ok()
                .filter(|n| *n <= 9999)
                .ok_or("opal.invalid")
        })
        .transpose()?;
    Ok(Link {
        file,
        course,
        course_title,
        title,
        category,
        item,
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
struct Proposal {
    created: Instant,
    bytes: Vec<u8>,
    link: Link,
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
    pub id: String,
    pub link: Link,
    pub status: String,
    pub folder: String,
    pub error: Option<String>,
}
#[tauri::command]
pub fn opal_proposals(state: tauri::State<'_, Intake>) -> Vec<Display> {
    state.sweep();
    let mut display = state.1.lock().unwrap_or_else(|e| e.into_inner());
    display.retain(|_, (created, _)| !expired(*created, Instant::now()));
    display.values().map(|(_, d)| d.clone()).collect()
}
#[tauri::command]
pub async fn opal_accept(
    app: tauri::AppHandle,
    root: String,
    proposal_id: String,
    remember: bool,
) -> Result<String, String> {
    use tauri::Manager;
    if !crate::settings::load_app_settings(app.clone())?.opal_enabled {
        return Err("opal.disabled".into());
    }
    app.state::<Intake>().sweep();
    let (bytes, link) = {
        let state = app.state::<Intake>();
        let proposals = state.0.lock().unwrap_or_else(|e| e.into_inner());
        let proposal = proposals.get(&proposal_id).ok_or("opal.expired")?;
        if expired(proposal.created, Instant::now()) {
            return Err("opal.expired".into());
        }
        (proposal.bytes.clone(), proposal.link.clone())
    };
    let reference = crate::notebook::store_imported_pdf(
        &app.state(),
        &app.state(),
        root.clone(),
        link.file,
        bytes,
    )
    .await
    .map_err(|e| e.to_string())?;
    if remember {
        crate::settings::update_opal_course(
            app,
            link.course,
            Some(CourseLink {
                root,
                course_title: link.course_title,
            }),
        )
        .await?;
    }
    Ok(reference)
}
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{apply, forward, receive};
#[cfg(not(windows))]
pub fn apply(_: &tauri::AppHandle, _: &crate::settings::AppSettings) -> Result<(), String> {
    Ok(())
}
#[cfg(not(windows))]
pub fn forward(_: Option<&str>) -> bool {
    false
}
#[cfg(not(windows))]
pub fn receive(_: tauri::AppHandle, _: String) {}
#[tauri::command]
pub async fn opal_pick_folder(
    app: tauri::AppHandle,
    ui_language: Option<String>,
) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title(crate::settings::dialog_label(
                ui_language.as_deref(),
                "Choose handoff folder",
                "Übergabeordner auswählen",
            ))
            .blocking_pick_folder()
            .map(|file| {
                file.into_path()
                    .map(|p| p.to_string_lossy().into_owned())
                    .map_err(|e| e.to_string())
            })
            .transpose()
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn opal_error(state: tauri::State<'_, Intake>) -> Option<String> {
    state.2.lock().unwrap_or_else(|e| e.into_inner()).take()
}

#[tauri::command]
pub fn opal_dismiss(state: tauri::State<'_, Intake>, proposal_id: String) {
    state.sweep();
    let mut proposals = state.0.lock().unwrap_or_else(|e| e.into_inner());
    let mut displays = state.1.lock().unwrap_or_else(|e| e.into_inner());
    proposals.remove(&proposal_id);
    displays.remove(&proposal_id);
}
#[tauri::command]
pub async fn opal_linked_notebook(
    app: tauri::AppHandle,
    roots: tauri::State<'_, crate::workspace::AllowedRoots>,
    course: String,
) -> Result<Option<String>, String> {
    let roots = crate::workspace::AllowedRoots(roots.0.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let settings = crate::settings::load_app_settings(app)?;
        let Some(link) = settings.opal_courses.get(&course) else {
            return Ok(None);
        };
        let root = Path::new(&link.root);
        if !root.join("goodtype.json").is_file() {
            return Ok(None);
        }
        crate::workspace::allow_root(&roots, root)
            .and_then(crate::workspace::path_string)
            .map(Some)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Clone, Debug, serde::Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseLink {
    pub root: String,
    pub course_title: String,
}
// Drop legacy frontend-authored string grants rather than admitting their roots.
pub(crate) fn deserialize_courses<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, CourseLink>, D::Error> {
    let values =
        <BTreeMap<String, serde_json::Value> as serde::Deserialize>::deserialize(deserializer)?;
    Ok(values
        .into_iter()
        .filter_map(|(key, value)| serde_json::from_value(value).ok().map(|link| (key, link)))
        .collect())
}
#[tauri::command]
pub async fn opal_forget(app: tauri::AppHandle, course: String) -> Result<(), String> {
    crate::settings::update_opal_course(app, course, None).await
}
impl Intake {
    fn sweep(&self) {
        let now = Instant::now();
        let mut proposals = self.0.lock().unwrap_or_else(|e| e.into_inner());
        proposals.retain(|_, p| !expired(p.created, now));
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
        proposals.retain(|id, _| displays.contains_key(id));
    }
}
#[tauri::command]
pub fn opal_registration_status(state: tauri::State<'_, Intake>) -> Option<String> {
    state.3.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn link(file: &str) -> String {
        format!("goodtype://import?v=1&file={file}&course=a&courseTitle=Math&title=PDF")
    }
    #[test]
    fn contract() {
        assert!(parse(&link("0123456789abcdef.pdf")).is_ok());
        for file in [
            "../0123456789abcdef.pdf",
            "C:%5c0123456789abcdef.pdf",
            "%2f0123456789abcdef.pdf",
            "0123456789ABCDEF.pdf",
            "0123456789abcdeg.pdf",
        ] {
            assert!(parse(&link(file)).is_err());
        }
        assert_eq!(
            parse(&link("0123456789abcdef.pdf").replace("v=1", "v=2")).unwrap_err(),
            "opal.version"
        );
        assert!(parse(&(link("0123456789abcdef.pdf") + "&item=10000")).is_err());
        assert!(parse(&(link("0123456789abcdef.pdf") + "&category=video")).is_err());
        assert!(parse(&(link("0123456789abcdef.pdf") + "&ignored=ok")).is_ok());
        assert!(parse(&(link("0123456789abcdef.pdf") + &"x".repeat(2001))).is_err());
    }
    #[test]
    fn field_limits_and_encoding() {
        let base = link("0123456789abcdef.pdf");
        assert!(parse(&base.replace("course=a", "course=")).is_err());
        assert!(parse(&base.replace("course=a", &format!("course={}", "a".repeat(201)))).is_err());
        assert!(parse(&base.replace("title=PDF", &format!("title={}", "a".repeat(201)))).is_err());
        assert!(
            parse(&base.replace(
                "courseTitle=Math",
                &format!("courseTitle={}", "a".repeat(201))
            ))
            .is_err()
        );
        assert_eq!(
            parse(&base.replace("title=PDF", "title=%C3%9Cbung%20%26%20x"))
                .unwrap()
                .title,
            "\u{dc}bung & x"
        );
        for item in ["-1", "1.0", "", "65536"] {
            assert!(parse(&format!("{base}&item={item}")).is_err());
        }
        assert_eq!(
            parse(&format!("{base}&item=9999")).unwrap().item,
            Some(9999)
        );
        assert!(parse(&format!("{base}&v=1")).is_err());
        assert!(parse(&base.replace("title=PDF", "title=%zz")).is_err());
    }
    #[test]
    fn released_extension_links() {
        let link = parse("goodtype://import?v=1&file=512a05ec1a76d1f8.pdf&course=10968662020&courseTitle=Aerodynamik&title=aero1_A06.pdf&category=exercise&item=6").unwrap();
        assert_eq!(link.course, "10968662020");
        assert_eq!(link.course_title, "Aerodynamik");
        assert_eq!(link.category.as_deref(), Some("exercise"));
        assert_eq!(link.item, Some(6));
        let absent =
            parse("goodtype://import?v=1&file=512a05ec1a76d1f8.pdf&course=10968662020").unwrap();
        assert!(absent.title.is_empty());
        assert!(absent.course_title.is_empty());
    }
    #[test]
    fn proposal_entries_expire_and_finished_displays_are_bounded() {
        let state = Intake::default();
        let now = Instant::now();
        for index in 0..12 {
            let id = index.to_string();
            state.1.lock().unwrap().insert(
                id.clone(),
                (
                    now,
                    Display {
                        id,
                        link: parse(&link("0123456789abcdef.pdf")).unwrap(),
                        status: "failed".into(),
                        folder: String::new(),
                        error: Some("opal.pdf".into()),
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
    fn registration() {
        assert_eq!(
            command(r"C:\Apps\Goodtype.exe"),
            r#""C:\Apps\Goodtype.exe" "%1""#
        );
        assert!(is_ours(&command(r"C:\Apps\Goodtype.exe")));
        assert!(!is_ours(&command(r"C:\Apps\foreign.exe")));
        assert!(!is_ours(r#""C:\Goodtype.exe" "%1" --extra"#));
    }
    #[test]
    fn downloads_and_expiry() {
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
