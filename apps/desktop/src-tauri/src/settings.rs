//! App-local settings and the recent/pinned notebook list.
//!
//! Both files live in the app configuration directory, never inside a notebook: they are
//! device preferences and navigation history, not canonical notebook content.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use tauri::Manager;

pub(crate) static SETTINGS_WRITES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
pub(crate) static PAGE_WRITES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

static DEVELOPER_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// Initialized before addon startup; subsequent publication follows successful settings writes.
pub(crate) fn initialize_developer_mode(app: &tauri::AppHandle) -> Result<(), String> {
    let settings = read_config::<AppSettings>(app, "settings.json")?;
    DEVELOPER_MODE.store(settings.developer_mode, std::sync::atomic::Ordering::SeqCst);
    Ok(())
}

pub(crate) fn developer_mode() -> bool {
    effective_developer_mode(
        cfg!(debug_assertions),
        DEVELOPER_MODE.load(std::sync::atomic::Ordering::SeqCst),
    )
}

fn is_false(value: &bool) -> bool {
    !value
}

fn settings_response(mut settings: AppSettings) -> AppSettings {
    settings.developer_mode_forced = cfg!(debug_assertions);
    settings
}

fn effective_developer_mode(debug: bool, enabled: bool) -> bool {
    debug || enabled
}

#[test]
fn developer_mode_requires_opt_in_in_release() {
    assert!(!effective_developer_mode(false, false));
    assert!(effective_developer_mode(false, true));
    assert!(effective_developer_mode(true, false));
    assert!(!AppSettings::default().developer_mode);
}

const MAX_SETTINGS_BYTES: usize = 64 * 1024;
// Page workers share this file with session/pin/move updates. Serialize the
// entire read/modify/write so an unrelated update cannot restore an older page.
static RECENTS_IO: std::sync::Mutex<()> = std::sync::Mutex::new(());

const MAX_RECENTS: usize = 30;

