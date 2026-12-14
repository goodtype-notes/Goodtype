//! Declarative link routes. Packages supply data; only the host receives files.
use super::*;
use std::collections::BTreeMap;
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Version {
    pub param: String,
    pub value: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FileRule {
    pub param: String,
    pub pattern: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Text {
    pub param: String,
    pub max_length: usize,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Detail {
    Enum(EnumDetail),
    Integer(IntegerDetail),
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EnumDetail {
    pub param: String,
    pub r#enum: BTreeMap<String, String>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct IntegerDetail {
    pub param: String,
    pub integer: [u32; 2],
    pub label: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Declaration {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "optional_open"
    )]
    pub open: Option<Open>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "optional_subgroup"
    )]
    pub subgroup: Option<Subgroup>,
    pub route: String,
    pub folder: String,
    pub version: Version,
    pub file: FileRule,
    pub group: Text,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "optional_text"
    )]
    pub group_title: Option<Text>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "optional_text"
    )]
    pub title: Option<Text>,
    #[serde(default)]
    pub details: Vec<Detail>,
    /// Subgroups that share another subgroup's folder link while the user's switch is on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub followers: Vec<Follower>,
    pub label: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Follower {
    pub subgroup: String,
    pub follows: String,
    /// String key for the settings switch.
    pub label: String,
    /// String key naming both subgroups together, used while they share a link.
    pub combined_label: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Tables {
    pub en: BTreeMap<String, String>,
    pub de: BTreeMap<String, String>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub addon_id: String,
    pub declaration: Declaration,
    pub strings: Tables,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Subgroup {
    pub param: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Open {
    pub url: String,
    pub label: String,
}
fn optional_open<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<Open>, D::Error> {
    Open::deserialize(input).map(Some)
}
fn open_url(value: &str) -> bool {
    value.len() <= 512
        && value.starts_with("https://")
        && !value
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
        && !value[8..]
            .split(['/', '?', '#'])
            .next()
            .unwrap_or_default()
            .is_empty()
        && !value[8..]
            .split(['/', '?', '#'])
            .next()
            .unwrap_or_default()
            .contains('@')
        && tauri::Url::parse(value).is_ok_and(|url| {
            url.scheme() == "https"
                && url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
        })
}
fn optional_subgroup<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<Subgroup>, D::Error> {
    Subgroup::deserialize(input).map(Some)
}
fn optional_text<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<Text>, D::Error> {
    Text::deserialize(input).map(Some)
}
impl Declaration {
    /// Subgroup values and their string keys, from the enum detail the subgroup names.
    pub fn subgroups(&self) -> Option<&BTreeMap<String, String>> {
        let param = &self.subgroup.as_ref()?.param;
        self.details.iter().find_map(|d| match d {
            Detail::Enum(e) if &e.param == param => Some(&e.r#enum),
            _ => None,
        })
    }
    pub fn valid(&self, strings: &Tables) -> bool {
        let key = |key: &str| {
            manifest::string_key(key)
                && [&strings.en, &strings.de].into_iter().all(|table| {
                    table
                        .get(key)
                        .is_some_and(|value| !value.is_empty() && !value.contains(['{', '}']))
                })
        };
        let mut params = HashSet::new();
        let mut param = |value: &str| {
            !value.is_empty()
                && value.len() <= 48
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                && params.insert(value.to_owned())
        };
        self.open
            .as_ref()
            .is_none_or(|o| open_url(&o.url) && key(&o.label))
            && manifest::identifier(&self.route)
            && (1..=48).contains(&self.folder.len())
            && self
                .folder
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b" _-".contains(&b))
            && self.file.pattern == "hex16-pdf"
            && key(&self.label)
            && param(&self.version.param)
            && !self.version.value.is_empty()
            && self.version.value.len() <= 200
            && param(&self.file.param)
            && std::iter::once(&self.group)
                .chain(self.group_title.iter())
                .chain(self.title.iter())
                .all(|t| param(&t.param) && (1..=200).contains(&t.max_length))
            && self.subgroup.as_ref().is_none_or(|s| {
                self.details
                    .iter()
                    .any(|d| matches!(d,Detail::Enum(e) if e.param == s.param))
            })
            && self.details.len() <= 4
            && self.followers.len() <= 4
            && self.followers.iter().all(|f| {
                self.subgroups().is_some_and(|values| {
                    f.subgroup != f.follows
                        && values.contains_key(&f.subgroup)
                        && values.contains_key(&f.follows)
                        && !self.followers.iter().any(|g| g.subgroup == f.follows)
                }) && key(&f.label)
                    && key(&f.combined_label)
            })
            && self
                .followers
                .iter()
                .map(|f| &f.subgroup)
                .collect::<HashSet<_>>()
                .len()
                == self.followers.len()
            && self.details.iter().all(|d| match d {
                Detail::Enum(d) => {
                    param(&d.param)
                        && (1..=16).contains(&d.r#enum.len())
                        && d.r#enum
                            .iter()
                            .all(|(v, k)| manifest::identifier(v) && key(k))
                }
                Detail::Integer(d) => {
                    param(&d.param)
                        && d.integer[0] <= d.integer[1]
                        && d.integer[1] <= 1_000_000
                        && key(&d.label)
                }
            })
    }
}
pub(super) fn load(
    addon: &Addon,
    root: &Path,
    strings: &manifest::Strings,
    paths: &[String],
) -> Result<Option<Source>, String> {
    let Some(path) = paths.first() else {
        return Ok(None);
    };
    if paths.len() != 1 {
        return Err("invalid handoff count".into());
    }
    let session::Strict(value) =
        serde_json::from_slice(&read_bounded(&root.join(path), 16 * 1024)?)
            .map_err(|e| e.to_string())?;
    let declaration: Declaration = serde_json::from_value(value).map_err(|e| e.to_string())?;
    let strings = Tables {
        en: strings.en.clone(),
        de: strings.de.clone(),
    };
    if !declaration.valid(&strings)
        || addon.approved_handoff_route() != Some(declaration.route.as_str())
    {
        return Err("invalid handoff declaration or unapproved route".into());
    }
    Ok(Some(Source {
        addon_id: addon.id.into(),
        declaration,
        strings,
    }))
}
pub(crate) fn sources(
    app: &tauri::AppHandle,
    include_disabled: bool,
) -> Result<Vec<Source>, String> {
    let policy = manager::policy(app)?;
    let mut sources = Vec::new();
    if !include_disabled && !platform_supported() {
        return Ok(sources);
    }
    for addon in CATALOG
        .iter()
        .filter(|a| a.approved_handoff_route().is_some())
    {
        if !include_disabled && !policy.addons.get(addon.id).is_some_and(|p| p.enabled) {
            continue;
        }
        let Some((version, path)) = install_dir(app, addon)?.active() else {
            continue;
        };
        if !include_disabled
            && registry::current(app)
                .ok()
                .and_then(|r| r.unrunnable(addon, &version))
                .is_some()
        {
            continue;
        }
        let Ok(manifest) = manager::installed(addon, &path, &version, true) else {
            continue;
        };
        if let Some(contents) = manifest.contents
            && let Some(source) = load(addon, &path, &manifest.strings, &contents.handoffs)?
        {
            sources.push(source);
        }
    }
    Ok(sources)
}
fn claim_sources(sources: Vec<Source>) -> Vec<Source> {
    let mut routes = HashSet::new();
    sources
        .into_iter()
        .filter(|s| routes.insert(s.declaration.route.clone()))
        .collect()
}
pub(crate) fn owners(app: &tauri::AppHandle) -> Result<Vec<Source>, String> {
    Ok(claim_sources(sources(app, false)?))
}
pub(crate) fn conflicts(app: &tauri::AppHandle, id: &str) -> bool {
    let Some(route) = CATALOG
        .iter()
        .find(|a| a.id == id)
        .and_then(|a| a.approved_handoff_route())
    else {
        return false;
    };
    owners(app).is_ok_and(|owners| {
        owners
            .iter()
            .any(|s| s.declaration.route == route && s.addon_id != id)
    })
}

pub(crate) fn state(
    app: &tauri::AppHandle,
    id: &str,
) -> Result<crate::handoff::DeviceState, String> {
    if !sources(app, true)?.iter().any(|s| s.addon_id == id) {
        return Err("handoff.noOwner".into());
    }
    Ok(manager::policy(app)?
        .handoffs
        .remove(id)
        .unwrap_or_default())
}
/// Device state with legacy notebook links migrated (persisted once) and links outside the
/// current library hidden.
pub(crate) fn library_state(
    app: &tauri::AppHandle,
    id: &str,
    library: &Path,
) -> Result<crate::handoff::DeviceState, String> {
    let mut state = state(app, id)?;
    if state.migrate_targets(library) {
        let targets = state.targets.clone();
        manager::patch(app, |p| {
            if let Some(stored) = p.handoffs.get_mut(id) {
                stored.targets = targets;
            }
        })?;
    }
    state.retain_valid_targets(library);
    Ok(state)
}
pub(crate) fn link(app: &tauri::AppHandle, link: crate::handoff::FolderLink) -> Result<(), String> {
    manager::patch(app, |p| {
        // Removal/disable may race a confirmed page transaction; never revive its state.
        if !p
            .addons
            .get(&link.addon_id)
            .is_some_and(|pref| pref.enabled)
        {
            return;
        }
        p.handoffs
            .entry(link.addon_id)
            .or_default()
            .targets
            .insert(link.key, link.target);
    })
}
pub(crate) fn forget(app: &tauri::AppHandle, id: &str, key: &str) -> Result<(), String> {
    manager::patch(app, |p| {
        if let Some(state) = p.handoffs.get_mut(id) {
            state.targets.remove(key);
        }
    })
}
pub(crate) fn change_link(
    app: &tauri::AppHandle,
    id: &str,
    key: &str,
    folder: String,
) -> Result<(), String> {
    let library = crate::library::current_root(app, &app.state())?;
    crate::handoff::validate_folder(&library, &folder)?;
    library_state(app, id, &library)?
        .targets
        .get(key)
        .ok_or("handoff.expired")?;
    manager::patch(app, |p| {
        if let Some(target) = p.handoffs.get_mut(id).and_then(|s| s.targets.get_mut(key)) {
            target.folder = Some(folder);
        }
    })
}
pub(crate) fn set_follower(
    app: &tauri::AppHandle,
    id: &str,
    subgroup: String,
    enabled: bool,
) -> Result<(), String> {
    let source = sources(app, true)?
        .into_iter()
        .find(|s| s.addon_id == id)
        .ok_or("handoff.noOwner")?;
    if !source
        .declaration
        .followers
        .iter()
        .any(|f| f.subgroup == subgroup)
    {
        return Err("handoff.invalid".into());
    }
    manager::patch(app, |p| {
        p.handoffs
            .entry(id.into())
            .or_default()
            .followers
            .insert(subgroup, enabled);
    })
}
pub(crate) fn set_folder(
    app: &tauri::AppHandle,
    id: &str,
    folder: Option<String>,
) -> Result<(), String> {
    state(app, id)?;
    if folder.as_deref().is_some_and(|f| !valid_override(f)) {
        return Err("handoff.localFolder".into());
    }
    manager::patch(app, |p| {
        p.handoffs.entry(id.into()).or_default().folder = folder;
    })
}

/// A folder on this computer. Intake reads the override on every link, so a share (`\\server`,
/// `\\?\UNC\`) would make a link open a network connection, which handoffs never do (ADR 0051).
fn valid_override(folder: &str) -> bool {
    Path::new(folder).is_absolute() && !folder.starts_with(r"\\") && !folder.starts_with("//")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_handoff_folder_override_must_be_a_local_absolute_path() {
        assert!(!valid_override("Downloads"));
        assert!(!valid_override(r"\\server\share\x"));
        assert!(!valid_override(r"\\?\UNC\server\share\x"));
        assert!(!valid_override("//server/share/x"));
        #[cfg(windows)]
        assert!(valid_override(r"C:\Users\x\Downloads"));
    }
    #[test]
    fn handoff_routes_have_only_the_first_owner() {
        let declaration: Declaration = serde_json::from_str(include_str!(
            "../../../../../fixtures/addon-handoff/opal-handoff/content/handoffs/opal.json"
        ))
        .unwrap();
        let first = Source {
            addon_id: "first".into(),
            declaration,
            strings: Tables {
                en: BTreeMap::new(),
                de: BTreeMap::new(),
            },
        };
        let mut second = first.clone();
        second.addon_id = "second".into();
        let owners = claim_sources(vec![first, second]);
        assert_eq!(owners.len(), 1);
        assert_eq!(owners[0].addon_id, "first");
    }
    #[test]
    fn handoff_declaration_fixtures_validate_and_roundtrip() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../fixtures/addon-handoff/opal-handoff");
        let value: serde_json::Value =
            serde_json::from_slice(&fs::read(root.join("goodtype-addon.json")).unwrap()).unwrap();
        let strings: Tables = serde_json::from_value(value["strings"].clone()).unwrap();
        let declaration: Declaration =
            serde_json::from_slice(&fs::read(root.join("content/handoffs/opal.json")).unwrap())
                .unwrap();
        assert!(declaration.valid(&strings));
        let round = serde_json::to_value(&declaration).unwrap();
        let schema: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../formats/addon-manifest-v1.schema.json"
        ))
        .unwrap();
        let shape = &schema["$defs"]["handoffDeclaration"];
        assert!(
            round
                .as_object()
                .unwrap()
                .keys()
                .all(|key| shape["properties"].get(key).is_some())
        );
        assert!(
            shape["required"]
                .as_array()
                .unwrap()
                .iter()
                .all(|key| round.get(key.as_str().unwrap()).is_some())
        );
        let invalid: Vec<serde_json::Value> = serde_json::from_str(include_str!(
            "../../../../../fixtures/addon-handoff/invalid-declarations.json"
        ))
        .unwrap();
        for fixture in invalid {
            assert!(
                !serde_json::from_value::<Declaration>(fixture["declaration"].clone())
                    .is_ok_and(|d| d.valid(&strings)),
                "{}",
                fixture["name"]
            );
        }
        let home = tempfile::tempdir().unwrap();
        fs::create_dir_all(home.path().join("content/handoffs")).unwrap();
        let mut oversized = serde_json::to_vec(&declaration).unwrap();
        oversized.resize(16 * 1024 + 1, b' ');
        fs::write(
            home.path().join("content/handoffs/too-large.json"),
            oversized,
        )
        .unwrap();
        let catalog_addon = CATALOG
            .iter()
            .find(|a| a.id == value["id"].as_str().unwrap())
            .unwrap();
        let table = manifest::Strings {
            en: strings.en.clone(),
            de: strings.de.clone(),
        };
        assert!(
            load(
                catalog_addon,
                home.path(),
                &table,
                &["content/handoffs/too-large.json".into()]
            )
            .is_err()
        );
        for invalid_param in ["item", "absent"] {
            let mut invalid = declaration.clone();
            invalid.subgroup = Some(Subgroup {
                param: invalid_param.into(),
            });
            assert!(!invalid.valid(&strings));
        }
        for url in [
            "http://example.org",
            "https://user@example.org",
            "https://user:pw@example.org",
            "https://@example.org",
            "https://",
            "https://example.org/\\evil",
            "https://example.org/ a",
        ] {
            assert!(!open_url(url), "{url}");
        }
        assert!(!open_url(&format!(
            "https://example.org/{}",
            "a".repeat(512)
        )));
        assert!(open_url("https://bildungsportal.sachsen.de/opal/"));
        let mut missing = strings.clone();
        missing.de.remove("source");
        assert!(!declaration.valid(&missing));
        let mut tokens = strings.clone();
        tokens.en.insert("number".into(), "No. {n}".into());
        assert!(!declaration.valid(&tokens));
    }
}