/// The frontend may have an unsaved session choice. Only supported language IDs select copy.
pub(crate) fn dialog_label<'a>(
    language: Option<&str>,
    english: &'a str,
    german: &'a str,
) -> &'a str {
    if language == Some("de") {
        german
    } else {
        english
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LassoTargets {
    pub handwriting: bool,
    pub highlighter: bool,
    pub shapes: bool,
    pub images: bool,
    pub text: bool,
}

impl Default for LassoTargets {
    fn default() -> Self {
        Self {
            handwriting: true,
            highlighter: true,
            shapes: true,
            images: true,
            text: true,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub developer_mode: bool,
    #[serde(skip_deserializing, skip_serializing_if = "is_false")]
    pub developer_mode_forced: bool,
    /// Response only: the settings file could not be read and was kept beside the original as
    /// `settings.json.corrupt-<ms>`. Network preferences stay off until the user saves.
    #[serde(skip_deserializing, skip_serializing_if = "is_false")]
    pub settings_set_aside: bool,
    pub theme_id: String,
    pub ai_helper: crate::helper::HelperSettings,
    pub ui_language: String,
    pub inline_text_font: String,
    pub pen_presets: Vec<PenPreset>,
    pub highlighter: PenPreset,
    /// Editable swatch rows. These are the palette the writer curates; a pen preset's `color`
    /// is merely which swatch that pen is currently set to. Keeping them separate is what lets
    /// a colour be added or edited without silently retargeting a pen.
    pub pen_swatches: Vec<String>,
    pub highlighter_swatches: Vec<String>,
    /// Width chips offered for each tool, in points.
    pub pen_widths: Vec<f64>,
    /// Line pattern per pen width chip, keyed by the width as the UI writes it. A width with no
    /// entry is solid, which is also how every older settings file reads.
    pub pen_width_patterns: std::collections::BTreeMap<String, String>,
    /// Gap factor per pen width chip for its pattern; a width with no entry uses 1.
    pub pen_width_spacings: std::collections::BTreeMap<String, f64>,
    pub highlighter_widths: Vec<f64>,
    /// Most-recently-used colours, newest first. This is how colours accumulate in practice.
    pub recent_colors: Vec<String>,
    /// Whether stylus pressure varies stroke width at all.
    pub pressure_enabled: bool,
    /// Highlighter-only: pens stay fully opaque so ink stays legible over figures.
    pub highlighter_opacity: f64,
    pub highlighter_straighten: bool,
    pub highlighter_behind_ink: bool,
    /// Whether highlighter strokes narrow at both ends. Off keeps a flat, full-width band.
    pub highlighter_taper: bool,
    /// Last explicit shape tool and its small, app-local drawing preferences.
    pub shape_kind: String,
    pub shape_fill: bool,
    /// Line pattern for the Shapes tool: "solid", "dashed" or "dotted".
    pub shape_pattern: String,
    pub shape_end_cap: goodtype_core::ShapeCap,
    /// Gap factor for the Shapes tool's pattern.
    pub shape_pattern_spacing: f64,
    pub shape_constrain: bool,
    /// Line ends and rectangle corners drawn or dragged with the Shapes tool meet nearby ends.
    pub shape_end_snap: bool,
    /// Moved objects meet the edges, centres and ports of other objects and show alignment guides.
    pub snap_to_objects: bool,
    /// Pen shortcut: pause at the end of a deliberate mark to promote it into a shape.
    pub draw_and_hold_shapes: bool,
    pub held_line_minimum_pt: f64,
    /// Where the undo and redo buttons sit; `auto` keeps them clear of the palette on their own.
    pub history_corner: String,
    pub eraser_size: String,
    pub calibration: PressureCalibration,
    pub undo_scope: UndoScope,
    pub palette_dock: String,
    /// Which side the full-height Typst source view opens on: "left" or "right".
    pub side_editor_dock: String,
    /// Width of that view in CSS pixels.
    pub side_editor_width: f64,
    pub reduced_motion: bool,
    /// Release velocity retained by one-finger touch panning. 1.0 is the original glide.
    pub touch_glide: f64,
    /// Keep Page text headings and display equations on whole paper rows.
    pub page_text_baseline_grid: bool,
    /// Visually wrap long Page text source lines without changing the Typst source.
    pub page_text_line_wrap: bool,
    /// Allow downloading Typst Universe packages on a cache miss. Cached packages
    /// keep working either way.
    pub remote_packages: bool,
    pub include_beta_releases: bool,
    pub auto_check_app_releases: bool,
    pub python_package_downloads: bool,
    /// Scrolling on past the last page, against resistance, adds a page in the notebook paper.
    pub pull_to_add_page: bool,
    /// Whether one finger draws with the active tool. Off keeps touch for navigation only.
    pub draw_with_finger: bool,
    /// Two-finger double tap undoes; three-finger double tap redoes outside the palm window.
    pub touch_history: bool,
    pub lasso_targets: LassoTargets,
    /// What the stylus barrel button does: "eraser", "lasso" or "none". The eraser end of the
    /// pen always erases.
    pub pen_side_button: String,
    /// Background handwriting recognition for search (ADR 0056): "on", "plugged" (only on mains
    /// power) or "off". It always pauses in battery or energy saver.
    pub handwriting_index: String,
    /// After an erase picked from the bar, hand the page back to the tool used before it.
    pub eraser_returns: bool,
    /// What the eraser removes: "everything" or "highlighter" only.
    pub eraser_reach: String,
    /// How the eraser removes it: "stroke" takes whole marks, "precise" only the ink it touches.
    pub eraser_mode: String,
    /// Palette tiles the writer has taken off the bar. Their shortcuts keep working.
    pub hidden_tools: Vec<String>,
    pub addon_stroke_slots: std::collections::BTreeMap<String, AddonStrokeSlot>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PenPreset {
    #[serde(default = "default_taper_length_widths")]
    pub taper_length_widths: f64,
    pub width_pt: f64,
    pub color: String,
    /// Which nib from the pen library this slot is set to.
    #[serde(default = "default_pen_type")]
    pub r#type: String,
    /// Whether stylus force varies this slot's width.
    #[serde(default)]
    pub pressure: bool,
    /// The line pattern this slot lays down. Older settings remain solid.
    #[serde(default = "default_pen_pattern")]
    pub pattern: String,
}

fn default_pen_type() -> String {
    "fountain".into()
}

fn default_taper_length_widths() -> f64 {
    3.0
}

fn default_pen_pattern() -> String {
    "solid".into()
}

const PEN_TYPES: [&str; 5] = ["fountain", "ballpoint", "pencil", "marker", "technical"];
const PEN_PATTERNS: [&str; 3] = ["solid", "dashed", "dotted"];
/// Mirrors `MIN_PATTERN_SPACING` / `MAX_PATTERN_SPACING` in `goodtype_core::pattern`.
const PATTERN_SPACING: (f64, f64) = (
    goodtype_core::pattern::MIN_PATTERN_SPACING,
    goodtype_core::pattern::MAX_PATTERN_SPACING,
);
/// Mirrors `PaletteCommand` in `apps/desktop/src/lib/prototype/palette.ts`.
const PALETTE_TOOLS: [&str; 8] = [
    "pen-1",
    "pen-2",
    "highlighter",
    "eraser",
    "lasso",
    "shape",
    "page-text",
    "typst-block",
];

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddonStrokeSlot {
    pub style: goodtype_core::ShapeStyle,
    pub widths: Vec<f64>,
    pub colors: Vec<String>,
}

fn addon_tool_id(id: &str) -> bool {
    id.strip_prefix("addon:")
        .and_then(|id| id.split_once('/'))
        .is_some_and(|(addon, tool)| {
            crate::addons::valid_addon_identifier(addon)
                && crate::addons::valid_addon_identifier(tool)
        })
}

/// Keeps known tile ids once each, and never lets both pens leave the bar: a palette with no pen
/// on it has nothing left to write with by tap.
fn sanitize_hidden_tools(hidden: Vec<String>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for id in hidden {
        if (PALETTE_TOOLS.contains(&id.as_str()) || addon_tool_id(&id)) && !kept.contains(&id) {
            kept.push(id);
        }
    }
    if kept.iter().any(|id| id == "pen-1") && kept.iter().any(|id| id == "pen-2") {
        kept.retain(|id| id != "pen-1");
    }
    kept
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PressureCalibration {
    pub minimum: f64,
    pub maximum: f64,
    pub curve: f64,
    pub smoothing: f64,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UndoScope {
    Page,
    Notebook,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            ui_language: "en".into(),
            inline_text_font: String::new(),
            pen_presets: vec![
                PenPreset {
                    taper_length_widths: default_taper_length_widths(),
                    width_pt: 1.6,
                    color: "#1e232b".into(),
                    r#type: "fountain".into(),
                    pressure: true,
                    pattern: default_pen_pattern(),
                },
                PenPreset {
                    taper_length_widths: default_taper_length_widths(),
                    width_pt: 2.8,
                    color: "#2f6fdb".into(),
                    r#type: "ballpoint".into(),
                    pressure: false,
                    pattern: default_pen_pattern(),
                },
            ],
            highlighter: PenPreset {
                taper_length_widths: default_taper_length_widths(),
                width_pt: 3.78,
                color: "#e0912b".into(),
                r#type: "marker".into(),
                pressure: false,
                pattern: default_pen_pattern(),
            },
            pen_swatches: ["#1e232b", "#4c8df0", "#e5645e"].map(String::from).to_vec(),
            highlighter_swatches: ["#e0912b", "#e9d636", "#57c08a"].map(String::from).to_vec(),
            // Two apiece, and both of them a width the shipped nibs actually use, so the row
            // opens showing the pen in hand as the selected one. More can be added; starting
            // with a full row invites picking from a ladder instead of setting a width.
            pen_widths: vec![1.6, 2.8],
            pen_width_patterns: Default::default(),
            pen_width_spacings: Default::default(),
            highlighter_widths: vec![3.78, 5.2],
            recent_colors: Vec::new(),
            pressure_enabled: true,
            highlighter_opacity: 0.6,
            highlighter_straighten: false,
            highlighter_behind_ink: true,
            highlighter_taper: false,
            shape_kind: "line".into(),
            shape_fill: false,
            shape_pattern: default_pen_pattern(),
            shape_end_cap: goodtype_core::ShapeCap::None,
            shape_pattern_spacing: 1.0,
            shape_constrain: false,
            shape_end_snap: true,
            snap_to_objects: true,
            draw_and_hold_shapes: true,
            held_line_minimum_pt: 6.0,
            history_corner: "auto".into(),
            eraser_size: "medium".into(),
            calibration: PressureCalibration {
                minimum: 0.0,
                maximum: 1.0,
                curve: 1.0,
                smoothing: 0.2,
            },
            undo_scope: UndoScope::Page,
            palette_dock: "bottom".into(),
            side_editor_dock: "left".into(),
            side_editor_width: 420.0,
            reduced_motion: false,
            touch_glide: 2.0,
            page_text_baseline_grid: true,
            page_text_line_wrap: true,
            ai_helper: Default::default(),
            developer_mode: false,
            developer_mode_forced: false,
            settings_set_aside: false,
            theme_id: String::new(),
            remote_packages: true,
            include_beta_releases: false,
            auto_check_app_releases: false,
            python_package_downloads: true,
            pull_to_add_page: true,
            draw_with_finger: false,
            touch_history: true,
            lasso_targets: LassoTargets::default(),
            pen_side_button: "eraser".into(),
            handwriting_index: "on".into(),
            eraser_returns: true,
            eraser_reach: "everything".into(),
            eraser_mode: "stroke".into(),
            hidden_tools: Vec::new(),
            addon_stroke_slots: Default::default(),
        }
    }
}

fn clamp(value: f64, minimum: f64, maximum: f64, fallback: f64) -> f64 {
    if value.is_finite() {
        value.clamp(minimum, maximum)
    } else {
        fallback
    }
}

/// Colours the bar carries per tool. Six rather than twelve: the row is two dots wide in a
/// vertical bar, and twelve made a block taller than the rest of the palette combined. The panel
/// keeps presets and recents, so a colour off the row is a tap away. Mirrors `MAX_SWATCHES` in
/// `apps/desktop/src/lib/settings.ts`.
const MAX_SWATCHES: usize = 6;
/// Width chips per tool. Far fewer than colours: the tiles are told apart only by the thickness
/// of the line drawn on them, and past four they stop being distinguishable at a glance. Mirrors
/// `MAX_WIDTHS` in `apps/desktop/src/lib/settings.ts`.
const MAX_WIDTHS: usize = 4;
const MAX_RECENT_COLORS: usize = 8;

/// Accepts `#rrggbb`. Eight-digit hex is deliberately rejected here *and* never produced by the
/// UI: highlighter translucency is a separate opacity setting, so alpha never rides along inside
/// a colour string where a stricter reader would silently drop it.
///
/// Narrower than `goodtype_core::valid_hex_color`, which canonical notebook content uses and
/// which does take alpha. The difference is the point: a swatch is a pen setting, not stored ink.
fn valid_color(color: &str) -> bool {
    color.len() == 7
        && color.starts_with('#')
        && color[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn sanitize_swatches(swatches: Vec<String>, fallback: &[String]) -> Vec<String> {
    // `dedup` only collapses neighbours, so a row of red, blue, red kept both reds while reading
    // as though it had not. A swatch row is a set of colours the writer curated; the same colour
    // twice is a wasted slot out of six.
    let mut kept: Vec<String> = Vec::new();
    for color in swatches {
        if valid_color(&color) && !kept.contains(&color) {
            kept.push(color);
        }
    }
    kept.truncate(MAX_SWATCHES);
    if kept.is_empty() {
        fallback.to_vec()
    } else {
        kept
    }
}

fn sanitize_widths(widths: Vec<f64>, fallback: &[f64], minimum: f64, maximum: f64) -> Vec<f64> {
    let kept: Vec<f64> = widths
        .into_iter()
        .filter(|width| width.is_finite() && *width >= minimum && *width <= maximum)
        .take(MAX_WIDTHS)
        .collect();
    if kept.is_empty() {
        fallback.to_vec()
    } else {
        kept
    }
}

/// Settings come from an editable file, so every numeric field is clamped to the documented
/// interaction bounds before it can reach the pen pipeline.
fn sanitize(mut settings: AppSettings) -> AppSettings {
    if settings.theme_id.len() > 97
        || !settings.theme_id.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'-')
        })
    {
        settings.theme_id.clear();
    }
    settings.inline_text_font = settings.inline_text_font.trim().to_owned();
    if settings.inline_text_font.len() > 200
        || settings.inline_text_font.chars().any(char::is_control)
    {
        settings.inline_text_font.clear();
    }
    if settings.ui_language != "de" {
        settings.ui_language = "en".into();
    }
    let defaults = AppSettings::default();
    settings.pen_presets.truncate(4);
    if settings.pen_presets.is_empty() {
        settings.pen_presets = defaults.pen_presets.clone();
    }
    for (index, preset) in settings.pen_presets.iter_mut().enumerate() {
        preset.taper_length_widths = clamp(preset.taper_length_widths, 0.0, 6.0, 3.0);
        preset.width_pt = clamp(preset.width_pt, 0.2, 12.0, 1.6);
        if !PEN_TYPES.contains(&preset.r#type.as_str()) {
            preset.r#type = default_pen_type();
        }
        if !PEN_PATTERNS.contains(&preset.pattern.as_str()) {
            preset.pattern = default_pen_pattern();
        }
        if !valid_color(&preset.color) {
            preset.color = defaults
                .pen_presets
                .get(index)
                .map(|fallback| fallback.color.clone())
                .unwrap_or_else(|| "#1e232b".into());
        }
    }
    settings.highlighter.width_pt = clamp(settings.highlighter.width_pt, 1.0, 20.0, 3.78);
    settings.highlighter.taper_length_widths =
        clamp(settings.highlighter.taper_length_widths, 0.0, 6.0, 3.0);
    settings.held_line_minimum_pt = clamp(settings.held_line_minimum_pt, 4.0, 96.0, 6.0);
    if !PEN_TYPES.contains(&settings.highlighter.r#type.as_str()) {
        settings.highlighter.r#type = "marker".into();
    }
    settings.highlighter.pattern = default_pen_pattern();
    if !valid_color(&settings.highlighter.color) {
        settings.highlighter.color = defaults.highlighter.color;
    }
    if !matches!(settings.eraser_size.as_str(), "small" | "medium" | "large") {
        settings.eraser_size = defaults.eraser_size;
    }
    if !matches!(
        settings.history_corner.as_str(),
        "auto" | "top-left" | "top-right" | "bottom-left" | "bottom-right"
    ) {
        settings.history_corner = defaults.history_corner;
    }
    if !matches!(
        settings.shape_kind.as_str(),
        "line" | "rectangle" | "ellipse" | "spline"
    ) {
        settings.shape_kind = defaults.shape_kind;
    }
    if !PEN_PATTERNS.contains(&settings.shape_pattern.as_str()) {
        settings.shape_pattern = default_pen_pattern();
    }
    settings.calibration.minimum = clamp(settings.calibration.minimum, 0.0, 0.99, 0.0);
    settings.calibration.maximum = clamp(
        settings.calibration.maximum,
        settings.calibration.minimum + 0.01,
        1.0,
        1.0,
    );
    settings.calibration.curve = clamp(settings.calibration.curve, 0.1, 4.0, 1.0);
    settings.calibration.smoothing = clamp(settings.calibration.smoothing, 0.0, 1.0, 0.2);
    if !matches!(
        settings.palette_dock.as_str(),
        "left" | "right" | "top" | "bottom"
    ) {
        settings.palette_dock = defaults.palette_dock;
    }
    if !matches!(settings.side_editor_dock.as_str(), "left" | "right") {
        settings.side_editor_dock = defaults.side_editor_dock;
    }

    // Swatch rows are writer-curated, so they are filtered rather than replaced: one bad entry
    // must not discard the whole palette. An empty result falls back to the defaults so the row
    // is never unusable.
    settings.pen_swatches = sanitize_swatches(settings.pen_swatches, &defaults.pen_swatches);
    settings.highlighter_swatches = sanitize_swatches(
        settings.highlighter_swatches,
        &defaults.highlighter_swatches,
    );
    settings.recent_colors.retain(|color| valid_color(color));
    settings.recent_colors.truncate(MAX_RECENT_COLORS);
    settings.pen_widths = sanitize_widths(settings.pen_widths, &defaults.pen_widths, 0.2, 12.0);
    let widths = settings.pen_widths.clone();
    settings.pen_width_patterns.retain(|key, pattern| {
        pattern != "solid"
            && PEN_PATTERNS.contains(&pattern.as_str())
            && key.parse::<f64>().is_ok_and(|width| {
                widths
                    .iter()
                    .any(|existing| (existing - width).abs() < 0.001)
            })
    });
    settings.pen_width_spacings.retain(|key, spacing| {
        spacing.is_finite()
            && *spacing != 1.0
            && key.parse::<f64>().is_ok_and(|width| {
                widths
                    .iter()
                    .any(|existing| (existing - width).abs() < 0.001)
            })
    });
    for spacing in settings.pen_width_spacings.values_mut() {
        *spacing = spacing.clamp(PATTERN_SPACING.0, PATTERN_SPACING.1);
    }
    settings.shape_pattern_spacing = clamp(
        settings.shape_pattern_spacing,
        PATTERN_SPACING.0,
        PATTERN_SPACING.1,
        1.0,
    );
    settings.highlighter_widths = sanitize_widths(
        settings.highlighter_widths,
        &defaults.highlighter_widths,
        1.0,
        20.0,
    );
    settings.highlighter_opacity = clamp(settings.highlighter_opacity, 0.05, 1.0, 0.6);
    // A generous sanity bound only: the real ceiling is half the window, enforced in the UI,
    // which on a wide display is far more than any fixed pixel cap would allow.
    settings.side_editor_width = clamp(settings.side_editor_width, 280.0, 2400.0, 420.0);
    settings.touch_glide = clamp(settings.touch_glide, 0.0, 4.0, 2.0);
    if !matches!(
        settings.pen_side_button.as_str(),
        "eraser" | "lasso" | "none"
    ) {
        settings.pen_side_button = defaults.pen_side_button;
    }
    if !matches!(
        settings.handwriting_index.as_str(),
        "on" | "plugged" | "off"
    ) {
        settings.handwriting_index = defaults.handwriting_index;
    }
    if !matches!(settings.eraser_reach.as_str(), "everything" | "highlighter") {
        settings.eraser_reach = defaults.eraser_reach;
    }
    if !matches!(settings.eraser_mode.as_str(), "stroke" | "precise") {
        settings.eraser_mode = defaults.eraser_mode;
    }
    settings.hidden_tools = sanitize_hidden_tools(settings.hidden_tools);
    settings.addon_stroke_slots.retain(|id, slot| {
        slot.widths = sanitize_widths(
            std::mem::take(&mut slot.widths),
            &defaults.pen_widths,
            0.2,
            12.0,
        );
        slot.colors = sanitize_swatches(std::mem::take(&mut slot.colors), &defaults.pen_swatches);
        addon_tool_id(id)
            && valid_color(&slot.style.stroke_color)
            && slot.style.validate().is_ok()
            && slot.style.fill_color.is_none()
    });
    settings
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RecentNotebooks {
    pub entries: Vec<RecentNotebook>,
    /// Ordered notebook tabs. App-local view state; roots are revalidated before restoration.
    pub open_roots: Vec<String>,
    /// The notebook that was still open when the webview or application last stopped.
    /// App-local view state only; an explicit Close notebook clears it.
    pub active_root: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentNotebook {
    pub root: String,
    pub title: String,
    pub pinned: bool,
    pub last_opened: String,
    #[serde(default)]
    pub last_page_id: Option<String>,
}

pub(crate) fn config_file(app: &tauri::AppHandle, name: &str) -> Result<PathBuf, String> {
    let directory = app
        .path()
        .app_config_dir()
        .map_err(|error| error.to_string())?;
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    Ok(directory.join(name))
}

fn read_config<T: Default + serde::de::DeserializeOwned>(
    app: &tauri::AppHandle,
    name: &str,
) -> Result<T, String> {
    read_config_at(&config_file(app, name)?)
}

fn read_config_at<T: Default + serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if !path.is_file() {
        return Ok(T::default());
    }
    let bytes = crate::store::read_bounded(path, MAX_SETTINGS_BYTES)
        .map_err(|error| format!("{name}: {error}"))?;
    match serde_json::from_slice(&bytes) {
        Ok(value) => Ok(value),
        Err(error) => {
            // A corrupt preferences file must not block the application, and the next write must
            // not replace it: keep it beside the original and fall back to defaults.
            let kept = crate::store::set_aside(path).map_err(|aside| {
                format!("{name} is damaged ({error}) and could not be kept: {aside}")
            })?;
            eprintln!("{name} is damaged ({error}); kept as {}", kept.display());
            Ok(T::default())
        }
    }
}

/// Settings as stored, or defaults with every network preference off while a damaged settings
/// file has been set aside and the user has not saved settings since. Defaults would otherwise
/// quietly turn package downloads back on (Pillar 8: the network stays optional).
fn load_settings_at(path: &Path) -> Result<AppSettings, String> {
    let mut settings = read_config_at::<AppSettings>(path)?;
    if !path.is_file() && has_set_aside_copy(path) {
        settings.remote_packages = false;
        settings.python_package_downloads = false;
        settings.auto_check_app_releases = false;
        settings.settings_set_aside = true;
    }
    Ok(settings)
}

fn has_set_aside_copy(path: &Path) -> bool {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return false;
    };
    let prefix = format!("{}.corrupt-", name.to_string_lossy());
    fs::read_dir(folder).is_ok_and(|entries| {
        entries
            .flatten()
            .any(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
    })
}

fn write_config<T: Serialize>(app: &tauri::AppHandle, name: &str, value: &T) -> Result<(), String> {
    let path = config_file(app, name)?;
    crate::store::write_json(&path, value, MAX_SETTINGS_BYTES)
        .map_err(|error| format!("{name}: {error}"))
}

#[tauri::command]
pub fn load_app_settings(app: tauri::AppHandle) -> Result<AppSettings, String> {
    Ok(settings_response(sanitize(load_settings_at(
        &config_file(&app, "settings.json")?,
    )?)))
}

#[tauri::command]
pub async fn save_app_settings(
    app: tauri::AppHandle,
    packages: tauri::State<'_, RemotePackages>,
    python: tauri::State<'_, crate::computation::RuntimeState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    let _ = (packages, python);
    let permit = SETTINGS_WRITES.lock().await;
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let packages = app.state::<RemotePackages>();
        let python = app.state::<crate::computation::RuntimeState>();
        let settings = persist_settings(
            &config_file(&app, "settings.json")?,
            &packages,
            &python.downloads,
            settings,
        )?;
        let previous =
            DEVELOPER_MODE.swap(settings.developer_mode, std::sync::atomic::Ordering::SeqCst);
        if previous != settings.developer_mode {
            crate::addons::manager::developer_mode_changed(&app);
        }
        app.state::<crate::helper::Helper>()
            .apply(&app, settings.ai_helper.clone())?;
        Ok(settings_response(settings))
    })
    .await
    .map_err(|error| error.to_string())?
}

// Persistence and policy publication form one serialized operation. A failed write
// must leave both in-memory download policies at their last confirmed values.
fn persist_settings(
    path: &Path,
    packages: &RemotePackages,
    downloads: &std::sync::atomic::AtomicBool,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    let mut settings = sanitize(settings);
    settings.developer_mode_forced = false;
    settings.settings_set_aside = false;
    crate::store::write_json(path, &settings, MAX_SETTINGS_BYTES)
        .map_err(|error| format!("settings.json: {error}"))?;
    packages.set(settings.remote_packages);
    downloads.store(
        settings.python_package_downloads,
        std::sync::atomic::Ordering::SeqCst,
    );
    Ok(settings)
}

/// Which directory the writer chose as their library.
///
/// Its own file rather than a field on [`AppSettings`]: that struct is the drafting instrument —
/// nibs, pressure, palette — and is rewritten whenever a swatch changes. Where the work lives is
/// a different kind of fact with a different lifetime, and it should not ride along with a
/// setting the writer changes forty times an hour.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StoredLibrary {
    pub root: Option<String>,
}

pub fn read_library(app: &tauri::AppHandle) -> Result<StoredLibrary, String> {
    read_config::<StoredLibrary>(app, "library.json")
}

pub fn write_library(app: &tauri::AppHandle, library: &StoredLibrary) -> Result<(), String> {
    write_config(app, "library.json", library)
}

#[tauri::command]
pub fn list_recent_notebooks(app: tauri::AppHandle) -> Result<Vec<RecentNotebook>, String> {
    let mut recents = read_config::<RecentNotebooks>(&app, "recents.json")?;
    // Pinned first, then most recently opened.
    recents.entries.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then(b.last_opened.cmp(&a.last_opened))
    });
    Ok(recents.entries)
}

pub fn is_recent_notebook(app: &tauri::AppHandle, root: &str) -> Result<bool, String> {
    Ok(read_config::<RecentNotebooks>(app, "recents.json")?
        .entries
        .iter()
        .any(|entry| entry.root == root))
}

pub fn active_recent_root(app: &tauri::AppHandle) -> Result<Option<String>, String> {
    Ok(read_config::<RecentNotebooks>(app, "recents.json")?.active_root)
}

fn session_roots(recents: &RecentNotebooks) -> Vec<String> {
    if recents.open_roots.is_empty() {
        recents.active_root.clone().into_iter().collect()
    } else {
        recents.open_roots.clone()
    }
}

pub fn recent_session(app: &tauri::AppHandle) -> Result<(Vec<String>, Option<String>), String> {
    let recents = read_config::<RecentNotebooks>(app, "recents.json")?;
    let roots = session_roots(&recents);
    Ok((roots, recents.active_root))
}

fn relocated_root(root: &str, moves: &[(PathBuf, PathBuf)]) -> Option<String> {
    let root = Path::new(root);
    moves.iter().find_map(|(source, target)| {
        let suffix = root.strip_prefix(source).ok()?;
        target.join(suffix).into_os_string().into_string().ok()
    })
}

/// Keep app-local recents and restored tabs pointed at notebooks moved by the library.
///
/// `moves` are already validated, canonical directory renames owned by the library command. This
/// function does not authorize a path or touch notebook content; it only rewrites navigation
/// metadata that would otherwise become stale after a successful move of a notebook or ancestor.
pub fn relocate_recent_roots(
    app: &tauri::AppHandle,
    moves: &[(PathBuf, PathBuf)],
) -> Result<(), String> {
    let _recents_io = RECENTS_IO.lock().map_err(|error| error.to_string())?;
    let mut recents = read_config::<RecentNotebooks>(app, "recents.json")?;
    let mut changed = false;
    for entry in &mut recents.entries {
        if let Some(relocated) = relocated_root(&entry.root, moves) {
            entry.root = relocated;
            changed = true;
        }
    }
    for root in &mut recents.open_roots {
        if let Some(relocated) = relocated_root(root, moves) {
            *root = relocated;
            changed = true;
        }
    }
    if let Some(active) = recents.active_root.as_mut()
        && let Some(relocated) = relocated_root(active, moves)
    {
        *active = relocated;
        changed = true;
    }
    if changed {
        write_config(app, "recents.json", &recents)?;
    }
    Ok(())
}

pub fn record_recent_session(
    app: &tauri::AppHandle,
    roots: Vec<String>,
    active_root: Option<String>,
) -> Result<(), String> {
    let _recents_io = RECENTS_IO.lock().map_err(|error| error.to_string())?;
    let mut recents = read_config::<RecentNotebooks>(app, "recents.json")?;
    let mut open_roots = Vec::new();
    for root in roots {
        if recents.entries.iter().any(|entry| entry.root == root) && !open_roots.contains(&root) {
            open_roots.push(root);
        }
    }
    open_roots.truncate(MAX_RECENTS);
    recents.active_root = active_root.filter(|root| open_roots.contains(root));
    recents.open_roots = open_roots;
    write_config(app, "recents.json", &recents)
}

pub fn clear_active_recent(app: &tauri::AppHandle, root: &str) -> Result<(), String> {
    let _recents_io = RECENTS_IO.lock().map_err(|error| error.to_string())?;
    let mut recents = read_config::<RecentNotebooks>(app, "recents.json")?;
    let before = recents.open_roots.len();
    recents.open_roots.retain(|known| known != root);
    let was_active = recents.active_root.as_deref() == Some(root);
    if was_active {
        recents.active_root = None;
    }
    if before == recents.open_roots.len() && !was_active {
        return Ok(());
    }
    write_config(app, "recents.json", &recents)
}

pub fn record_recent(
    app: &tauri::AppHandle,
    root: &str,
    title: &str,
    opened_at: &str,
) -> Result<(), String> {
    let _recents_io = RECENTS_IO.lock().map_err(|error| error.to_string())?;
    let mut recents = read_config::<RecentNotebooks>(app, "recents.json")?;
    let pinned = recents
        .entries
        .iter()
        .find(|entry| entry.root == root)
        .is_some_and(|entry| entry.pinned);
    let last_page_id = recents
        .entries
        .iter()
        .find(|entry| entry.root == root)
        .and_then(|entry| entry.last_page_id.clone());
    recents.entries.retain(|entry| entry.root != root);
    recents.entries.insert(
        0,
        RecentNotebook {
            root: root.to_owned(),
            title: title.to_owned(),
            pinned,
            last_opened: opened_at.to_owned(),
            last_page_id,
        },
    );
    recents.active_root = Some(root.to_owned());
    if !recents.open_roots.iter().any(|known| known == root) {
        recents.open_roots.push(root.to_owned());
    }
    while recents.entries.len() > MAX_RECENTS {
        // Drop the oldest unpinned entry; pinned entries survive the cap.
        let Some(index) = recents.entries.iter().rposition(|entry| !entry.pinned) else {
            break;
        };
        recents.entries.remove(index);
    }
    write_config(app, "recents.json", &recents)
}

pub fn record_recent_page(app: &tauri::AppHandle, root: &str, page_id: &str) -> Result<(), String> {
    let _recents_io = RECENTS_IO.lock().map_err(|error| error.to_string())?;
    if page_id.is_empty() || page_id.len() > 128 {
        return Err("page id must be present and bounded".to_owned());
    }
    let mut recents = read_config::<RecentNotebooks>(app, "recents.json")?;
    let entry = recents
        .entries
        .iter_mut()
        .find(|entry| entry.root == root)
        .ok_or_else(|| "notebook is not in recents".to_owned())?;
    entry.last_page_id = Some(page_id.to_owned());
    write_config(app, "recents.json", &recents)
}

/// Whether an uncached Typst package may be downloaded, held in memory so the
/// compile path never reads the settings file. Seeded at startup and updated whenever settings
/// are saved.
#[derive(Debug)]
pub struct RemotePackages(std::sync::atomic::AtomicBool);

impl Default for RemotePackages {
    fn default() -> Self {
        Self(std::sync::atomic::AtomicBool::new(
            AppSettings::default().remote_packages,
        ))
    }
}

impl RemotePackages {
    pub fn allowed(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn set(&self, allowed: bool) {
        self.0.store(allowed, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_damaged_settings_file_is_kept_and_downloads_stay_off_until_saved() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("settings.json");
        std::fs::write(&path, br#"{"remotePackages": false, "#).unwrap();

        let loaded = super::load_settings_at(&path).unwrap();
        assert!(!loaded.remote_packages);
        assert!(!loaded.python_package_downloads);
        assert!(loaded.settings_set_aside);
        assert!(
            !path.exists(),
            "the next save must not overwrite the damaged file"
        );
        let kept: Vec<_> = std::fs::read_dir(folder.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(kept.len(), 1);
        assert!(kept[0].starts_with("settings.json.corrupt-"));
        assert_eq!(
            std::fs::read(folder.path().join(&kept[0])).unwrap(),
            br#"{"remotePackages": false, "#
        );

        // A restart before the user saves keeps the network preferences off.
        let again = super::load_settings_at(&path).unwrap();
        assert!(!again.remote_packages && again.settings_set_aside);

        // A save is the user's confirmation; it never writes the notice flag itself.
        let saved = super::persist_settings(
            &path,
            &super::RemotePackages::default(),
            &std::sync::atomic::AtomicBool::new(false),
            again,
        )
        .unwrap();
        assert!(!saved.settings_set_aside);
        let after = super::load_settings_at(&path).unwrap();
        assert!(!after.settings_set_aside && !after.remote_packages);
        let disk: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(disk.get("settingsSetAside").is_none());
    }

    #[test]
    fn debug_forced_response_never_persists_the_developer_opt_in() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("settings.json");
        let response = super::settings_response(super::AppSettings::default());
        assert_eq!(response.developer_mode_forced, cfg!(debug_assertions));
        assert!(!response.developer_mode);
        let mut wire = serde_json::to_value(response).unwrap();
        wire["developerModeForced"] = serde_json::json!(true);
        let incoming: super::AppSettings = serde_json::from_value(wire).unwrap();
        assert!(!incoming.developer_mode_forced);
        let saved = super::persist_settings(
            &path,
            &super::RemotePackages::default(),
            &std::sync::atomic::AtomicBool::new(false),
            incoming,
        )
        .unwrap();
        assert!(!super::settings_response(saved).developer_mode);
        let disk: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(disk["developerMode"], false);
        assert!(disk.get("developerModeForced").is_none());
    }

    #[test]
    fn failed_settings_write_keeps_both_policies() {
        let temporary = tempfile::tempdir().unwrap();
        let policy = super::RemotePackages::default();
        policy.set(false);
        let downloads = std::sync::atomic::AtomicBool::new(false);
        let settings = super::AppSettings {
            remote_packages: true,
            python_package_downloads: true,
            ..Default::default()
        };
        // A directory cannot be replaced by the atomic file writer.
        assert!(super::persist_settings(temporary.path(), &policy, &downloads, settings).is_err());
        assert!(!policy.allowed());
        assert!(!downloads.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[tokio::test]
    async fn settings_workers_commit_in_admission_order() {
        let temporary = tempfile::tempdir().unwrap();
        let path = temporary.path().join("settings.json");
        let first = super::SETTINGS_WRITES.lock().await;
        let next_path = path.clone();
        let next = tokio::spawn(async move {
            let permit = super::SETTINGS_WRITES.lock().await;
            tokio::task::spawn_blocking(move || {
                let _permit = permit;
                super::persist_settings(
                    &next_path,
                    &super::RemotePackages::default(),
                    &std::sync::atomic::AtomicBool::new(false),
                    super::AppSettings {
                        ui_language: "de".into(),
                        ..Default::default()
                    },
                )
                .unwrap();
            })
            .await
            .unwrap();
        });
        let first_path = path.clone();
        tokio::task::spawn_blocking(move || {
            let _permit = first;
            super::persist_settings(
                &first_path,
                &super::RemotePackages::default(),
                &std::sync::atomic::AtomicBool::new(false),
                super::AppSettings::default(),
            )
            .unwrap();
        })
        .await
        .unwrap();
        next.await.unwrap();
        let saved: super::AppSettings =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(saved.ui_language, "de");
    }

    #[test]
    fn ui_language_defaults_normalizes_and_round_trips_without_resetting_other_preferences() {
        let legacy: super::AppSettings = serde_json::from_str(r#"{"touchGlide":1.5}"#).unwrap();
        assert_eq!(super::sanitize(legacy).ui_language, "en");
        for language in ["de", "en", "fr", "de-DE", "../../de"] {
            let raw = format!(r#"{{"uiLanguage":"{language}","touchGlide":1.5}}"#);
            let settings = super::sanitize(serde_json::from_str(&raw).unwrap());
            assert_eq!(
                settings.ui_language,
                if language == "de" { "de" } else { "en" }
            );
            assert_eq!(settings.touch_glide, 1.5);
            let stored = serde_json::to_string(&settings).unwrap();
            let reloaded: super::AppSettings = serde_json::from_str(&stored).unwrap();
            assert_eq!(reloaded.ui_language, settings.ui_language);
        }
    }

    #[test]
    fn legacy_settings_default_helper_off_and_round_trip() {
        let legacy: super::AppSettings = serde_json::from_str(r#"{"touchGlide":1.5}"#).unwrap();
        assert!(!legacy.ai_helper.enabled);
        assert!(legacy.ai_helper.web_search);
        assert_eq!(legacy.ai_helper.usage, crate::helper::Usage::Balanced);
        let loaded: super::AppSettings =
            serde_json::from_str(&serde_json::to_string(&legacy).unwrap()).unwrap();
        assert!(!loaded.ai_helper.enabled);
        assert_eq!(loaded.touch_glide, 1.5);
    }

    #[test]
    fn legacy_settings_turn_shape_end_snapping_on() {
        let legacy: super::AppSettings =
            serde_json::from_str(r#"{"shapeConstrain":true}"#).unwrap();
        assert!(legacy.shape_end_snap);
        let off: super::AppSettings = serde_json::from_str(r#"{"shapeEndSnap":false}"#).unwrap();
        assert!(!super::sanitize(off).shape_end_snap);
    }

    #[test]
    fn legacy_settings_turn_object_snapping_on() {
        let legacy: super::AppSettings =
            serde_json::from_str(r#"{"shapeConstrain":true}"#).unwrap();
        assert!(legacy.snap_to_objects);
        let off: super::AppSettings = serde_json::from_str(r#"{"snapToObjects":false}"#).unwrap();
        assert!(!super::sanitize(off).snap_to_objects);
    }
    #[test]
    fn native_labels_accept_only_supported_language_ids() {
        assert_eq!(super::dialog_label(Some("de"), "Open", "Öffnen"), "Öffnen");
        for language in [
            None,
            Some("en"),
            Some("de-DE"),
            Some("ar"),
            Some("<script>"),
        ] {
            assert_eq!(super::dialog_label(language, "Open", "Öffnen"), "Open");
        }
    }

    #[test]
    fn inline_font_defaults_validates_and_round_trips() {
        let legacy: super::AppSettings = serde_json::from_str("{}").unwrap();
        assert!(legacy.inline_text_font.is_empty());
        let settings = super::AppSettings {
            inline_text_font: " Segoe Print ".into(),
            ..Default::default()
        };
        let stored = serde_json::to_string(&super::sanitize(settings)).unwrap();
        let loaded: super::AppSettings = serde_json::from_str(&stored).unwrap();
        assert_eq!(loaded.inline_text_font, "Segoe Print");
        for invalid in ["x".repeat(201), "Arial\n#set text(size: 99pt)".into()] {
            let settings = super::AppSettings {
                inline_text_font: invalid,
                ..Default::default()
            };
            assert!(super::sanitize(settings).inline_text_font.is_empty());
        }
    }

    use std::path::PathBuf;

    use super::{AppSettings, RecentNotebooks, relocated_root, sanitize, session_roots};

    #[test]
    fn touch_glide_has_a_bounded_hardware_tuning_range() {
        let mut settings = AppSettings::default();
        assert_eq!(settings.touch_glide, 2.0);
        settings.touch_glide = 5.0;
        assert_eq!(sanitize(settings).touch_glide, 4.0);
    }

    #[test]
    fn old_settings_keep_touch_navigation_and_a_full_bar() {
        let settings: AppSettings =
            serde_json::from_str("{}").expect("legacy settings should load");
        assert!(!settings.draw_with_finger);
        assert_eq!(settings.pen_side_button, "eraser");
        assert_eq!(settings.eraser_reach, "everything");
        assert_eq!(settings.eraser_mode, "stroke");
        assert!(settings.hidden_tools.is_empty());
        assert!(!settings.highlighter_taper);
    }

    #[test]
    fn addon_stroke_slot_and_visibility_survive_device_settings_round_trip() {
        let settings: AppSettings = serde_json::from_value(serde_json::json!({
            "hiddenTools": ["addon:connectors/connect", "addon:../connect"],
            "addonStrokeSlots": {
                "addon:connectors/connect": {
                    "style": {"strokeColor": "#123abc", "strokeWidthPt": 2.0,
                        "opacity": 0.7, "pattern": "dashed", "patternSpacing": 1.5},
                    "widths": [1.0, 2.0], "colors": ["#123abc"]
                }
            }
        }))
        .unwrap();
        let serialized = serde_json::to_value(sanitize(settings)).unwrap();
        assert_eq!(
            serialized["hiddenTools"],
            serde_json::json!(["addon:connectors/connect"])
        );
        let style = &serialized["addonStrokeSlots"]["addon:connectors/connect"]["style"];
        assert_eq!(style["strokeColor"], "#123abc");
        assert_eq!(style["patternSpacing"], 1.5);
        assert_eq!(style["opacity"], 0.7);
        assert!(AppSettings::default().addon_stroke_slots.is_empty());
    }

    #[test]
    fn hidden_tools_keep_a_pen_and_drop_unknown_ids() {
        let settings = AppSettings {
            hidden_tools: ["pen-1", "pen-2", "lasso", "lasso", "ruler"]
                .map(String::from)
                .to_vec(),
            pen_side_button: "grab".into(),
            eraser_reach: "ink".into(),
            eraser_mode: "pixel".into(),
            ..AppSettings::default()
        };
        let sanitized = sanitize(settings);
        assert_eq!(sanitized.hidden_tools, ["pen-2", "lasso"]);
        assert_eq!(sanitized.pen_side_button, "eraser");
        assert_eq!(sanitized.eraser_reach, "everything");
        assert_eq!(sanitized.eraser_mode, "stroke");
    }

    #[test]
    fn width_patterns_keep_only_real_chips_and_patterns() {
        let mut settings = AppSettings::default();
        for (key, pattern) in [
            ("1.6", "dotted"),
            ("2.8", "solid"),
            ("9", "dashed"),
            ("wide", "dashed"),
            ("1.6000001", "striped"),
        ] {
            settings
                .pen_width_patterns
                .insert(key.into(), pattern.into());
        }
        let sanitized = sanitize(settings);
        assert_eq!(sanitized.pen_width_patterns.len(), 1);
        assert_eq!(sanitized.pen_width_patterns["1.6"], "dotted");
    }

    #[test]
    fn old_settings_enable_the_page_text_defaults() {
        let settings: AppSettings =
            serde_json::from_str("{}").expect("legacy settings should load");
        assert!(settings.page_text_baseline_grid);
        assert!(settings.page_text_line_wrap);
        assert!(settings.touch_history);
        let disabled: AppSettings = serde_json::from_str(r#"{"touchHistory":false}"#).unwrap();
        assert!(!disabled.touch_history);
        let saved = serde_json::to_string(&disabled).unwrap();
        assert!(
            !serde_json::from_str::<AppSettings>(&saved)
                .unwrap()
                .touch_history
        );
    }

    #[test]
    fn lasso_targets_default_on_and_preserve_disabled_categories() {
        let old: AppSettings = serde_json::from_str("{}").unwrap();
        assert!(
            old.lasso_targets.handwriting
                && old.lasso_targets.highlighter
                && old.lasso_targets.shapes
                && old.lasso_targets.images
                && old.lasso_targets.text
        );
        let settings: AppSettings =
            serde_json::from_str(r#"{"lassoTargets":{"images":false,"highlighter":false}}"#)
                .unwrap();
        let saved = serde_json::to_string(&sanitize(settings)).unwrap();
        let loaded: AppSettings = serde_json::from_str(&saved).unwrap();
        assert!(!loaded.lasso_targets.images && !loaded.lasso_targets.highlighter);
        assert!(
            loaded.lasso_targets.handwriting
                && loaded.lasso_targets.shapes
                && loaded.lasso_targets.text
        );
    }

    #[test]
    fn drawing_length_settings_default_clamp_and_round_trip() {
        let old: AppSettings =
            serde_json::from_str(r##"{"penPresets":[{"widthPt":1.6,"color":"#1e232b"}]}"##)
                .unwrap();
        assert_eq!(old.pen_presets[0].taper_length_widths, 3.0);
        assert_eq!(old.held_line_minimum_pt, 6.0);
        let mut custom = old;
        custom.pen_presets[0].taper_length_widths = 1.75;
        custom.held_line_minimum_pt = 12.0;
        let reloaded: AppSettings =
            serde_json::from_str(&serde_json::to_string(&custom).unwrap()).unwrap();
        assert_eq!(reloaded.pen_presets[0].taper_length_widths, 1.75);
        assert_eq!(reloaded.held_line_minimum_pt, 12.0);
        custom.pen_presets[0].taper_length_widths = 99.0;
        custom.held_line_minimum_pt = -1.0;
        let bounded = sanitize(custom);
        assert_eq!(bounded.pen_presets[0].taper_length_widths, 6.0);
        assert_eq!(bounded.held_line_minimum_pt, 4.0);
    }

    #[test]
    fn old_and_invalid_pen_patterns_become_solid() {
        let old: AppSettings = serde_json::from_str(
            r##"{"penPresets":[{"widthPt":1.6,"color":"#1e232b","type":"fountain","pressure":true}]}"##,
        )
        .expect("legacy pen preset should load");
        assert_eq!(sanitize(old).pen_presets[0].pattern, "solid");

        let mut invalid = AppSettings::default();
        invalid.pen_presets[0].pattern = "striped".into();
        assert_eq!(sanitize(invalid).pen_presets[0].pattern, "solid");
    }

    #[test]
    fn old_recents_files_default_to_no_active_notebook() {
        let recents: RecentNotebooks =
            serde_json::from_str(r#"{"entries":[]}"#).expect("legacy recents should still load");
        assert!(recents.active_root.is_none());
        assert!(recents.open_roots.is_empty());
    }

    #[test]
    fn old_active_notebook_becomes_the_only_restored_tab() {
        let recents: RecentNotebooks =
            serde_json::from_str(r#"{"entries":[],"activeRoot":"C:\\notes\\physics"}"#)
                .expect("single-root session should still load");
        assert_eq!(session_roots(&recents), [r"C:\notes\physics"]);
    }

    #[test]
    fn moving_an_ancestor_relocates_the_notebook_root_below_it() {
        let source = PathBuf::from("notes").join("semester-3");
        let target = PathBuf::from("notes").join("archive").join("semester-3");
        let notebook = source.join("thermodynamics");
        assert_eq!(
            relocated_root(&notebook.to_string_lossy(), &[(source, target.clone())]),
            Some(
                target
                    .join("thermodynamics")
                    .into_os_string()
                    .into_string()
                    .unwrap()
            )
        );
    }
}
