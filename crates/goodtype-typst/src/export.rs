use std::path::{Path, PathBuf};

use goodtype_core::{
    PageBackground, PageGeometry, ShapeCap, ShapeGeometry, ShapePoint, ShapeStyle, StrokePattern,
    StrokeTool, StrokeTrim,
    outline::{OutlineOptions, OutlinePoint, OutlineTrim},
    pattern::patterned_outline_points,
    template::{Area, Edge, TemplateElement, TemplateShape, resolve},
};

/// The crate's one Typst source ceiling. This module had its own copy of the same number, which
/// shadowed the public one at every call site below and agreed with it only by coincidence.
use crate::MAX_SOURCE_BYTES;

pub(crate) type ExportSource = (String, Vec<(String, Vec<u8>)>);

/// The whole export's work: every page, page item and stroke sample counts one unit. Storage
/// bounds a page per ink layer and per file, not as a whole, so the export does not cap a page on
/// its own terms; it caps the total. The combined compile holds everything at once and peaks
/// near 0.33 KiB per ink sample, so 8 M units is about 2.6 GiB and 36 s at worst. That fits a
/// storage-maximal page (770 k units) ten times, 1,000 handwritten pages of 7,500 samples each,
/// and a 1,000-page imported PDF (a few thousand units).
pub const EXPORT_WORK_BUDGET: usize = 8_000_000;
const _: () = assert!(
    EXPORT_WORK_BUDGET
        >= 10
            * (goodtype_core::storage::MAX_INK_STROKES_PER_LAYER
                + goodtype_core::storage::MAX_INK_POINTS_PER_LAYER)
);
/// Ink sorts after every object of equal z-index; object order is an index, far below this.
const INK_ORDER_OFFSET: usize = usize::MAX / 2;
const MAX_DIMENSION_PT: f64 = 100_000.0;
/// On the canvas every block and the Page text is its own document, so its numbering starts at
/// one. The export includes them all into one document; resetting the standard counters before
/// each include keeps the printed numbers equal to the canvas.
const COUNTER_RESETS: &str = "#counter(heading).update(0)#counter(math.equation).update(0)\
#counter(footnote).update(0)#counter(figure.where(kind: image)).update(0)\
#counter(figure.where(kind: table)).update(0)#counter(figure.where(kind: raw)).update(0)";

#[derive(Debug, Clone, PartialEq)]
pub struct ExportPage {
    pub calculation: Option<crate::calculation::ExportCalculation>,
    pub width_pt: f64,
    pub height_pt: f64,
    pub shared_style: Option<String>,
    /// The paper. Carried through rather than assumed white, so a page written on ruled paper
    /// exports as ruled paper — the template is part of the page, not a screen decoration.
    pub background: PageBackground,
    /// App preference used for this export; Page text remains canonical ordinary Typst source.
    pub page_text_baseline_grid: bool,
    pub page_typst: Option<String>,
    pub blocks: Vec<ExportTypstBlock>,
    pub strokes: Vec<ExportStroke>,
    pub shapes: Vec<ExportShape>,
    pub images: Vec<ExportImage>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExportTypstBlock {
    pub x: f64,
    pub y: f64,
    pub layout_width_pt: f64,
    pub scale: f64,
    pub rotation_degrees: f64,
    pub z_index: i32,
    pub order: usize,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExportStroke {
    pub tool: StrokeTool,
    pub z_index: i32,
    pub color: String,
    pub width_pt: f64,
    pub pattern: StrokePattern,
    pub pattern_spacing: f64,
    /// Whether the nib varied its width with pressure.
    pub pressure: bool,
    /// Fraction of the stroke's length over which each end tapers to a point; 0 disables it.
    pub taper: f64,
    /// Ink opacity, 0–1. A highlighter sweep is translucent; leaving it out is what made a
    /// highlighter come out solid in the PDF while it was see-through on screen.
    pub opacity: f64,
    /// Lineage of a fragment left by the precise eraser, so the PDF keeps its original taper and
    /// pattern phase exactly as the screen does (ADR 0037).
    pub trim: Option<StrokeTrim>,
    pub points: Vec<ExportPoint>,
    pub transform: ExportTransform,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExportPoint {
    pub x: f64,
    pub y: f64,
    /// Normalised stylus force at this sample. Carried through so the exported PDF shows the
    /// same variable-width ink as the screen.
    pub pressure: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExportTransform {
    pub translate_x: f64,
    pub translate_y: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    pub rotation_degrees: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExportImage {
    pub relative_path: String,
    pub x: f64,
    pub y: f64,
    pub width_pt: f64,
    pub height_pt: f64,
    pub scale: f64,
    pub rotation_degrees: f64,
    pub z_index: i32,
    pub order: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExportShape {
    pub x: f64,
    pub y: f64,
    pub rotation_degrees: f64,
    pub scale: f64,
    pub z_index: i32,
    pub order: usize,
    pub geometry: ShapeGeometry,
    pub style: ShapeStyle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportResult {
    pub output_path: PathBuf,
}

#[derive(Debug)]
pub enum ExportError {
    InvalidRoot(PathBuf),
    InvalidOutputName(String),
    InvalidPage(String),
    InvalidImagePath(String),
    CompilerFailed(String),
    /// A computational page cannot export in the selected mode. Never clipped or omitted.
    Calculation {
        page_index: usize,
        reason: crate::calculation::CalculationError,
    },
    /// The combined compile failed and one block (or the Page text, `block_index: None`) fails
    /// on its own in the same container, so the writer is told where to look.
    Located {
        page_index: usize,
        block_index: Option<usize>,
        message: String,
    },
    Io(std::io::Error),
}

impl std::fmt::Display for ExportError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidRoot(path) => {
                write!(
                    formatter,
                    "export root is not a directory: {}",
                    path.display()
                )
            }
            Self::InvalidOutputName(name) => write!(formatter, "unsafe PDF output name: {name}"),
            Self::InvalidPage(message) => write!(formatter, "invalid page export: {message}"),
            Self::InvalidImagePath(path) => write!(formatter, "unsafe image path: {path}"),
            Self::CompilerFailed(message) => write!(formatter, "Typst export failed: {message}"),
            Self::Calculation { page_index, reason } => {
                write!(formatter, "computational page {}: {reason}", page_index + 1)
            }
            Self::Located {
                page_index,
                block_index: Some(block_index),
                message,
            } => write!(
                formatter,
                "page {}, block {}: {message}",
                page_index + 1,
                block_index + 1
            ),
            Self::Located {
                page_index,
                block_index: None,
                message,
            } => write!(formatter, "page {}, Page text: {message}", page_index + 1),
            Self::Io(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for ExportError {}

impl From<std::io::Error> for ExportError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// Export ordered pages as one PDF. Each page keeps its own physical geometry, ink stays
/// vector, and Typst text stays selectable. Page order is the caller's (manifest) order.
///
/// `allow_remote_packages` governs whether an uncached Typst package may be downloaded so the
/// export matches the on-screen preview.
pub fn export_pages(
    notebook_root: &Path,
    output_name: &str,
    pages: &[ExportPage],
    allow_remote_packages: bool,
) -> Result<ExportResult, ExportError> {
    let root = notebook_root
        .canonicalize()
        .map_err(|_| ExportError::InvalidRoot(notebook_root.to_path_buf()))?;
    if !root.is_dir() {
        return Err(ExportError::InvalidRoot(root));
    }
    validate_output_name(output_name)?;
    if pages.is_empty() {
        return Err(ExportError::InvalidPage(
            "export needs at least one page".to_owned(),
        ));
    }
    check_work_budget(pages, EXPORT_WORK_BUDGET)?;
    for page in pages {
        validate_page(&root, page, None)?;
    }

    let pdf_bytes = compile_pdf(&root, pages, allow_remote_packages)?;

    let exports = root.join("exports");
    let canonical_exports = goodtype_core::paths::ensure_dir(&root, &exports, "exports")
        .map_err(|_| ExportError::InvalidRoot(exports))?;

    let destination = canonical_exports.join(output_name);
    goodtype_core::storage::files::persist_atomic(&destination, &pdf_bytes, true)?;

    Ok(ExportResult {
        output_path: destination,
    })
}

/// Render one derived page without creating an export file or changing notebook content.
pub fn render_page_pdf(notebook_root: &Path, page: &ExportPage) -> Result<Vec<u8>, ExportError> {
    let root = notebook_root
        .canonicalize()
        .map_err(|_| ExportError::InvalidRoot(notebook_root.to_path_buf()))?;
    if !root.is_dir() {
        return Err(ExportError::InvalidRoot(root));
    }
    check_work_budget(std::slice::from_ref(page), EXPORT_WORK_BUDGET)?;
    validate_page(&root, page, None)?;
    // Optional library previews never trigger background package downloads.
    compile_pdf(&root, std::slice::from_ref(page), false)
}

/// Compile the ordered pages into PDF bytes in-process. Generated helper files
/// (blocks, ink SVGs) live only in memory — nothing is written inside the notebook tree.
fn compile_pdf(
    root: &Path,
    pages: &[ExportPage],
    allow_remote_packages: bool,
) -> Result<Vec<u8>, ExportError> {
    let (source, overlay) = compose_with_policy(root, pages, None, allow_remote_packages)?;
    crate::embedded::export_pdf(root, "page.typ", source, overlay, allow_remote_packages).map_err(
        |message| {
            locate_failure(root, pages, allow_remote_packages)
                .unwrap_or(ExportError::CompilerFailed(message))
        },
    )
}

/// After the combined compile failed: compile each block and each Page text alone, in the same
/// container the export places it in, and name the first one that fails. A failure that only
/// exists between blocks (a label defined twice) is not found here and keeps the bare message.
fn locate_failure(
    root: &Path,
    pages: &[ExportPage],
    allow_remote_packages: bool,
) -> Option<ExportError> {
    let alone = |page: &ExportPage| {
        let (source, overlay) = compose_with_policy(
            root,
            std::slice::from_ref(page),
            None,
            allow_remote_packages,
        )
        .ok()?;
        crate::embedded::export_document(
            root,
            "page.typ",
            source,
            overlay,
            allow_remote_packages,
            None,
        )
        .err()
    };
    for (page_index, page) in pages.iter().enumerate() {
        if page.calculation.is_some() {
            continue;
        }
        // The page's geometry, paper and style without its content; cloned per item so a large
        // page is never copied whole.
        let empty = || ExportPage {
            calculation: None,
            width_pt: page.width_pt,
            height_pt: page.height_pt,
            shared_style: page.shared_style.clone(),
            background: page.background.clone(),
            page_text_baseline_grid: page.page_text_baseline_grid,
            page_typst: None,
            blocks: Vec::new(),
            strokes: Vec::new(),
            shapes: Vec::new(),
            images: Vec::new(),
        };
        if page.page_typst.is_some()
            && let Some(message) = alone(&ExportPage {
                page_typst: page.page_typst.clone(),
                ..empty()
            })
        {
            return Some(ExportError::Located {
                page_index,
                block_index: None,
                message,
            });
        }
        for (block_index, block) in page.blocks.iter().enumerate() {
            if let Some(message) = alone(&ExportPage {
                blocks: vec![block.clone()],
                // Plain paper: only the block is under test, not a PDF background.
                background: PageBackground::Plain {
                    color: "#ffffff".to_owned(),
                },
                ..empty()
            }) {
                return Some(ExportError::Located {
                    page_index,
                    block_index: Some(block_index),
                    message,
                });
            }
        }
    }
    None
}

type Composition = ExportSource;
fn compose(
    root: &Path,
    pages: &[ExportPage],
    files: Option<&crate::GrantedFiles>,
) -> Result<Composition, ExportError> {
    compose_with_policy(root, pages, files, false)
}

fn compose_with_policy(
    root: &Path,
    pages: &[ExportPage],
    files: Option<&crate::GrantedFiles>,
    allow_remote_packages: bool,
) -> Result<Composition, ExportError> {
    let mut overlay: Vec<(String, Vec<u8>)> = Vec::new();
    let mut main = String::new();
    for (page_index, page) in pages.iter().enumerate() {
        if page_index > 0 {
            // An explicit break keeps consecutive same-geometry pages distinct; the following
            // `#set page` then applies to the fresh empty page.
            main.push_str("#pagebreak()\n");
        }
        // Each page in its own scope: a top-level `#set page` otherwise wraps every later page,
        // nesting the document one level per page until a long export overflows the stack.
        main.push_str("#[\n");
        if let Some(calculation) = &page.calculation {
            if files.is_some() {
                return Err(ExportError::InvalidPage(
                    "computational pages are not supported by helper rendering".into(),
                ));
            }
            // Saved results only: export never runs code. Text rules stay scoped to this page.
            let (source, files) = crate::calculation::export_source(
                root,
                calculation,
                &format!("calculation-{page_index}"),
            )
            .map_err(|reason| ExportError::Calculation { page_index, reason })?;
            main.push_str(&source);
            main.push_str("]\n");
            overlay.extend(files);
            continue;
        }
        main.push_str(&generated_typst_source(page, page_index));
        main.push_str("]\n");
        if let Some(page_text) = &page.page_typst {
            let source = compose_page_text(root, page, page_text, files, allow_remote_packages)
                .map_err(ExportError::CompilerFailed)?
                .source;
            overlay.push((format!("page-text-{page_index}.typ"), source.into_bytes()));
        }
        for (index, block) in page.blocks.iter().enumerate() {
            let source = match page.shared_style.as_deref() {
                Some(style) if !style.is_empty() => format!("{style}\n{}", block.source),
                _ => block.source.clone(),
            };
            overlay.push((
                format!("block-{page_index}-{index}.typ"),
                source.into_bytes(),
            ));
        }
        if let Some(paper) = template_svg(page) {
            overlay.push((format!("paper-{page_index}.svg"), paper.into_bytes()));
        }
        for (stratum_index, stratum) in ink_strata(page).iter().enumerate() {
            overlay.push((
                format!("ink-{page_index}-{stratum_index}.svg"),
                ink_svg_for(page, stratum.strokes.iter().copied()).into_bytes(),
            ));
        }
        for (index, stratum) in shape_strata(page).iter().enumerate() {
            overlay.push((
                format!("shape-{page_index}-{index}.svg"),
                shape_svg(page, &stratum.shapes).into_bytes(),
            ));
        }
    }
    Ok((main, overlay))
}

/// The notebook's filename rule, plus a `.pdf` extension. Shared rather than restated, so an export
/// cannot be named something the store would refuse — a Windows device name such as `con.pdf`.
fn validate_output_name(name: &str) -> Result<(), ExportError> {
    if !name.ends_with(".pdf") || goodtype_core::paths::validate_filename(name).is_err() {
        return Err(ExportError::InvalidOutputName(name.to_owned()));
    }
    Ok(())
}

/// Refuse an export whose total work exceeds `budget` ([`EXPORT_WORK_BUDGET`]), before any of it is
/// composed, and say what made it large.
fn check_work_budget(pages: &[ExportPage], budget: usize) -> Result<(), ExportError> {
    let (mut items, mut points) = (0usize, 0usize);
    for page in pages {
        items = items.saturating_add(
            page.blocks.len()
                + page.strokes.len()
                + page.shapes.len()
                + page.images.len()
                + usize::from(page.page_typst.is_some()),
        );
        for stroke in &page.strokes {
            points = points.saturating_add(stroke.points.len());
        }
    }
    let work = pages.len().saturating_add(items).saturating_add(points);
    if work > budget {
        return Err(ExportError::InvalidPage(format!(
            "export is too large: {} pages with {items} strokes and objects and {points} ink \
             points add up to {work} units, over the limit of {budget}; export fewer \
             pages at a time",
            pages.len()
        )));
    }
    Ok(())
}

fn validate_page(
    root: &Path,
    page: &ExportPage,
    files: Option<&crate::GrantedFiles>,
) -> Result<(), ExportError> {
    valid_positive_dimension(page.width_pt, "page width")?;
    valid_positive_dimension(page.height_pt, "page height")?;
    if page.calculation.is_some()
        && (page.page_typst.is_some()
            || !page.blocks.is_empty()
            || !page.strokes.is_empty()
            || !page.shapes.is_empty()
            || !page.images.is_empty()
            || (page.width_pt - goodtype_core::calculation::A4_WIDTH_PT).abs() > 0.001)
    {
        // Computational pages have no free objects in this format. Refuse rather than drop them.
        return Err(ExportError::InvalidPage(
            "computational page has free objects or a non-A4 width".to_owned(),
        ));
    }
    if page
        .shared_style
        .as_ref()
        .is_some_and(|style| style.len() > MAX_SOURCE_BYTES)
    {
        return Err(ExportError::InvalidPage(
            "shared Typst style is too large".to_owned(),
        ));
    }
    // Storage bounds the shared style and each source file separately, so the export does too;
    // their sum is not a stored file and is not capped.
    if page
        .page_typst
        .as_ref()
        .is_some_and(|source| source.len() > MAX_SOURCE_BYTES)
    {
        return Err(ExportError::InvalidPage(
            "page Typst source is too large".to_owned(),
        ));
    }

    match &page.background {
        PageBackground::Plain { color } => {
            if !valid_color(color) {
                return Err(ExportError::InvalidPage("invalid page color".to_owned()));
            }
        }
        // Re-checked here even though storage already did: export is reached by its own command
        // and must not assume the page came through a write it can vouch for.
        PageBackground::Template { template } => goodtype_core::template::validate(template)
            .map_err(|reason| ExportError::InvalidPage(reason.to_owned()))?,
        PageBackground::Pdf { source_path, page } => {
            if *page == 0 {
                return Err(ExportError::InvalidPage(
                    "PDF page numbers start at one".to_owned(),
                ));
            }
            if Path::new(source_path)
                .components()
                .next()
                .is_none_or(|component| {
                    component.as_os_str() != goodtype_core::SourceRole::Reference.directory()
                })
            {
                return Err(ExportError::InvalidImagePath(source_path.clone()));
            }
            validate_relative_image(root, source_path, files)?;
        }
    }

    for block in &page.blocks {
        valid_position(block.x, block.y)?;
        valid_positive_dimension(block.layout_width_pt, "block width")?;
        valid_positive_dimension(block.scale, "block scale")?;
        if !block.rotation_degrees.is_finite() {
            return Err(ExportError::InvalidPage(
                "non-finite block rotation".to_owned(),
            ));
        }
        if block.source.len() > MAX_SOURCE_BYTES {
            return Err(ExportError::InvalidPage(
                "Typst block source is too large".to_owned(),
            ));
        }
    }

    for stroke in &page.strokes {
        if !valid_color(&stroke.color) {
            return Err(ExportError::InvalidPage("invalid stroke color".to_owned()));
        }
        valid_positive_dimension(stroke.width_pt, "stroke width")?;
        for point in &stroke.points {
            valid_position(point.x, point.y)?;
        }
        let transform = stroke.transform;
        for value in [
            transform.translate_x,
            transform.translate_y,
            transform.scale_x,
            transform.scale_y,
            transform.rotation_degrees,
        ] {
            if !value.is_finite() {
                return Err(ExportError::InvalidPage(
                    "non-finite stroke transform".to_owned(),
                ));
            }
        }
    }

    for image in &page.images {
        validate_relative_image(root, &image.relative_path, files)?;
        valid_position(image.x, image.y)?;
        valid_positive_dimension(image.width_pt, "image width")?;
        valid_positive_dimension(image.height_pt, "image height")?;
        valid_positive_dimension(image.scale, "image scale")?;
        if !image.rotation_degrees.is_finite() {
            return Err(ExportError::InvalidPage(
                "non-finite image rotation".to_owned(),
            ));
        }
    }
    for shape in &page.shapes {
        valid_position(shape.x, shape.y)?;
        valid_positive_dimension(shape.scale, "shape scale")?;
        if !shape.rotation_degrees.is_finite() {
            return Err(ExportError::InvalidPage(
                "non-finite shape rotation".to_owned(),
            ));
        }
        shape
            .geometry
            .validate()
            .map_err(|message| ExportError::InvalidPage(message.to_owned()))?;
        shape
            .style
            .validate_for(&shape.geometry)
            .map_err(|message| ExportError::InvalidPage(message.to_owned()))?;
    }
    Ok(())
}

fn valid_positive_dimension(value: f64, name: &str) -> Result<(), ExportError> {
    if value.is_finite() && value > 0.0 && value <= MAX_DIMENSION_PT {
        Ok(())
    } else {
        Err(ExportError::InvalidPage(format!("invalid {name}")))
    }
}

fn valid_position(x: f64, y: f64) -> Result<(), ExportError> {
    if x.is_finite() && y.is_finite() {
        Ok(())
    } else {
        Err(ExportError::InvalidPage(
            "non-finite object position".to_owned(),
        ))
    }
}

use goodtype_core::valid_hex_color as valid_color;

/// An image path out of the notebook, checked by the same rule the store applied when it wrote
/// one. These names come from canonical JSON, so the strict notebook rule is the right one — and
/// sharing it means export cannot end up accepting a name the store would have refused.
fn validate_relative_image(
    root: &Path,
    relative: &str,
    files: Option<&crate::GrantedFiles>,
) -> Result<(), ExportError> {
    if let Some(files) = files {
        goodtype_core::paths::validate_relative(relative)
            .map_err(|_| ExportError::InvalidImagePath(relative.into()))?;
        return files
            .contains_key(&format!("/{relative}"))
            .then_some(())
            .ok_or_else(|| ExportError::CompilerFailed(format!("not shared: /{relative}")));
    }

    goodtype_core::paths::resolve_file(root, relative)
        .map(|_| ())
        .map_err(|_| ExportError::InvalidImagePath(relative.to_owned()))
}

#[cfg(test)]
fn combined_typst_source(pages: &[ExportPage]) -> String {
    let mut source = String::new();
    for (page_index, page) in pages.iter().enumerate() {
        if page_index > 0 {
            // An explicit break keeps consecutive same-geometry pages distinct; the following
            // `#set page` then applies to the fresh empty page.
            source.push_str("#pagebreak()\n");
        }
        source.push_str(&generated_typst_source(page, page_index));
    }
    source
}

fn generated_typst_source(page: &ExportPage, page_index: usize) -> String {
    // The paper colour is the page fill rather than a placed rectangle, so it reaches the very
    // edge without depending on a shape being sized exactly right.
    let fill = match &page.background {
        PageBackground::Plain { color } => Some(color.clone()),
        PageBackground::Template { template } => Some(template.background_color.clone()),
        PageBackground::Pdf { .. } => None,
    };
    let mut source = match fill {
        Some(color) => format!(
            "#set page(width: {}pt, height: {}pt, margin: 0pt, fill: rgb(\"{}\"))\n",
            page.width_pt,
            page.height_pt,
            typst_string(&color),
        ),
        None => format!(
            // Explicit, so a preceding computational page's white fill does not carry over.
            "#set page(width: {}pt, height: {}pt, margin: 0pt, fill: none)\n",
            page.width_pt, page.height_pt
        ),
    };
    // Placed first so everything else stacks on top of it: the template is paper, not content.
    if matches!(page.background, PageBackground::Template { .. }) {
        source.push_str(&format!(
            "#place(top + left)[#image(\"paper-{page_index}.svg\", width: {}pt, height: {}pt)]\n",
            page.width_pt, page.height_pt
        ));
    }
    if let PageBackground::Pdf {
        source_path,
        page: pdf_page,
    } = &page.background
    {
        source.push_str(&format!(
            "#place(top + left)[#image(\"/{}\", page: {}, width: {}pt, height: {}pt, fit: \"stretch\")]\n",
            typst_string(source_path),
            pdf_page,
            page.width_pt,
            page.height_pt
        ));
    }
    let strata = ink_strata(page);
    let shapes = shape_strata(page);
    let mut objects =
        Vec::with_capacity(page.blocks.len() + page.images.len() + shapes.len() + strata.len() + 1);
    if page.page_typst.is_some() {
        let layout = page_text_layout(page);
        objects.push((0, 0, format!(
            "#place(top + left, dx: {}pt, dy: {}pt)[#block(width: {}pt)[{COUNTER_RESETS}#include \"page-text-{page_index}.typ\"]]\n",
            layout.x, layout.y, layout.width,
        )));
    }
    for (index, block) in page.blocks.iter().enumerate() {
        objects.push((
            block.z_index,
            block.order,
            format!(
                "#place(top + left, dx: {}pt, dy: {}pt)[#rotate({}deg, origin: top + left)[#scale(x: {}%, y: {}%, origin: top + left)[#block(width: {}pt)[{COUNTER_RESETS}#include \"block-{page_index}-{index}.typ\"]]]]\n",
                block.x,
                block.y,
                block.rotation_degrees,
                block.scale * 100.0,
                block.scale * 100.0,
                block.layout_width_pt,
            ),
        ));
    }
    for image in &page.images {
        objects.push((
            image.z_index,
            image.order,
            format!(
                "#place(top + left, dx: {}pt, dy: {}pt)[#rotate({}deg, origin: top + left)[#scale(x: {}%, y: {}%, origin: top + left)[#image(\"/{}\", width: {}pt, height: {}pt)]]]\n",
                image.x,
                image.y,
                image.rotation_degrees,
                image.scale * 100.0,
                image.scale * 100.0,
                typst_string(&image.relative_path),
                image.width_pt,
                image.height_pt,
            ),
        ));
    }
    for (index, stratum) in shapes.iter().enumerate() {
        objects.push((
            stratum.z_index,
            stratum.order,
            format!(
                "#place(top + left)[#image(\"shape-{page_index}-{index}.svg\", width: {}pt, height: {}pt)]\n",
                page.width_pt, page.height_pt
            ),
        ));
    }
    for (index, stratum) in strata.iter().enumerate() {
        objects.push((
            stratum.z_index,
            stratum.order,
            format!(
                "#place(top + left)[#image(\"ink-{page_index}-{index}.svg\", width: {}pt, height: {}pt)]\n",
                page.width_pt, page.height_pt
            ),
        ));
    }
    objects.sort_by_key(|(z_index, order, _)| (*z_index, *order));
    for (_, _, object) in objects {
        source.push_str(&object);
    }
    source
}

struct InkStratum<'a> {
    z_index: i32,
    order: usize,
    strokes: Vec<&'a ExportStroke>,
}

fn ink_strata(page: &ExportPage) -> Vec<InkStratum<'_>> {
    let mut boundaries: Vec<i32> = page
        .blocks
        .iter()
        .map(|block| block.z_index)
        .chain(page.images.iter().map(|image| image.z_index))
        .chain(page.shapes.iter().map(|shape| shape.z_index))
        .chain(page.page_typst.as_ref().map(|_| 0))
        .collect();
    boundaries.sort_unstable();
    let mut strokes: Vec<(usize, &ExportStroke)> = page.strokes.iter().enumerate().collect();
    strokes.sort_by_key(|(order, stroke)| (stroke.z_index, *order));

    let mut groups: Vec<(usize, InkStratum<'_>)> = Vec::new();
    for (stroke_order, stroke) in strokes {
        let band = boundaries.partition_point(|boundary| *boundary <= stroke.z_index);
        if groups
            .last()
            .is_some_and(|(last_band, _)| *last_band == band)
        {
            groups.last_mut().unwrap().1.strokes.push(stroke);
        } else {
            groups.push((
                band,
                InkStratum {
                    z_index: stroke.z_index,
                    // Object order is always below this offset, so an equal z-index keeps ink
                    // after the object just as the screen DOM does.
                    order: INK_ORDER_OFFSET + stroke_order,
                    strokes: vec![stroke],
                },
            ));
        }
    }
    groups.into_iter().map(|(_, stratum)| stratum).collect()
}

/// Escape a string being embedded in generated Typst source.
///
/// The backslash goes first and must stay first: escaping it after the quote would turn the `\"`
/// this produces back into a literal backslash followed by an unescaped quote. Nothing reaching
/// here can currently contain one — colours are hex-validated and paths went through
/// `validate_relative`, which refuses `\` — but this is the one function standing between
/// canonical content and generated code, and it should not depend on its callers to be safe.
pub(crate) fn typst_string(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t")
}

#[derive(Clone, Copy)]
struct PageTextLayout {
    x: f64,
    y: f64,
    width: f64,
    line_spacing_pt: f64,
    columns: u8,
}

struct PageTextBounds {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

/// Shared Page text placement for full-page review previews.
pub fn page_text_preview_geometry(page: &ExportPage) -> (f64, f64, f64) {
    let layout = page_text_layout(page);
    (layout.x, layout.y, layout.width)
}
/// The Page text measure for this page, the width previews and preset checks compile at.
pub fn page_text_width(page: &ExportPage) -> f64 {
    page_text_layout(page).width
}

fn page_text_layout(page: &ExportPage) -> PageTextLayout {
    const MARGIN: f64 = 36.0;
    let fallback = PageTextLayout {
        x: MARGIN,
        y: MARGIN,
        width: (page.width_pt - 2.0 * MARGIN).max(72.0),
        line_spacing_pt: 16.0,
        columns: 1,
    };
    let PageBackground::Template { template } = &page.background else {
        return fallback;
    };
    let Some((area, guide_spacing, horizontal_only)) =
        template.elements.iter().find_map(|element| match element {
            TemplateElement::HorizontalLines {
                area, spacing_pt, ..
            } => Some((area, *spacing_pt, true)),
            TemplateElement::Grid {
                area, spacing_pt, ..
            }
            | TemplateElement::Dots {
                area, spacing_pt, ..
            } => Some((area, *spacing_pt, false)),
            _ => None,
        })
    else {
        return fallback;
    };
    let Some(bounds) = page_text_bounds(area, page.width_pt, page.height_pt) else {
        return fallback;
    };
    let spacing = if guide_spacing < 18.0 {
        guide_spacing * 2.0
    } else {
        guide_spacing
    };
    let geometry = PageGeometry {
        width_pt: page.width_pt,
        height_pt: page.height_pt,
    };
    let shapes = resolve(template, &geometry);
    let mut rows = shapes
        .iter()
        .filter_map(|shape| match shape {
            TemplateShape::Dot { cy, .. } => Some(*cy),
            TemplateShape::Line { y1, y2, .. } if y1 == y2 => Some(*y1),
            _ => None,
        })
        .collect::<Vec<_>>();
    let mut columns = shapes
        .iter()
        .filter_map(|shape| match shape {
            TemplateShape::Dot { cx, .. } => Some(*cx),
            TemplateShape::Line { x1, x2, .. } if x1 == x2 => Some(*x1),
            _ => None,
        })
        .collect::<Vec<_>>();
    rows.sort_by(f64::total_cmp);
    rows.dedup();
    columns.sort_by(f64::total_cmp);
    columns.dedup();
    let baseline = rows
        .into_iter()
        .find(|row| *row >= bounds.top + if horizontal_only { 0.0 } else { guide_spacing })
        .unwrap_or(bounds.top + spacing);
    let column = columns
        .into_iter()
        .find(|column| *column >= bounds.left)
        .unwrap_or(bounds.left);
    let x = if horizontal_only { bounds.left } else { column } + 2.0;
    PageTextLayout {
        x,
        y: (baseline - 13.0).max(0.0),
        width: (bounds.right - guide_spacing - x).max(72.0),
        line_spacing_pt: spacing,
        columns: u8::from(template.elements.iter().any(|element| {
            matches!(
                element,
                TemplateElement::Rule {
                    edge: Edge::CenterX,
                    ..
                }
            )
        })) + 1,
    }
}

pub fn prepared_page_text(root: &Path, page: &ExportPage, source: &str) -> Result<String, String> {
    Ok(compose_page_text(root, page, source, None, false)?.source)
}

/// The generated Page text document, plus what is needed to map its diagnostics back.
pub struct PageTextComposition {
    pub source: String,
    pub prepared: crate::page_source::PageSource,
    /// Byte offset of the inlined preamble in [`Self::source`], for a preamble-form preset.
    pub preamble_start: Option<usize>,
}

/// Compose Page text exactly as preview, export, editor checks and preset validation see it.
/// `files` restricts project reads to granted bytes; the package policy is the caller's.
pub fn compose_page_text(
    root: &Path,
    page: &ExportPage,
    source: &str,
    files: Option<&crate::GrantedFiles>,
    allow_remote_packages: bool,
) -> Result<PageTextComposition, String> {
    validate_page(root, page, files).map_err(|error| error.to_string())?;
    let prepared = match files {
        Some(f) => crate::page_source::prepare_granted(root, source, f, allow_remote_packages)?,
        None => crate::page_source::prepare(root, source, allow_remote_packages)?,
    };
    let (body, preamble_start) = page_text_source_with(
        page,
        prepared
            .preamble
            .as_ref()
            .map(|preamble| preamble.text.as_str()),
        &prepared.body,
    );
    let style = match page.shared_style.as_deref() {
        Some(style) if !style.is_empty() && !prepared.managed => Some(style),
        _ => None,
    };
    Ok(match style {
        Some(style) => PageTextComposition {
            source: format!("{style}\n{body}"),
            preamble_start: preamble_start.map(|start| start + style.len() + 1),
            prepared,
        },
        None => PageTextComposition {
            source: body,
            preamble_start,
            prepared,
        },
    })
}

/// Locate the copied body using the composition's explicit suffix, never a text search.
pub fn page_text_body_offset(page: &ExportPage, generated: &str, body: &str) -> Option<usize> {
    let suffix = if page_text_layout(page).columns == 2 {
        2
    } else {
        0
    };
    let end = generated.len().checked_sub(suffix)?;
    let start = end.checked_sub(body.len())?;
    (generated.get(start..end)? == body).then_some(start)
}

#[cfg(test)]
fn page_text_source(page: &ExportPage, source: &str) -> String {
    page_text_source_with(page, None, source).0
}

/// Goodtype's text prelude, then a preamble preset — so its own `#set text` and other rules win
/// over Goodtype's defaults, as a function preset's `#show` already does — then the body.
fn page_text_source_with(
    page: &ExportPage,
    preamble: Option<&str>,
    source: &str,
) -> (String, Option<usize>) {
    let layout = page_text_layout(page);
    let color = match &page.background {
        PageBackground::Plain { color } => color,
        PageBackground::Template { template } => &template.background_color,
        PageBackground::Pdf { .. } => "#ffffff",
    };
    let text_color = readable_text(color);
    let leading = (layout.line_spacing_pt - 11.0).max(0.0);
    let rhythm = if page.page_text_baseline_grid {
        format!("{}pt", layout.line_spacing_pt)
    } else {
        "1em".into()
    };
    let mut prelude = format!(
        "#set text(size: 11pt, fill: rgb(\"{text_color}\"), top-edge: 1em, bottom-edge: 0em)\n#set par(leading: {leading}pt, spacing: {leading}pt)\n#let goodtype_rhythm = {rhythm}"
    );
    if page.page_text_baseline_grid {
        // Reserve whole rows and put the visible block on the final row instead of at the top.
        prelude.push_str(&format!(
            "\n#let goodtype_gap = {leading}pt\n#let goodtype_snap_block(it) = block(\n  above: goodtype_gap,\n  below: goodtype_gap,\n  layout(size => {{\n    let measured = measure(width: size.width, it)\n    let rows = calc.max(1, calc.ceil((measured.height + goodtype_gap) / goodtype_rhythm))\n    block(width: size.width, height: rows * goodtype_rhythm - goodtype_gap, align(bottom, it))\n  }}),\n)\n#show heading: set block(above: 0pt, below: 0pt)\n#show math.equation.where(block: true): set block(above: 0pt, below: 0pt)\n#show heading: goodtype_snap_block\n#show math.equation.where(block: true): goodtype_snap_block",
        ));
    }
    let mut generated = prelude;
    generated.push('\n');
    let preamble_start = preamble.map(|preamble| {
        let start = generated.len();
        generated.push_str(preamble);
        generated.push('\n');
        start
    });
    if layout.columns == 2 {
        generated.push_str(&format!(
            "#columns(2, gutter: {}pt)[\n{source}\n]",
            layout.line_spacing_pt
        ));
    } else {
        generated.push_str(source);
    }
    (generated, preamble_start)
}

fn page_text_bounds(area: &Area, width_pt: f64, height_pt: f64) -> Option<PageTextBounds> {
    let bounds = PageTextBounds {
        left: area.left_pt,
        top: area.top_pt,
        right: width_pt - area.right_pt,
        bottom: height_pt - area.bottom_pt,
    };
    (bounds.right > bounds.left && bounds.bottom > bounds.top).then_some(bounds)
}

fn readable_text(color: &str) -> &'static str {
    let Some(hex) = color.strip_prefix('#').filter(|hex| hex.len() == 6) else {
        return "#16212b";
    };
    let Ok(value) = u32::from_str_radix(hex, 16) else {
        return "#16212b";
    };
    let luminance = ((value >> 16) * 299 + ((value >> 8) & 255) * 587 + (value & 255) * 114) / 1000;
    if luminance < 110 {
        "#eef1f4"
    } else {
        "#16212b"
    }
}

/// The page's template as SVG, or `None` when the paper carries no ruling.
///
/// The mirror of `templateSvg` in `apps/desktop/src/lib/page/template.ts`. Both go through
/// `goodtype_core::template::resolve`, whose two implementations are pinned by
/// `fixtures/templates/resolved.json` — which is what stops the PDF putting a line where the
/// screen did not.
///
/// The paper colour is not repeated here: it is the Typst page fill, so it reaches the edge.
fn template_svg(page: &ExportPage) -> Option<String> {
    let PageBackground::Template { template } = &page.background else {
        return None;
    };
    let geometry = PageGeometry {
        width_pt: page.width_pt,
        height_pt: page.height_pt,
    };
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}pt" height="{}pt" viewBox="0 0 {} {}">"#,
        page.width_pt, page.height_pt, page.width_pt, page.height_pt
    );
    for shape in resolve(template, &geometry) {
        match shape {
            TemplateShape::Line {
                x1,
                y1,
                x2,
                y2,
                color,
                weight_pt,
            } => svg.push_str(&format!(
                r#"<line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" stroke="{color}" stroke-width="{weight_pt}"/>"#
            )),
            TemplateShape::Dot {
                cx,
                cy,
                radius_pt,
                color,
            } => svg.push_str(&format!(
                r#"<circle cx="{cx}" cy="{cy}" r="{radius_pt}" fill="{color}"/>"#
            )),
        }
    }
    svg.push_str("</svg>");
    Some(svg)
}

#[cfg(test)]
fn ink_svg(page: &ExportPage) -> String {
    ink_svg_for(page, &page.strokes)
}

fn ink_svg_for<'a>(
    page: &ExportPage,
    strokes: impl IntoIterator<Item = &'a ExportStroke>,
) -> String {
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}pt" height="{}pt" viewBox="0 0 {} {}">"#,
        page.width_pt, page.height_pt, page.width_pt, page.height_pt
    );
    // Ink is exported as its silhouette, filled — not as a stroked centreline.
    // A constant `stroke-width` cannot vary along a path, which is how pressure used to be
    // visible on screen and flat in the PDF. Filling the same polygon the canvas draws makes the
    // export match what was written.
    for stroke in strokes {
        if stroke.points.is_empty() {
            continue;
        }
        let scale = stroke
            .transform
            .scale_x
            .abs()
            .max(stroke.transform.scale_y.abs());
        let points: Vec<OutlinePoint> = stroke
            .points
            .iter()
            .map(|point| {
                let placed = transformed_point(*point, stroke.transform);
                OutlinePoint {
                    x: placed.x,
                    y: placed.y,
                    pressure: point.pressure,
                }
            })
            .collect();
        let polygons = patterned_outline_points(
            &points,
            &OutlineOptions {
                width_pt: stroke.width_pt * scale,
                pressure: stroke.pressure,
                taper: stroke.taper,
                // Stored in the stroke's own points; the silhouette is built after the transform,
                // so the lineage scales with it exactly as the width does.
                trim: stroke.trim.map(|trim| OutlineTrim {
                    start: trim.start_pt * scale,
                    end: trim.end_pt * scale,
                }),
            },
            stroke.pattern,
            stroke.pattern_spacing,
            stroke.tool == StrokeTool::Pen,
        );
        if polygons.is_empty() {
            continue;
        }
        svg.push_str(r#"<path d=""#);
        for polygon in polygons {
            for (index, vertex) in polygon.iter().enumerate() {
                svg.push_str(if index == 0 { "M " } else { " L " });
                svg.push_str(&format!("{} {}", vertex.x, vertex.y));
            }
            svg.push_str(" Z ");
        }
        // One filled shape per stroke, so translucency is honest: overlapping segments used to
        // double-darken at every joint, which is why an even alpha was not previously safe.
        let opacity = stroke.opacity.clamp(0.0, 1.0);
        svg.push_str(&format!(
            r#"" fill="{}" fill-opacity="{opacity}" fill-rule="nonzero"/>"#,
            stroke.color
        ));
    }
    svg.push_str("</svg>");
    svg
}

/// Shapes that sit next to each other in the stack, with no block, image, or ink between them.
///
/// Ink already groups this way, and for the same reason: one overlay per run keeps the number of
/// generated files proportional to how interleaved the page actually is rather than to how many
/// marks are on it, while still letting anything layered between two shapes come out between them.
struct ShapeStratum<'a> {
    z_index: i32,
    order: usize,
    shapes: Vec<&'a ExportShape>,
}

fn shape_strata(page: &ExportPage) -> Vec<ShapeStratum<'_>> {
    let mut boundaries: Vec<i32> = page
        .blocks
        .iter()
        .map(|block| block.z_index)
        .chain(page.images.iter().map(|image| image.z_index))
        .chain(page.strokes.iter().map(|stroke| stroke.z_index))
        .chain(page.page_typst.as_ref().map(|_| 0))
        .collect();
    boundaries.sort_unstable();
    let mut shapes: Vec<&ExportShape> = page.shapes.iter().collect();
    shapes.sort_by_key(|shape| (shape.z_index, shape.order));

    let mut groups: Vec<(usize, ShapeStratum<'_>)> = Vec::new();
    for shape in shapes {
        let band = boundaries.partition_point(|boundary| *boundary <= shape.z_index);
        if groups
            .last()
            .is_some_and(|(last_band, _)| *last_band == band)
        {
            groups.last_mut().unwrap().1.shapes.push(shape);
        } else {
            groups.push((
                band,
                ShapeStratum {
                    z_index: shape.z_index,
                    order: shape.order,
                    shapes: vec![shape],
                },
            ));
        }
    }
    groups.into_iter().map(|(_, stratum)| stratum).collect()
}

fn shape_svg(page: &ExportPage, shapes: &[&ExportShape]) -> String {
    let elements = shapes
        .iter()
        .map(|shape| shape_element(shape))
        .collect::<String>();
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}pt" height="{}pt" viewBox="0 0 {} {}">{elements}</svg>"#,
        page.width_pt, page.height_pt, page.width_pt, page.height_pt
    )
}

/// Mirrors `shapeDashArray` in `apps/desktop/src/lib/shape/geometry.ts`, so a patterned shape
/// exports with the spacing it shows on screen. Round caps add one width to every visible dash.
fn shape_dash_array(style: &ShapeStyle) -> Option<[f64; 2]> {
    let width = style.stroke_width_pt;
    let spacing = style.pattern_spacing;
    match style.pattern {
        StrokePattern::Solid => None,
        StrokePattern::Dashed => Some([
            ((width * 4.0).max(6.0) - width).max(0.01),
            (width * 2.5).max(3.5) * spacing + width,
        ]),
        StrokePattern::Dotted => Some([0.01, (width * 2.75).max(4.0) * spacing]),
    }
}

struct EndCap {
    kind: ShapeCap,
    points: Vec<ShapePoint>,
    radius: f64,
}

/// Cap marks with the radius of their outline, in the shape's local coordinates.
pub fn shape_cap_marks(
    geometry: &ShapeGeometry,
    style: &ShapeStyle,
) -> impl Iterator<Item = (Vec<ShapePoint>, f64)> {
    shape_caps(geometry, style)
        .0
        .into_iter()
        .map(|cap| (cap.points, cap.radius))
}

// Mirrors shapeCaps in the desktop geometry module.
fn shape_caps(
    geometry: &ShapeGeometry,
    style: &ShapeStyle,
) -> (Vec<EndCap>, Option<ShapeGeometry>) {
    use goodtype_core::BezierNode;
    let nodes = match geometry {
        ShapeGeometry::Line { start, end } => vec![
            BezierNode {
                point: *start,
                handle_in: None,
                handle_out: None,
            },
            BezierNode {
                point: *end,
                handle_in: None,
                handle_out: None,
            },
        ],
        ShapeGeometry::Spline {
            nodes,
            closed: false,
        } => nodes.clone(),
        _ => return (Vec::new(), Some(geometry.clone())),
    };
    if nodes.len() < 2 {
        return (Vec::new(), Some(geometry.clone()));
    }
    let width = style.stroke_width_pt;
    let mut caps = Vec::new();
    for (start, kind) in [(true, style.start_cap), (false, style.end_cap)] {
        if kind == ShapeCap::None {
            continue;
        }
        let last = nodes.len() - 1;
        let (node, neighbour) = if start {
            (&nodes[0], &nodes[1])
        } else {
            (&nodes[last], &nodes[last - 1])
        };
        let tip = node.point;
        let handle = if start {
            node.handle_out
        } else {
            node.handle_in
        };
        let direction = handle
            .filter(|h| h.x.hypot(h.y) > 0.0)
            .unwrap_or_else(|| vector(tip, neighbour.point));
        let length = direction.x.hypot(direction.y);
        let (x, y) = if length > 0.0 {
            (direction.x / length, direction.y / length)
        } else {
            (if start { 1.0 } else { -1.0 }, 0.0)
        };
        let depth = if kind == ShapeCap::Bar {
            0.0
        } else {
            4.0 * width
        };
        let half = if kind == ShapeCap::Open {
            1.75 * width
        } else {
            2.0 * width
        };
        let wing = |side| ShapePoint {
            x: tip.x + depth * x - side * half * y,
            y: tip.y + depth * y + side * half * x,
        };
        let points = match kind {
            ShapeCap::Dot => vec![tip],
            ShapeCap::Bar => vec![wing(1.0), wing(-1.0)],
            _ => vec![wing(1.0), tip, wing(-1.0)],
        };
        let radius = match kind {
            ShapeCap::Dot => 1.5 * width,
            ShapeCap::Arrow => 0.0,
            _ => width / 2.0,
        };
        caps.push(EndCap {
            kind,
            points,
            radius,
        });
    }
    let trim = |cap| {
        if cap == ShapeCap::Arrow {
            arrow_trim(width)
        } else {
            0.0
        }
    };
    let start_trim = trim(style.start_cap);
    let end_trim = trim(style.end_cap);
    let shaft = if start_trim == 0.0 && end_trim == 0.0 {
        Some(geometry.clone())
    } else if let ShapeGeometry::Line { start, end } = geometry {
        let delta = vector(*start, *end);
        let length = delta.x.hypot(delta.y);
        (length > start_trim + end_trim).then(|| ShapeGeometry::Line {
            start: interpolate(*start, *end, start_trim / length),
            end: interpolate(*end, *start, end_trim / length),
        })
    } else {
        let mut nodes = nodes;
        trim_spline_start(&mut nodes, start_trim);
        reverse_nodes(&mut nodes);
        trim_spline_start(&mut nodes, end_trim);
        reverse_nodes(&mut nodes);
        (nodes.len() >= 2).then_some(ShapeGeometry::Spline {
            nodes,
            closed: false,
        })
    };
    (caps, shaft)
}

fn arrow_trim(width: f64) -> f64 {
    3.5 * width
}

fn vector(from: ShapePoint, to: ShapePoint) -> ShapePoint {
    ShapePoint {
        x: to.x - from.x,
        y: to.y - from.y,
    }
}

fn interpolate(a: ShapePoint, b: ShapePoint, t: f64) -> ShapePoint {
    let delta = vector(a, b);
    ShapePoint {
        x: a.x + delta.x * t,
        y: a.y + delta.y * t,
    }
}

fn reverse_nodes(nodes: &mut [goodtype_core::BezierNode]) {
    nodes.reverse();
    for node in nodes {
        std::mem::swap(&mut node.handle_in, &mut node.handle_out);
    }
}

fn trim_spline_start(nodes: &mut Vec<goodtype_core::BezierNode>, mut remaining: f64) {
    if remaining == 0.0 {
        return;
    }
    for i in 0..nodes.len().saturating_sub(1) {
        let from = &nodes[i];
        let to = &nodes[i + 1];
        let (a, d) = (from.point, to.point);
        let b = offset_point(a, from.handle_out);
        let c = offset_point(d, to.handle_in);
        let split = |t| {
            let ab = interpolate(a, b, t);
            let bc = interpolate(b, c, t);
            let cd = interpolate(c, d, t);
            let abc = interpolate(ab, bc, t);
            let bcd = interpolate(bc, cd, t);
            (interpolate(abc, bcd, t), bcd, cd)
        };
        let mut previous = a;
        for step in 1..=32 {
            let next = split(f64::from(step) / 32.0).0;
            let delta = vector(previous, next);
            let length = delta.x.hypot(delta.y);
            if remaining < length {
                let (point, bcd, cd) = split((f64::from(step - 1) + remaining / length) / 32.0);
                nodes[i + 1].handle_in = Some(vector(d, cd));
                nodes.splice(
                    ..=i,
                    [goodtype_core::BezierNode {
                        point,
                        handle_in: None,
                        handle_out: Some(vector(point, bcd)),
                    }],
                );
                return;
            }
            remaining -= length;
            previous = next;
        }
    }
    nodes.clear();
}

fn cap_element(cap: &EndCap, style: &ShapeStyle) -> String {
    let color = &style.stroke_color;
    let width = style.stroke_width_pt;
    let first = cap.points[0];
    if cap.kind == ShapeCap::Dot {
        return format!(
            r#"<circle cx="{}" cy="{}" r="{}" fill="{color}"/>"#,
            first.x, first.y, cap.radius
        );
    }
    let mut path = format!("M {} {}", first.x, first.y);
    for point in &cap.points[1..] {
        path.push_str(&format!(" L {} {}", point.x, point.y));
    }
    if cap.kind == ShapeCap::Arrow {
        format!(r#"<path d="{path} Z" fill="{color}"/>"#)
    } else {
        format!(
            r#"<path d="{path}" fill="none" stroke="{color}" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round"/>"#
        )
    }
}

fn shape_element(shape: &ExportShape) -> String {
    if shape.style.start_cap.is_none() && shape.style.end_cap.is_none() {
        return shape_shaft_element(shape, &shape.geometry, false);
    }
    let (caps, shaft) = shape_caps(&shape.geometry, &shape.style);
    let mut svg = format!(
        r#"<g transform="translate({} {}) rotate({}) scale({})" opacity="{}">"#,
        shape.x, shape.y, shape.rotation_degrees, shape.scale, shape.style.opacity
    );
    if let Some(shaft) = shaft {
        svg.push_str(&shape_shaft_element(shape, &shaft, true));
    }
    for cap in &caps {
        svg.push_str(&cap_element(cap, &shape.style));
    }
    svg.push_str("</g>");
    svg
}

fn shape_shaft_element(shape: &ExportShape, geometry: &ShapeGeometry, grouped: bool) -> String {
    let fill = shape.style.fill_color.as_deref().unwrap_or("none");
    let transform = format!(
        "translate({} {}) rotate({}) scale({})",
        shape.x, shape.y, shape.rotation_degrees, shape.scale
    );
    let dash = shape_dash_array(&shape.style)
        .map(|[dash, gap]| {
            let tidy = |value: f64| (value * 1000.0).round() / 1000.0;
            // A piece cut by the precise eraser continues its original's dashes (ADR 0037).
            let start_trim = if grouped && shape.style.start_cap == ShapeCap::Arrow {
                arrow_trim(shape.style.stroke_width_pt)
            } else {
                0.0
            };
            let offset = shape.style.pattern_offset_pt + start_trim;
            let offset = if offset > 0.0 {
                format!(r#" stroke-dashoffset="{}""#, tidy(offset))
            } else {
                String::new()
            };
            format!(
                r#" stroke-dasharray="{} {}"{offset}"#,
                tidy(dash),
                tidy(gap)
            )
        })
        .unwrap_or_default();
    let placement = if grouped {
        String::new()
    } else {
        format!(
            r#" opacity="{}" transform="{transform}""#,
            shape.style.opacity
        )
    };
    let common = format!(
        r#"stroke="{}" stroke-width="{}"{dash} stroke-linecap="round" stroke-linejoin="round"{placement}"#,
        shape.style.stroke_color, shape.style.stroke_width_pt,
    );
    match geometry {
        ShapeGeometry::Line { start, end } => format!(
            r#"<line x1="{}" y1="{}" x2="{}" y2="{}" fill="none" {common}/>"#,
            start.x, start.y, end.x, end.y,
        ),
        ShapeGeometry::Rectangle {
            width_pt,
            height_pt,
            corner_radius_pt,
        } => format!(
            r#"<rect width="{width_pt}" height="{height_pt}" rx="{corner_radius_pt}" fill="{fill}" {common}/>"#,
        ),
        ShapeGeometry::Ellipse {
            width_pt,
            height_pt,
        } => format!(
            r#"<ellipse cx="{}" cy="{}" rx="{}" ry="{}" fill="{fill}" {common}/>"#,
            width_pt / 2.0,
            height_pt / 2.0,
            width_pt / 2.0,
            height_pt / 2.0,
        ),
        ShapeGeometry::Spline { nodes, closed } => {
            let fill = if *closed { fill } else { "none" };
            format!(
                r#"<path d="{}" fill="{}" {common}/>"#,
                spline_path(nodes, *closed),
                fill,
            )
        }
    }
}

fn spline_path(nodes: &[goodtype_core::BezierNode], closed: bool) -> String {
    let Some(first) = nodes.first() else {
        return String::new();
    };
    let mut path = format!("M {} {}", first.point.x, first.point.y);
    for pair in nodes.windows(2) {
        append_curve(&mut path, &pair[0], &pair[1]);
    }
    if closed && nodes.len() > 2 {
        append_curve(&mut path, nodes.last().unwrap(), first);
        path.push_str(" Z");
    }
    path
}

fn append_curve(
    path: &mut String,
    from: &goodtype_core::BezierNode,
    to: &goodtype_core::BezierNode,
) {
    let control_one = offset_point(from.point, from.handle_out);
    let control_two = offset_point(to.point, to.handle_in);
    path.push_str(&format!(
        " C {} {} {} {} {} {}",
        control_one.x, control_one.y, control_two.x, control_two.y, to.point.x, to.point.y,
    ));
}

fn offset_point(point: ShapePoint, handle: Option<ShapePoint>) -> ShapePoint {
    handle.map_or(point, |offset| ShapePoint {
        x: point.x + offset.x,
        y: point.y + offset.y,
    })
}

fn transformed_point(point: ExportPoint, transform: ExportTransform) -> ExportPoint {
    let (x, y) = goodtype_core::Transform {
        translate_x: transform.translate_x,
        translate_y: transform.translate_y,
        scale_x: transform.scale_x,
        scale_y: transform.scale_y,
        rotation: transform.rotation_degrees,
    }
    .apply(point.x, point.y);
    // Placement moves a sample; how hard it was pressed does not change.
    ExportPoint {
        x,
        y,
        pressure: point.pressure,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn export_rejects_arrow_end_cap_on_rectangle() {
        let root = tempfile::tempdir().unwrap();
        let mut page = page();
        let geometry = ShapeGeometry::Rectangle {
            width_pt: 80.0,
            height_pt: 44.0,
            corner_radius_pt: 0.0,
        };
        let style = ShapeStyle {
            stroke_color: "#16212b".into(),
            stroke_width_pt: 1.6,
            fill_color: None,
            opacity: 1.0,
            pattern: StrokePattern::Solid,
            pattern_spacing: 1.0,
            pattern_offset_pt: 0.0,
            start_cap: ShapeCap::None,
            end_cap: ShapeCap::Arrow,
        };
        let reason = style.validate_for(&geometry).unwrap_err();
        page.shapes.push(ExportShape {
            geometry,
            style,
            x: 40.0,
            y: 50.0,
            rotation_degrees: 0.0,
            scale: 1.0,
            z_index: 0,
            order: 0,
        });

        assert!(matches!(
            export_pages(root.path(), "page.pdf", &[page], false),
            Err(ExportError::InvalidPage(message)) if message == reason
        ));
    }

    #[test]
    fn exports_solid_caps_and_trimmed_shafts_from_shared_fixture() {
        let fixtures: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../../../fixtures/shape-end-caps.json")).unwrap();
        for fixture in fixtures {
            let geometry = serde_json::from_value(fixture["geometry"].clone()).unwrap();
            let style = serde_json::from_value(fixture["style"].clone()).unwrap();
            let (caps, shaft) = shape_caps(&geometry, &style);
            let expected = fixture["caps"].as_array().unwrap();
            assert_eq!(caps.len(), expected.len());
            for (actual, expected) in caps.iter().zip(expected) {
                assert_eq!(serde_json::to_value(actual.kind).unwrap(), expected["kind"]);
                assert!((actual.radius - expected["radius"].as_f64().unwrap()).abs() < 1e-9);
                let points: Vec<ShapePoint> =
                    serde_json::from_value(expected["points"].clone()).unwrap();
                assert_eq!(actual.points.len(), points.len());
                for (actual, expected) in actual.points.iter().zip(points) {
                    assert!((actual.x - expected.x).hypot(actual.y - expected.y) < 1e-9);
                }
                assert!(!cap_element(actual, &style).contains("dash"));
            }
            let expected: ShapeGeometry = serde_json::from_value(fixture["shaft"].clone()).unwrap();
            let near = |actual: ShapePoint, expected: ShapePoint| {
                assert!((actual.x - expected.x).hypot(actual.y - expected.y) < 1e-9);
            };
            match (shaft.unwrap(), expected) {
                (ShapeGeometry::Line { start, end }, ShapeGeometry::Line { start: a, end: b }) => {
                    near(start, a);
                    near(end, b);
                }
                (
                    ShapeGeometry::Spline { nodes, .. },
                    ShapeGeometry::Spline {
                        nodes: expected, ..
                    },
                ) => {
                    assert_eq!(nodes.len(), expected.len());
                    for (actual, expected) in nodes.iter().zip(expected) {
                        near(actual.point, expected.point);
                        near(
                            offset_point(actual.point, actual.handle_in),
                            offset_point(expected.point, expected.handle_in),
                        );
                        near(
                            offset_point(actual.point, actual.handle_out),
                            offset_point(expected.point, expected.handle_out),
                        );
                    }
                }
                _ => panic!("shaft geometry changed kind"),
            }
        }
    }

    fn page() -> ExportPage {
        ExportPage {
            calculation: None,
            width_pt: 595.0,
            height_pt: 842.0,
            shared_style: None,
            background: PageBackground::Plain {
                color: "#ffffff".to_owned(),
            },
            page_text_baseline_grid: true,
            page_typst: None,
            blocks: vec![ExportTypstBlock {
                x: 72.0,
                y: 96.0,
                layout_width_pt: 240.0,
                scale: 1.25,
                rotation_degrees: 0.0,
                z_index: 2,
                order: 0,
                source: include_str!("../../../fixtures/pdf/phase0b/block.typ").to_owned(),
            }],
            strokes: vec![ExportStroke {
                tool: StrokeTool::Pen,
                z_index: 3,
                color: "#111111".to_owned(),
                width_pt: 2.0,
                pattern: StrokePattern::Solid,
                pattern_spacing: 1.0,
                pressure: false,
                taper: 0.0,
                opacity: 1.0,
                trim: None,
                points: vec![
                    ExportPoint {
                        x: 10.0,
                        y: 20.0,
                        pressure: 1.0,
                    },
                    ExportPoint {
                        x: 20.0,
                        y: 30.0,
                        pressure: 1.0,
                    },
                ],
                transform: ExportTransform {
                    translate_x: 2.0,
                    translate_y: 3.0,
                    scale_x: 2.0,
                    scale_y: 2.0,
                    rotation_degrees: 0.0,
                },
            }],
            shapes: vec![],
            images: vec![],
        }
    }

    #[test]
    fn helper_png_limits_clamp_and_crop_before_allocation() {
        let root = tempfile::tempdir().unwrap();
        let mut p = page();
        let files = crate::GrantedFiles::new();
        for scale in [f64::NAN, f64::INFINITY, 0.0, -1.0, 4.1] {
            assert!(render_bounds(&p, None, Some(scale)).is_err());
        }
        assert!(render_bounds(&p, None, Some(4.0)).is_err());
        assert!(
            render_bounds(
                &p,
                Some(RenderCrop {
                    x: 0.0,
                    y: 0.0,
                    width: f64::NAN,
                    height: 1.0
                }),
                None
            )
            .is_err()
        );
        p.width_pt = 2001.0;
        p.height_pt = 2000.0;
        assert!(render_bounds(&p, None, Some(1.0)).is_err());
        p.width_pt = 100_000.0;
        p.height_pt = 100_000.0;
        let r = render_page_png_granted(
            root.path(),
            &p,
            &files,
            Some(RenderCrop {
                x: -5.0,
                y: -5.0,
                width: 15.0,
                height: 15.0,
            }),
            None,
        )
        .unwrap();
        assert_eq!(
            (r.width_px, r.height_px, r.origin_pt, r.scale),
            (20, 20, (0.0, 0.0), 2.0)
        );
    }

    #[test]
    fn helper_page_text_grants_and_removed_header_spans() {
        let root = tempfile::tempdir().unwrap();
        let p = page();
        let source = "#import \"/styles/a.typ\": preset\n#show: preset.with(rhythm: goodtype_rhythm)\n\n\u{e4} #unknown_name";
        let request = crate::CompileRequest {
            source: source.into(),
            width_pt: 300.0,
            generation: 1,
            allow_remote_packages: false,
        };
        let mut files = crate::GrantedFiles::new();
        assert!(
            crate::compile_page_text_granted(root.path(), &p, &request, &files)
                .unwrap_err()
                .contains("not shared: /styles/a.typ")
        );
        for template in [
            "#set text(fill: blue)",
            "#let preset(body, rhythm: 16pt) = body",
        ] {
            files.insert("/styles/a.typ".into(), template.as_bytes().to_vec());
            let r = crate::compile_page_text_granted(root.path(), &p, &request, &files).unwrap();
            let d = r
                .diagnostics
                .iter()
                .find(|d| d.message.contains("unknown_name"))
                .unwrap();
            assert_eq!((d.line, d.column), (Some(4), Some(4)));
            assert_eq!(d.snippet.as_deref(), Some("unknown_name"));
        }
    }

    #[test]
    fn helper_pdf_with_unpainted_paper_keeps_black_text_visible() {
        let root = tempfile::tempdir().unwrap();
        let document = crate::embedded::export_document(
            root.path(), "source.typ",
            "#set page(width: 200pt, height: 150pt, margin: 10pt, fill: none)\n#set text(fill: black)\nAircraft task: V = 250 kts\n$ S = 596 m^2 $".into(),
            vec![], false, Some(&crate::GrantedFiles::new()),
        ).unwrap();
        let pdf = typst_pdf::pdf(&document, &Default::default()).unwrap();
        let mut p = page();
        p.width_pt = 200.;
        p.height_pt = 150.;
        p.blocks.clear();
        p.strokes.clear();
        p.background = PageBackground::Pdf {
            source_path: "references/task.pdf".into(),
            page: 1,
        };
        let files = crate::GrantedFiles::from([("/references/task.pdf".into(), pdf)]);
        for crop in [
            None,
            Some(RenderCrop {
                x: 5.,
                y: 5.,
                width: 180.,
                height: 70.,
            }),
        ] {
            let rendered =
                render_page_png_granted(root.path(), &p, &files, crop, Some(1.)).unwrap();
            let pix = resvg::tiny_skia::Pixmap::decode_png(&rendered.png).unwrap();
            assert_eq!(&pix.data()[0..4], &[255, 255, 255, 255]);
            assert!(pix.data().chunks_exact(4).all(|p| p[3] == 255));
            assert!(
                pix.data()
                    .chunks_exact(4)
                    .any(|p| p[0] < 80 && p[1] < 80 && p[2] < 80)
            );
        }
    }

    #[test]
    fn helper_png_pdf_background_is_rasterized() {
        let root = tempfile::tempdir().unwrap();
        let mut p = page();
        p.blocks.clear();
        p.strokes.clear();
        p.background = PageBackground::Plain {
            color: "#ff0000".into(),
        };
        let pdf = render_page_pdf(root.path(), &p).unwrap();
        p.background = PageBackground::Pdf {
            source_path: "references/bg.pdf".into(),
            page: 1,
        };
        let mut files = crate::GrantedFiles::new();
        assert!(
            render_page_png_granted(root.path(), &p, &files, None, None)
                .unwrap_err()
                .to_string()
                .contains("not shared: /references/bg.pdf")
        );
        files.insert("/references/bg.pdf".into(), pdf);
        let (source, overlay) =
            compose(root.path(), std::slice::from_ref(&p), Some(&files)).unwrap();
        let document = crate::embedded::export_document(
            root.path(),
            "page.typ",
            source,
            overlay,
            false,
            Some(&files),
        )
        .unwrap();
        let direct = typst_render::render(&document.pages()[0], &Default::default());
        assert_eq!(&direct.data()[0..4], &[255, 0, 0, 255]);
        let r = render_page_png_granted(root.path(), &p, &files, None, None).unwrap();
        let pix = resvg::tiny_skia::Pixmap::decode_png(&r.png).unwrap();
        assert_eq!(&pix.data()[0..4], &[255, 0, 0, 255]);
    }

    #[test]
    fn helper_pdf_material_transform_crop_evidence() {
        let root = tempfile::tempdir().unwrap();
        let mut p = page();
        p.blocks.clear();
        p.strokes.clear();
        p.width_pt = 200.;
        p.height_pt = 100.;
        p.background = PageBackground::Plain {
            color: "#ff0000".into(),
        };
        let pdf = render_page_pdf(root.path(), &p).unwrap();
        p.width_pt = 400.;
        p.height_pt = 300.;
        p.background = PageBackground::Pdf {
            source_path: "references/bg.pdf".into(),
            page: 1,
        };
        p.blocks.push(ExportTypstBlock {
            x: 130.,
            y: 80.,
            layout_width_pt: 200.,
            scale: 0.6,
            rotation_degrees: 30.,
            z_index: 1,
            order: 0,
            source: "#image(\"/references/material.pdf\", page: 1, width: 200pt, height: 100pt)"
                .into(),
        });
        let mut material = p.clone();
        material.background = PageBackground::Plain {
            color: "#0000ff".into(),
        };
        material.blocks.clear();
        let blue = render_page_pdf(root.path(), &material).unwrap();
        let files = crate::GrantedFiles::from([
            ("/references/bg.pdf".into(), pdf),
            ("/references/material.pdf".into(), blue),
        ]);
        let image = render_page_png_granted(
            root.path(),
            &p,
            &files,
            Some(RenderCrop {
                x: 60.,
                y: 40.,
                width: 280.,
                height: 200.,
            }),
            Some(2.),
        )
        .unwrap();
        let pix = resvg::tiny_skia::Pixmap::decode_png(&image.png).unwrap();
        assert_eq!((pix.width(), pix.height()), (560, 400));
        assert_eq!(&pix.data()[0..4], &[255, 0, 0, 255]);
        assert!(pix.data().chunks_exact(4).any(|p| p == [0, 0, 255, 255]));
        let evidence = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/step5/w1-r");
        fs::create_dir_all(&evidence).unwrap();
        fs::write(evidence.join("rotated-material-crop.png"), image.png).unwrap();
    }

    #[test]
    fn helper_png_matches_svg_mixed_fixture() {
        let root = tempfile::tempdir().unwrap();
        let mut p = page();
        p.page_typst = Some("= Page text\nHello".into());
        p.shapes.push(ExportShape {
            x: 360.0,
            y: 310.0,
            scale: 1.0,
            rotation_degrees: 0.0,
            z_index: 5,
            order: 2,
            geometry: ShapeGeometry::Rectangle {
                width_pt: 60.0,
                height_pt: 40.0,
                corner_radius_pt: 4.0,
            },
            style: ShapeStyle {
                stroke_color: "#16212b".into(),
                stroke_width_pt: 2.0,
                fill_color: Some("#4c8df0".into()),
                opacity: 1.0,
                pattern: StrokePattern::Solid,
                pattern_spacing: 1.0,
                pattern_offset_pt: 0.0,
                start_cap: Default::default(),
                end_cap: Default::default(),
            },
        });
        p.images.push(ExportImage {
            relative_path: "assets/a.svg".into(),
            x: 350.0,
            y: 200.0,
            width_pt: 80.0,
            height_pt: 80.0,
            scale: 1.0,
            rotation_degrees: 0.0,
            z_index: 4,
            order: 1,
        });
        let files=crate::GrantedFiles::from([("/assets/a.svg".into(),br#"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="80"><rect width="80" height="80" fill="red"/></svg>"#.to_vec())]);
        let start = std::time::Instant::now();
        let r = render_page_png_granted(root.path(), &p, &files, None, None).unwrap();
        eprintln!(
            "A4 scale 2: {:?}, {} PNG bytes, {} RGBA bytes",
            start.elapsed(),
            r.png.len(),
            r.width_px as usize * r.height_px as usize * 4
        );
        let (source, overlay) =
            compose(root.path(), std::slice::from_ref(&p), Some(&files)).unwrap();
        let doc = crate::embedded::export_document(
            root.path(),
            "page.typ",
            source,
            overlay,
            false,
            Some(&files),
        )
        .unwrap();
        let direct = typst_render::render(&doc.pages()[0], &Default::default());
        let svg = typst_svg::svg(&doc.pages()[0], &typst_svg::SvgOptions::default());
        let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).unwrap();
        let mut reference = resvg::tiny_skia::Pixmap::new(r.width_px, r.height_px).unwrap();
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::from_scale(
                r.width_px as f32 / tree.size().width(),
                r.height_px as f32 / tree.size().height(),
            ),
            &mut reference.as_mut(),
        );
        let png = resvg::tiny_skia::Pixmap::decode_png(&r.png).unwrap();
        let differing = png
            .data()
            .chunks_exact(4)
            .zip(reference.data().chunks_exact(4))
            .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 2))
            .count();
        let fraction = differing as f64 / (r.width_px as f64 * r.height_px as f64);
        assert!(fraction <= 0.005, "{differing} pixels differ: {fraction}");
        let direct_diff = direct
            .data()
            .chunks_exact(4)
            .zip(reference.data().chunks_exact(4))
            .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 2))
            .count();
        assert!(
            direct_diff as f64 / (r.width_px as f64 * r.height_px as f64) <= 0.005,
            "direct renderer differs at {direct_diff} pixels"
        );
        let crop_start = std::time::Instant::now();
        let crop = render_page_png_granted(
            root.path(),
            &p,
            &files,
            Some(RenderCrop {
                x: 340.0,
                y: 190.0,
                width: 100.0,
                height: 100.0,
            }),
            None,
        )
        .unwrap();
        eprintln!(
            "A4 100pt crop scale 2: {:?}, {} PNG bytes, {} RGBA bytes",
            crop_start.elapsed(),
            crop.png.len(),
            crop.width_px as usize * crop.height_px as usize * 4
        );
        let cropped = resvg::tiny_skia::Pixmap::decode_png(&crop.png).unwrap();
        for y in 0..crop.height_px as usize {
            let start = ((y + 380) * r.width_px as usize + 680) * 4;
            assert_eq!(
                &cropped.data()[y * 800..(y + 1) * 800],
                &png.data()[start..start + 800]
            );
        }
    }

    #[test]
    fn cover_renders_mixed_content_without_writing_an_export() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("assets")).unwrap();
        fs::create_dir(root.path().join("references")).unwrap();
        fs::write(root.path().join("assets/diagram.svg"),
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="80"><rect width="80" height="80" fill="#e5645e"/></svg>"##).unwrap();
        let mut background = page();
        background.blocks[0].source = "= PDF background".to_owned();
        background.blocks[0].y = 500.0;
        background.strokes.clear();
        background.background = PageBackground::Plain {
            color: "#fff9ef".to_owned(),
        };
        let source = render_page_pdf(root.path(), &background).unwrap();
        fs::write(root.path().join("references/background.pdf"), source).unwrap();
        let mut mixed = page();
        mixed.background = PageBackground::Pdf {
            source_path: "references/background.pdf".to_owned(),
            page: 1,
        };
        mixed.page_typst = Some("= Page text\n\nFirst-page preview".to_owned());
        mixed.blocks[0].source = "= Movable Typst\n\n$ F = m a $".to_owned();
        mixed.blocks[0].y = 160.0;
        mixed.images.push(ExportImage {
            relative_path: "assets/diagram.svg".to_owned(),
            x: 350.0,
            y: 200.0,
            width_pt: 80.0,
            height_pt: 80.0,
            scale: 1.0,
            rotation_degrees: 0.0,
            z_index: 4,
            order: 1,
        });
        mixed.shapes.push(ExportShape {
            x: 360.0,
            y: 310.0,
            scale: 1.0,
            rotation_degrees: 0.0,
            z_index: 5,
            order: 2,
            geometry: ShapeGeometry::Rectangle {
                width_pt: 60.0,
                height_pt: 40.0,
                corner_radius_pt: 4.0,
            },
            style: ShapeStyle {
                stroke_color: "#16212b".to_owned(),
                stroke_width_pt: 2.0,
                fill_color: Some("#4c8df0".to_owned()),
                opacity: 1.0,
                pattern: StrokePattern::Solid,
                pattern_spacing: 1.0,
                pattern_offset_pt: 0.0,
                start_cap: Default::default(),
                end_cap: Default::default(),
            },
        });
        let bytes = render_page_pdf(root.path(), &mixed).unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
        assert!(!root.path().join("exports").exists());
        if let Some(path) = std::env::var_os("GOODTYPE_COVER_EVIDENCE") {
            fs::write(path, &bytes).unwrap();
        }
        mixed.images[0].relative_path = "../outside.svg".to_owned();
        assert!(render_page_pdf(root.path(), &mixed).is_err());
    }

    #[test]
    fn generates_native_blocks_and_vector_ink() {
        let mut page = page();
        page.blocks[0].rotation_degrees = 15.0;
        page.images.push(ExportImage {
            relative_path: "assets/underlay.svg".to_owned(),
            x: 10.0,
            y: 10.0,
            width_pt: 20.0,
            height_pt: 20.0,
            scale: 1.0,
            rotation_degrees: -5.0,
            z_index: 1,
            order: 1,
        });
        let source = generated_typst_source(&page, 0);
        let ink = ink_svg(&page);

        assert!(source.contains("#include \"block-0-0.typ\""));
        assert!(source.contains("#scale(x: 125%"));
        assert!(source.contains("#rotate(15deg, origin: top + left)"));
        assert!(
            source.find("underlay.svg").unwrap() < source.find("block-0-0.typ").unwrap(),
            "lower z-index must be emitted first: {source}"
        );
        assert!(source.contains("#image(\"ink-0-0.svg\""));
        // Ink exports as a filled silhouette, not a stroked centreline. The centre
        // line runs (22,43)→(42,63) after the transform, at width 4, so the outline sits half a
        // width either side of it along the normal.
        assert!(
            ink.contains(r#"M 20.586 44.414 L 40.586 64.414 L 43.414 61.586 L 23.414 41.586 Z"#),
            "{ink}"
        );
        assert!(ink.contains(r##"fill="#111111""##), "{ink}");
        // A constant stroke width is exactly what cannot express pressure; it must be gone.
        assert!(!ink.contains("stroke-width"), "{ink}");
    }

    #[test]
    fn interleaves_ink_and_objects_by_one_visual_order() {
        let mut page = page();
        page.strokes[0].z_index = 1;
        let below = generated_typst_source(&page, 0);
        assert!(
            below.find("ink-0-0.svg").unwrap() < below.find("block-0-0.typ").unwrap(),
            "lower ink must be emitted before the block: {below}"
        );

        page.strokes[0].z_index = 3;
        let above = generated_typst_source(&page, 0);
        assert!(
            above.find("block-0-0.typ").unwrap() < above.find("ink-0-0.svg").unwrap(),
            "higher ink must be emitted after the block: {above}"
        );
    }

    #[test]
    fn rounds_saved_pen_ink_without_rounding_highlighter_bands() {
        let mut page = page();
        page.strokes[0].opacity = 0.6;
        let pen = ink_svg(&page);
        assert_eq!(pen.matches("M ").count(), 3);
        assert_eq!(
            pen.matches("<path ").count(),
            1,
            "joins must share one fill"
        );
        assert!(pen.contains("fill-opacity=\"0.6\""));
        page.strokes[0].tool = StrokeTool::Highlighter;
        assert_eq!(ink_svg(&page).matches("M ").count(), 1);
    }

    #[test]
    fn saved_behind_ink_is_emitted_below_page_text_and_pen_ink() {
        let mut page = page();
        page.page_typst = Some("Visible text".to_owned());
        let mut sweep = page.strokes[0].clone();
        sweep.z_index = -1;
        sweep.opacity = 0.6;
        page.strokes.insert(0, sweep);
        let source = generated_typst_source(&page, 0);
        let behind = source.find("ink-0-0.svg").unwrap();
        let text = source.find("page-text-0.typ").unwrap();
        let above = source.find("ink-0-1.svg").unwrap();
        assert!(behind < text && text < above, "{source}");
        assert!(text < source.find("block-0-0.typ").unwrap(), "{source}");
        assert_eq!(ink_strata(&page).len(), 2);
    }

    #[test]
    fn exports_editable_shapes_as_vector_overlays() {
        let mut page = page();
        page.shapes.push(ExportShape {
            x: 40.0,
            y: 50.0,
            rotation_degrees: 12.0,
            scale: 1.25,
            z_index: 4,
            order: 2,
            geometry: ShapeGeometry::Rectangle {
                width_pt: 80.0,
                height_pt: 44.0,
                corner_radius_pt: 4.0,
            },
            style: ShapeStyle {
                stroke_color: "#16212b".to_owned(),
                stroke_width_pt: 1.6,
                fill_color: Some("#16212b24".to_owned()),
                opacity: 1.0,
                pattern: StrokePattern::Solid,
                pattern_spacing: 1.0,
                pattern_offset_pt: 0.0,
                start_cap: Default::default(),
                end_cap: Default::default(),
            },
        });

        let source = generated_typst_source(&page, 0);
        let svg = shape_svg(&page, &[&page.shapes[0]]);
        assert!(source.contains("#image(\"shape-0-0.svg\""), "{source}");
        assert!(
            svg.contains(r#"<rect width="80" height="44" rx="4""#),
            "{svg}"
        );
        assert!(svg.contains(r##"fill="#16212b24""##), "{svg}");
        assert!(!svg.contains("stroke-dasharray"), "{svg}");
        let patterned = |pattern| {
            let mut shape = page.shapes[0].clone();
            shape.style.pattern = pattern;
            shape_svg(&page, &[&shape])
        };
        // At 1.6pt: dashes of max(6.4, 6) - 1.6 and gaps of max(4, 3.5) + 1.6, as on screen.
        let dashed = patterned(StrokePattern::Dashed);
        assert!(dashed.contains(r#"stroke-dasharray="4.8 5.6""#), "{dashed}");
        assert!(!dashed.contains("stroke-dashoffset"), "{dashed}");
        let mut piece = page.shapes[0].clone();
        piece.style.pattern = StrokePattern::Dashed;
        piece.style.pattern_offset_pt = 12.5;
        let continued = shape_svg(&page, &[&piece]);
        assert!(
            continued.contains(r#"stroke-dasharray="4.8 5.6" stroke-dashoffset="12.5""#),
            "{continued}"
        );
        let dotted = patterned(StrokePattern::Dotted);
        assert!(
            dotted.contains(r#"stroke-dasharray="0.01 4.4""#),
            "{dotted}"
        );
        assert!(
            svg.contains(r#"translate(40 50) rotate(12) scale(1.25)"#),
            "{svg}"
        );
    }

    /// Neighbouring shapes share one overlay; a block layered between two of them splits the run,
    /// so what comes out of the PDF is stacked the way the page is.
    #[test]
    fn shapes_share_an_overlay_until_something_is_layered_between_them() {
        let rectangle = |z_index: i32, order: usize| ExportShape {
            x: 10.0,
            y: 10.0,
            rotation_degrees: 0.0,
            scale: 1.0,
            z_index,
            order,
            geometry: ShapeGeometry::Rectangle {
                width_pt: 20.0,
                height_pt: 10.0,
                corner_radius_pt: 0.0,
            },
            style: ShapeStyle {
                stroke_color: "#16212b".to_owned(),
                stroke_width_pt: 1.0,
                fill_color: None,
                opacity: 1.0,
                pattern: StrokePattern::Solid,
                pattern_spacing: 1.0,
                pattern_offset_pt: 0.0,
                start_cap: Default::default(),
                end_cap: Default::default(),
            },
        };

        let mut page = page();
        page.blocks.clear();
        page.strokes.clear();
        page.shapes = vec![rectangle(1, 0), rectangle(2, 1), rectangle(3, 2)];
        let strata = shape_strata(&page);
        assert_eq!(strata.len(), 1, "nothing sits between them");
        assert_eq!(strata[0].shapes.len(), 3);
        assert_eq!(
            shape_svg(&page, &strata[0].shapes).matches("<rect").count(),
            3
        );

        page.images.push(ExportImage {
            relative_path: "assets/image.png".to_owned(),
            x: 0.0,
            y: 0.0,
            width_pt: 10.0,
            height_pt: 10.0,
            scale: 1.0,
            rotation_degrees: 0.0,
            z_index: 2,
            order: 9,
        });
        let split = shape_strata(&page);
        assert_eq!(split.len(), 2, "the image divides the run");
        // An equal z-index puts the shape after the object, matching how ink is stratified and
        // how the screen stacks them, so the image lands under the two shapes that share its z.
        assert_eq!(split[0].shapes.len(), 1);
        assert_eq!(split[1].shapes.len(), 2);
    }

    #[test]
    fn page_text_is_fixed_below_objects_and_uses_paper_rhythm() {
        use goodtype_core::template::{Area, PageTemplate, TemplateElement};

        let mut page = page();
        page.page_typst = Some("= Page heading\n\nBody".to_owned());
        page.background = PageBackground::Template {
            template: PageTemplate {
                id: "ruled".to_owned(),
                name: "Ruled".to_owned(),
                background_color: "#ffffff".to_owned(),
                elements: vec![TemplateElement::HorizontalLines {
                    area: Area {
                        top_pt: 36.0,
                        right_pt: 36.0,
                        bottom_pt: 36.0,
                        left_pt: 36.0,
                    },
                    spacing_pt: 24.0,
                    color: "#dddddd".to_owned(),
                    weight_pt: 0.5,
                }],
            },
        };

        let source = generated_typst_source(&page, 0);
        assert!(source.contains("#include \"page-text-0.typ\""), "{source}");
        assert!(
            source.find("page-text-0.typ").unwrap() < source.find("block-0-0.typ").unwrap(),
            "page text must stay below movable objects: {source}"
        );
        let layout = page_text_layout(&page);
        assert_eq!((layout.x, layout.y, layout.width), (38.0, 24.0, 497.0));
        let snapped = page_text_source(&page, "Body");
        assert!(snapped.contains("leading: 13pt"));
        assert!(snapped.contains("#show heading: goodtype_snap_block"));
        assert!(snapped.contains("align(bottom, it)"));
        page.page_text_baseline_grid = false;
        assert!(!page_text_source(&page, "Body").contains("goodtype_snap_block"));
    }

    #[test]
    fn page_text_heading_and_math_leave_the_flow_on_a_whole_row() {
        let root = tempfile::tempdir().unwrap();
        let page = page();
        let compile_height = |source| {
            let result = crate::compile_block(
                root.path(),
                &crate::CompileRequest {
                    source: page_text_source(&page, source),
                    width_pt: 523.0,
                    generation: 1,
                    allow_remote_packages: false,
                },
            )
            .unwrap();
            assert!(result.svg.is_some(), "{:?}", result.diagnostics);
            result.height_pt.unwrap()
        };
        let prose = compile_height("Body\n\nAfter\n\nEnd");
        let blocks = compile_height("Body\n\n= Heading\n\nAfter\n\n$ x^2 + y^2 = z^2 $\n\nEnd");
        let added_rows = (blocks - prose) / 16.0;
        assert!(
            (added_rows - added_rows.round()).abs() < 0.001,
            "blocks added {added_rows} rows"
        );
    }

    #[test]
    fn preamble_and_function_templates_share_preview_export_and_cover_source() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("styles")).unwrap();
        let mut page = page();
        page.blocks.clear();
        page.strokes.clear();
        let canonical = "#import \"/styles/a.typ\": preset\n#show: preset.with(rhythm: goodtype_rhythm)\n\n#import \"/styles/a.typ\": custom\n#custom[Hello]";
        page.page_typst = Some(canonical.to_owned());
        for template in [
            "#let custom(body) = strong(body)\n#set text(fill: blue)",
            "#set page(paper: \"a4\", header: [Document header])\n#let custom(body) = strong(body)",
            "#let custom(body) = strong(body)\n#let preset(body, rhythm: 16pt) = body",
        ] {
            std::fs::write(root.path().join("styles/a.typ"), template).unwrap();
            for grid in [true, false] {
                page.page_text_baseline_grid = grid;
                let prepared = prepared_page_text(root.path(), &page, canonical).unwrap();
                let preview = crate::compile_block(
                    root.path(),
                    &crate::CompileRequest {
                        source: prepared,
                        width_pt: page_text_layout(&page).width,
                        generation: 1,
                        allow_remote_packages: false,
                    },
                )
                .unwrap();
                assert!(preview.svg.is_some(), "{:?}", preview.diagnostics);
                assert!(
                    render_page_pdf(root.path(), &page)
                        .unwrap()
                        .starts_with(b"%PDF-")
                );
                assert!(
                    export_pages(
                        root.path(),
                        "template-check.pdf",
                        std::slice::from_ref(&page),
                        false
                    )
                    .is_ok()
                );
            }
        }
        assert!(!root.path().join("page-text-0.typ").exists());
    }

    /// A template is paper, so it has to be under the ink and reach the page edge — and it has
    /// to be the *same* paper the screen drew, which is what the shared fixture guarantees.
    #[test]
    fn a_template_exports_as_paper_under_the_ink() {
        use goodtype_core::template::{Area, PageTemplate, TemplateElement};

        let mut page = page();
        page.background = PageBackground::Template {
            template: PageTemplate {
                id: "ruled".to_owned(),
                name: "Ruled".to_owned(),
                background_color: "#FCFCFA".to_owned(),
                elements: vec![TemplateElement::HorizontalLines {
                    area: Area {
                        top_pt: 36.0,
                        right_pt: 36.0,
                        bottom_pt: 36.0,
                        left_pt: 36.0,
                    },
                    spacing_pt: 24.0,
                    color: "#D4DAE0".to_owned(),
                    weight_pt: 0.5,
                }],
            },
        };

        let source = generated_typst_source(&page, 0);
        // The paper colour is the page fill, so it reaches the edge without a shape to size.
        assert!(source.contains(r##"fill: rgb("#FCFCFA")"##), "{source}");
        let paper = source.find("paper-0.svg").expect("paper placed");
        let ink = source.find("ink-0-0.svg").expect("ink placed");
        assert!(paper < ink, "paper must be placed before the ink: {source}");

        // 842pt tall, 36pt margins, 24pt ruling: 32 whole steps span 768pt of the 770pt
        // available, so the leftover 2pt is split — 1pt above the first line and 1pt below the
        // last, rather than the whole remainder piling up against the bottom margin.
        let svg = template_svg(&page).expect("a template renders");
        assert!(
            svg.contains(r##"<line x1="36" y1="37" x2="559" y2="37" stroke="#D4DAE0""##),
            "{svg}"
        );
        assert!(svg.contains(r#"y1="805""#), "{svg}");
        // Ruling stops inside the margin rather than running off the page.
        assert!(!svg.contains(r#"y1="829""#), "{svg}");

        // Plain paper does not pay for an SVG it would not draw.
        let mut plain = super::tests::page();
        plain.background = PageBackground::Plain {
            color: "#ffffff".to_owned(),
        };
        assert!(template_svg(&plain).is_none());
    }

    #[test]
    fn a_pdf_background_exports_before_the_ink() {
        let mut page = page();
        page.background = PageBackground::Pdf {
            source_path: "references/lecture.pdf".to_owned(),
            page: 3,
        };

        let source = generated_typst_source(&page, 0);
        let pdf = source
            .find(r#"#image("/references/lecture.pdf", page: 3"#)
            .expect("PDF background placed");
        let ink = source.find("ink-0-0.svg").expect("ink placed");
        assert!(pdf < ink, "PDF background must be under the ink: {source}");
    }

    /// Pressure has to survive into the exported geometry — it used to be visible on screen and
    /// flat in the PDF, because a stroked centreline cannot vary its width.
    #[test]
    fn export_geometry_varies_with_pressure() {
        let mut page = page();
        page.strokes[0].pressure = true;
        page.strokes[0].transform = ExportTransform {
            translate_x: 0.0,
            translate_y: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            rotation_degrees: 0.0,
        };
        page.strokes[0].points = vec![
            ExportPoint {
                x: 0.0,
                y: 0.0,
                pressure: 0.0,
            },
            ExportPoint {
                x: 10.0,
                y: 0.0,
                pressure: 1.0,
            },
        ];
        page.strokes[0].width_pt = 4.0;

        let ink = ink_svg(&page);
        // Light end is a quarter width (±0.5), full end is the whole width (±2).
        assert!(ink.contains("M 0 0.5 L 10 2 L 10 -2 L 0 -0.5 Z"), "{ink}");
    }

    /// A highlighter is translucent on screen; without this it came out solid in the PDF, hiding
    /// whatever it was drawn over. One filled shape per stroke is what makes an even alpha safe.
    #[test]
    fn export_keeps_translucent_ink_translucent() {
        let mut page = page();
        page.strokes[0].opacity = 0.6;
        assert!(ink_svg(&page).contains(r#"fill-opacity="0.6""#), "{page:?}");

        page.strokes[0].opacity = 1.0;
        assert!(ink_svg(&page).contains(r#"fill-opacity="1""#));
    }

    #[test]
    fn export_keeps_dashed_and_dotted_ink_as_filled_geometry() {
        let mut page = page();
        page.strokes[0].transform = ExportTransform {
            translate_x: 0.0,
            translate_y: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            rotation_degrees: 0.0,
        };
        page.strokes[0].points = vec![
            ExportPoint {
                x: 0.0,
                y: 0.0,
                pressure: 1.0,
            },
            ExportPoint {
                x: 40.0,
                y: 0.0,
                pressure: 1.0,
            },
        ];

        page.strokes[0].pattern = StrokePattern::Dashed;
        let dashed = ink_svg(&page);
        assert!(dashed.matches("M ").count() > 3, "{dashed}");
        assert!(!dashed.contains("stroke-width"), "{dashed}");

        page.strokes[0].pattern = StrokePattern::Dotted;
        let dotted = ink_svg(&page);
        assert!(dotted.matches("M ").count() > 3, "{dotted}");
        assert!(!dotted.contains("stroke-width"), "{dotted}");
    }

    #[test]
    fn rejects_unsafe_names_paths_and_numbers() {
        for name in [
            "../page.pdf",
            "folder/page.pdf",
            "page.PDF",
            ".pdf",
            "con.pdf",
        ] {
            assert!(matches!(
                validate_output_name(name),
                Err(ExportError::InvalidOutputName(_))
            ));
        }

        let root = tempfile::tempdir().unwrap();
        for path in ["../image.png", "/image.png", r"assets\image.png"] {
            assert!(matches!(
                validate_relative_image(root.path(), path, None),
                Err(ExportError::InvalidImagePath(_))
            ));
        }

        let mut invalid = page();
        invalid.width_pt = f64::NAN;
        assert!(matches!(
            validate_page(root.path(), &invalid, None),
            Err(ExportError::InvalidPage(_))
        ));
    }

    #[test]
    fn compiler_embeds_a_pdf_page_beneath_goodtype_content() {
        let root = tempfile::tempdir().unwrap();
        let source_page = page();
        let source = export_pages(
            root.path(),
            "source.pdf",
            std::slice::from_ref(&source_page),
            false,
        )
        .unwrap();
        fs::create_dir(root.path().join("references")).unwrap();
        fs::copy(
            source.output_path,
            root.path().join("references/lecture.pdf"),
        )
        .unwrap();

        let mut annotated = page();
        annotated.background = PageBackground::Pdf {
            source_path: "references/lecture.pdf".to_owned(),
            page: 1,
        };
        let result = export_pages(
            root.path(),
            "annotated.pdf",
            std::slice::from_ref(&annotated),
            false,
        )
        .unwrap();
        assert!(fs::read(result.output_path).unwrap().starts_with(b"%PDF-"));
    }

    #[test]
    fn multi_page_export_keeps_order_and_geometry() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("assets")).unwrap();
        fs::write(
            root.path().join("assets/diagram.svg"),
            include_bytes!("../../../fixtures/pdf/phase0b/image.svg"),
        )
        .unwrap();
        let mut first = page();
        first.page_typst = Some("= Full-page notes\n\nSelectable prose".to_owned());
        first.images.push(ExportImage {
            relative_path: "assets/diagram.svg".to_owned(),
            x: 360.0,
            y: 96.0,
            width_pt: 72.0,
            height_pt: 72.0,
            scale: 1.0,
            rotation_degrees: 0.0,
            z_index: 2,
            order: 1,
        });
        let mut second = page();
        second.blocks[0].source = "= Second page marker".to_owned();
        // A distinct geometry on page 2 must survive into the PDF.
        second.width_pt = 400.0;
        second.height_pt = 300.0;
        let third = ExportPage {
            calculation: None,
            width_pt: 595.0,
            height_pt: 842.0,
            shared_style: None,
            background: PageBackground::Plain {
                color: "#ffffff".to_owned(),
            },
            page_text_baseline_grid: true,
            page_typst: None,
            blocks: vec![],
            strokes: vec![],
            shapes: vec![],
            images: vec![],
        };

        // The combined document keeps manifest order, per-page geometry, explicit breaks, and
        // page-scoped block/ink file names. (PDF-level page-count evidence stays with the
        // count asserted at the source level rather than in the PDF, whose streams are compressed.)
        let pages = [first, second, third];
        let source = combined_typst_source(&pages);
        assert_eq!(source.matches("#pagebreak()").count(), 2);
        assert_eq!(source.matches("#set page(").count(), 3);
        assert!(source.contains("width: 400pt, height: 300pt"));
        assert!(source.contains("#include \"block-1-0.typ\""));
        assert!(source.contains("ink-1-0.svg"));
        let break_at = source.find("#pagebreak()").unwrap();
        assert!(source.find("width: 400pt").unwrap() > break_at);

        let result = export_pages(root.path(), "notebook.pdf", &pages, false).unwrap();
        let bytes = fs::read(&result.output_path).unwrap();
        assert!(result.output_path.ends_with("exports/notebook.pdf"));
        assert!(bytes.starts_with(b"%PDF-"));
        export_pages(root.path(), "notebook.pdf", &pages, false).unwrap();
        assert!(matches!(
            export_pages(root.path(), "empty.pdf", &[], false),
            Err(ExportError::InvalidPage(_))
        ));
    }

    #[test]
    fn exports_a_hundred_page_notebook() {
        let root = tempfile::tempdir().unwrap();
        let mut blank = page();
        blank.blocks.clear();
        blank.strokes.clear();
        let pages = vec![blank; 100];

        assert_eq!(
            combined_typst_source(&pages).matches("#set page(").count(),
            100
        );
        let result = export_pages(root.path(), "hundred-pages.pdf", &pages, false).unwrap();
        assert!(fs::read(result.output_path).unwrap().starts_with(b"%PDF-"));
    }

    #[test]
    fn shared_style_is_compiled_with_each_block() {
        let root = tempfile::tempdir().unwrap();
        let mut styled = page();
        styled.shared_style = Some("#error(\"shared style reached export\")".to_owned());

        let error = export_pages(
            root.path(),
            "styled.pdf",
            std::slice::from_ref(&styled),
            false,
        )
        .unwrap_err();
        assert!(matches!(
            error,
            ExportError::Located {
                page_index: 0,
                block_index: Some(0),
                ..
            }
        ));
    }

    fn compiled_page_texts(root: &Path, pages: &[ExportPage]) -> Vec<String> {
        let (source, files) = compose(root, pages, None).unwrap();
        let mut world = crate::embedded::BlockWorld::for_main(
            "page.typ",
            source,
            root.canonicalize().unwrap(),
            false,
        );
        for (name, bytes) in files {
            world.insert_binary(&name, bytes);
        }
        let document = crate::embedded::compile_paged(&world)
            .output
            .unwrap_or_else(|errors| panic!("{}", crate::embedded::diagnostic_messages(&errors)));
        document
            .pages()
            .iter()
            .map(|page| {
                let mut text = String::new();
                page_text(&page.frame, &mut text);
                text
            })
            .collect()
    }

    #[test]
    fn numbering_restarts_in_every_block_and_page_text_as_on_the_canvas() {
        let root = tempfile::tempdir().unwrap();
        let mut first = page();
        first.strokes.clear();
        first.shared_style = Some(
            "#set math.equation(numbering: \"(1)\")\n#set heading(numbering: \"1.\")".to_owned(),
        );
        first.blocks[0].source = "= Alpha\n$ a = b $".to_owned();
        let mut second_block = first.blocks[0].clone();
        second_block.source = "= Beta\n$ c = d $\n#figure(table[x], caption: [T])".to_owned();
        second_block.y = 400.0;
        second_block.order = 1;
        first.blocks.push(second_block);
        first.page_typst = Some("= Gamma\n$ e = f $\n#figure(table[y], caption: [U])".to_owned());
        let mut second = first.clone();
        second.page_typst = None;
        second.blocks.truncate(1);
        second.blocks[0].source = "= Delta\n$ g = h $".to_owned();

        let texts = compiled_page_texts(root.path(), &[first, second]);
        let all = texts.concat();
        for numbered in ["(2)", "2.", "Table\u{a0}2"] {
            assert!(!all.contains(numbered), "{numbered} in {all:?}");
        }
        // Three equations and three headings on page one, one of each on page two.
        assert_eq!(texts[0].matches("(1)").count(), 3, "{:?}", texts[0]);
        assert_eq!(texts[1].matches("(1)").count(), 1, "{:?}", texts[1]);
        assert_eq!(all.matches("Table\u{a0}1").count(), 2, "{all:?}");
    }

    #[test]
    fn a_block_the_export_cannot_place_is_named_by_page_and_block() {
        let root = tempfile::tempdir().unwrap();
        let mut first = page();
        first.strokes.clear();
        first.blocks[0].source = "Fine".to_owned();
        let mut second = first.clone();
        let mut broken = second.blocks[0].clone();
        broken.source = "Before\n#set page(width: 50pt)\nAfter".to_owned();
        second.blocks.push(broken);

        let error =
            export_pages(root.path(), "located.pdf", &[first.clone(), second], false).unwrap_err();
        let message = error.to_string();
        assert!(
            matches!(
                &error,
                ExportError::Located {
                    page_index: 1,
                    block_index: Some(1),
                    ..
                }
            ),
            "{message}"
        );
        assert!(message.contains("page 2, block 2"), "{message}");
        assert!(
            message.contains("not allowed inside of containers"),
            "{message}"
        );

        let mut text_page = first;
        text_page.page_typst = Some("One\n#pagebreak()\nTwo".to_owned());
        let message = export_pages(root.path(), "located.pdf", &[text_page], false)
            .unwrap_err()
            .to_string();
        assert!(message.contains("page 1, Page text"), "{message}");
    }

    /// A page whose ink is `strokes` pressure strokes of `points` samples, laid out in rows.
    fn storage_maximal_page_shape(strokes: usize, points: usize) -> ExportPage {
        let mut page = page();
        let template = page.strokes[0].clone();
        page.strokes = (0..strokes)
            .map(|index| {
                let row = (index / 100) as f64;
                let column = (index % 100) as f64;
                ExportStroke {
                    pressure: true,
                    taper: 0.2,
                    points: (0..points)
                        .map(|step| ExportPoint {
                            x: 5.0 + column * 5.8 + step as f64 * 0.12,
                            y: 5.0 + (row * 4.1) % 830.0 + (step as f64 * 0.7).sin(),
                            pressure: 0.3 + 0.5 * ((step % 7) as f64 / 7.0),
                        })
                        .collect(),
                    transform: ExportTransform {
                        translate_x: 0.0,
                        translate_y: 0.0,
                        scale_x: 1.0,
                        scale_y: 1.0,
                        rotation_degrees: 0.0,
                    },
                    ..template.clone()
                }
            })
            .collect();
        page
    }

    /// The largest page storage accepts in one ink layer: 20,000 strokes holding 750,000
    /// pressure samples, a 1 MiB block under a 1 MiB shared style, and 1 MiB of Page text.
    fn storage_maximal_page() -> ExportPage {
        use goodtype_core::storage::{MAX_INK_POINTS_PER_LAYER, MAX_INK_STROKES_PER_LAYER};
        let mut page = page();
        let filler = |marker: &str, bytes: usize| {
            let mut source = format!("{marker}\n");
            while source.len() + 64 <= bytes {
                source.push_str("// a comment line that only takes up the stored size ....\n");
            }
            source
        };
        page.shared_style = Some(filler("#set text(size: 10pt)", crate::MAX_SOURCE_BYTES));
        page.blocks[0].source = filler("Block body", crate::MAX_SOURCE_BYTES);
        page.page_typst = Some(filler("Page text body", crate::MAX_SOURCE_BYTES));
        page.strokes = storage_maximal_page_shape(
            MAX_INK_STROKES_PER_LAYER,
            MAX_INK_POINTS_PER_LAYER / MAX_INK_STROKES_PER_LAYER,
        )
        .strokes;
        let mut extra = MAX_INK_POINTS_PER_LAYER % MAX_INK_STROKES_PER_LAYER;
        for stroke in &mut page.strokes {
            if extra == 0 {
                break;
            }
            let last = *stroke.points.last().unwrap();
            stroke.points.push(last);
            extra -= 1;
        }
        assert_eq!(
            page.strokes.iter().map(|s| s.points.len()).sum::<usize>(),
            MAX_INK_POINTS_PER_LAYER
        );
        page
    }

    /// Release build on the development machine: 6.4 s and a 447 MiB peak working set.
    #[test]
    fn storage_maximal_page_exports() {
        let root = tempfile::tempdir().unwrap();
        let page = storage_maximal_page();
        let started = std::time::Instant::now();
        let result = export_pages(root.path(), "maximal.pdf", &[page], false).unwrap();
        let bytes = fs::read(result.output_path).unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
        println!(
            "storage-maximal page exported in {:?}, {} bytes",
            started.elapsed(),
            bytes.len()
        );
    }

    #[test]
    fn the_export_budget_counts_the_whole_export_not_pages() {
        let root = tempfile::tempdir().unwrap();
        let mut blank = page();
        blank.blocks.clear();
        blank.strokes.clear();
        let pages = vec![blank; 600];
        // Past the old 500-page cap, and one PDF page per notebook page with no blank ones between.
        assert_eq!(compiled_page_texts(root.path(), &pages).len(), 600);
        export_pages(root.path(), "six-hundred.pdf", &pages, false).unwrap();

        // Three pages and one item each, against a budget of five units.
        let mut small = page();
        small.blocks.clear();
        let error = check_work_budget(&[small.clone(), small.clone(), small], 5)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains(
                "export is too large: 3 pages with 3 strokes and objects and 6 ink points"
            ) && error.contains("12 units, over the limit of 5"),
            "{error}"
        );
    }

    /// A dense handwritten page: `strokes` strokes of 40 samples each, one block, no style.
    fn handwritten_page(strokes: usize) -> ExportPage {
        let mut page = storage_maximal_page_shape(strokes, 40);
        page.shared_style = None;
        page.page_typst = None;
        page.blocks[0].source = "= Lecture notes\n$ integral_0^1 x dif x = 1/2 $".to_owned();
        page
    }

    #[test]
    #[ignore = "measurement: GOODTYPE_EXPORT_PAGES / GOODTYPE_EXPORT_STROKES, --release"]
    fn ordinary_notebook_exports() {
        let env = |name: &str, default: usize| {
            std::env::var(name)
                .ok()
                .and_then(|value| value.parse().ok())
                .unwrap_or(default)
        };
        let pages = vec![
            handwritten_page(env("GOODTYPE_EXPORT_STROKES", 400));
            env("GOODTYPE_EXPORT_PAGES", 1000)
        ];
        let root = tempfile::tempdir().unwrap();
        let started = std::time::Instant::now();
        let result = export_pages(root.path(), "ordinary.pdf", &pages, false).unwrap();
        let bytes = fs::metadata(result.output_path).unwrap().len();
        println!(
            "{} pages exported in {:?}, {bytes} bytes",
            pages.len(),
            started.elapsed()
        );
    }

    #[test]
    #[ignore = "measurement: a 1,000-page imported PDF, --release"]
    fn long_imported_pdf_exports() {
        let root = tempfile::tempdir().unwrap();
        let mut lecture = page();
        lecture.strokes.clear();
        lecture.blocks[0].source = "= Slide\nSome lecture text with $x^2$.".to_owned();
        let source = export_pages(root.path(), "lecture.pdf", &vec![lecture; 1000], false).unwrap();
        fs::create_dir(root.path().join("references")).unwrap();
        fs::copy(
            source.output_path,
            root.path().join("references/lecture.pdf"),
        )
        .unwrap();
        let pages: Vec<ExportPage> = (1..=1000)
            .map(|number| {
                let mut page = page();
                page.blocks.clear();
                page.background = PageBackground::Pdf {
                    source_path: "references/lecture.pdf".to_owned(),
                    page: number,
                };
                page
            })
            .collect();
        let started = std::time::Instant::now();
        export_pages(root.path(), "imported.pdf", &pages, false).unwrap();
        println!("1000-page imported PDF exported in {:?}", started.elapsed());
    }

    fn calculation_page(source: &str, split_a4: bool) -> ExportPage {
        let mut document = goodtype_core::calculation::Calculation::new("calc", "part", "Task A");
        document.cells[0].source = source.to_owned();
        ExportPage {
            calculation: Some(crate::calculation::ExportCalculation {
                document,
                part_id: "part".to_owned(),
                german: false,
                split_a4,
            }),
            width_pt: goodtype_core::calculation::A4_WIDTH_PT,
            height_pt: 84.0,
            shared_style: None,
            background: PageBackground::Plain {
                color: "#ffffff".to_owned(),
            },
            page_text_baseline_grid: false,
            page_typst: None,
            blocks: vec![],
            strokes: vec![],
            shapes: vec![],
            images: vec![],
        }
    }

    #[test]
    fn helper_render_does_not_enter_calculation_export() {
        let root = tempfile::tempdir().unwrap();
        let page = calculation_page("print('not executed')", false);
        let error = render_page_png_granted(
            root.path(),
            &page,
            &crate::GrantedFiles::new(),
            None,
            Some(1.0),
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("not supported by helper rendering")
        );
    }

    fn page_text(frame: &typst::layout::Frame, into: &mut String) {
        for (_, item) in frame.items() {
            match item {
                typst::layout::FrameItem::Group(group) => page_text(&group.frame, into),
                typst::layout::FrameItem::Text(text) => into.push_str(text.text.as_str()),
                _ => {}
            }
        }
    }

    #[test]
    fn mixed_normal_and_computational_pages_keep_order_geometry_and_selectable_text() {
        use crate::calculation::{A4_HEIGHT_PT, layout};
        let root = tempfile::tempdir().unwrap();
        let mut before = page();
        before.strokes.clear();
        before.blocks[0].source = "Normal before".to_owned();
        before.background = PageBackground::Plain {
            color: "#fdf6e3".to_owned(),
        };
        let short = calculation_page("short_value = 21 * 2", false);
        let long_source = (0..90)
            .map(|line| format!("split_{line} = {line}"))
            .collect::<Vec<_>>()
            .join("\n");
        let split = calculation_page(&long_source, true);
        let mut after = page();
        after.strokes.clear();
        after.blocks[0].source = "Normal after".to_owned();
        let pages = [before, short.clone(), split, after];

        let (source, files) = compose(root.path(), &pages, None).unwrap();
        let mut world = crate::embedded::BlockWorld::for_main(
            "page.typ",
            source,
            root.path().canonicalize().unwrap(),
            false,
        );
        for (name, bytes) in files {
            world.insert_binary(&name, bytes);
        }
        let document = crate::embedded::compile_paged(&world)
            .output
            .unwrap_or_else(|errors| panic!("{}", crate::embedded::diagnostic_messages(&errors)));
        let pages_out = document.pages();
        assert!(pages_out.len() >= 5, "{} pages", pages_out.len());
        let texts = pages_out
            .iter()
            .map(|page| {
                let mut text = String::new();
                page_text(&page.frame, &mut text);
                text
            })
            .collect::<Vec<_>>();
        let size = |index: usize| {
            let size = pages_out[index].frame.size();
            (size.x.to_pt(), size.y.to_pt())
        };
        assert_eq!(size(0), (595.0, 842.0));
        assert!(texts[0].contains("Normal before"));
        let calculation = short.calculation.as_ref().unwrap();
        let expected = layout(root.path(), &calculation.document, "part", false).unwrap();
        assert!((size(1).0 - goodtype_core::calculation::A4_WIDTH_PT).abs() < 1e-6);
        assert!((size(1).1 - expected.height_pt).abs() < 1e-6);
        assert!(size(1).1 < 100.0, "a one-cell page stays short");
        assert!(texts[1].contains("short_value"));
        // The computational page does not inherit the preceding page's paper colour.
        assert_ne!(
            format!("{:?}", pages_out[1].fill),
            format!("{:?}", pages_out[0].fill)
        );
        let last = pages_out.len() - 1;
        for index in 2..last {
            assert!((size(index).1 - A4_HEIGHT_PT).abs() < 1e-6);
        }
        let split_text = texts[2..last].concat();
        assert!((0..90).all(|line| split_text.contains(&format!("split_{line} = {line}"))));
        assert_eq!(size(last), (595.0, 842.0));
        assert!(texts[last].contains("Normal after"));

        let result = export_pages(root.path(), "mixed.pdf", &pages, false).unwrap();
        assert!(fs::read(result.output_path).unwrap().starts_with(b"%PDF-"));
    }

    #[test]
    fn computational_export_refuses_instead_of_omitting_or_clipping() {
        let root = tempfile::tempdir().unwrap();
        let mut with_objects = calculation_page("x = 1", false);
        with_objects.blocks = page().blocks;
        assert!(matches!(
            export_pages(root.path(), "objects.pdf", &[with_objects], false),
            Err(ExportError::InvalidPage(_))
        ));
        let tall = (0..2000)
            .map(|line| format!("v{line} = {line}"))
            .collect::<Vec<_>>()
            .join("\n");
        let error = export_pages(
            root.path(),
            "tall.pdf",
            &[page(), calculation_page(&tall, false)],
            false,
        )
        .unwrap_err();
        assert!(matches!(
            error,
            ExportError::Calculation {
                page_index: 1,
                reason: crate::calculation::CalculationError::TooTall { .. }
            }
        ));
        assert!(!root.path().join("exports/tall.pdf").exists());
        export_pages(
            root.path(),
            "tall.pdf",
            &[calculation_page(&tall, true)],
            false,
        )
        .unwrap();
    }
}

/// A crop in canonical page points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderCrop {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug)]
pub struct RenderedPng {
    pub png: Vec<u8>,
    pub width_px: u32,
    pub height_px: u32,
    pub origin_pt: (f64, f64),
    pub scale: f64,
}

fn render_bounds(
    page: &ExportPage,
    crop: Option<RenderCrop>,
    scale: Option<f64>,
) -> Result<(RenderCrop, f64), ExportError> {
    let fail = || ExportError::InvalidPage("invalid or oversized PNG crop/scale".into());
    let scale = scale.unwrap_or(2.0);
    if !scale.is_finite() || scale <= 0.0 || scale > 4.0 {
        return Err(fail());
    }
    valid_positive_dimension(page.width_pt, "page width")?;
    valid_positive_dimension(page.height_pt, "page height")?;
    let c = crop.unwrap_or(RenderCrop {
        x: 0.0,
        y: 0.0,
        width: page.width_pt,
        height: page.height_pt,
    });
    if ![c.x, c.y, c.width, c.height].iter().all(|v| v.is_finite())
        || c.width <= 0.0
        || c.height <= 0.0
    {
        return Err(fail());
    }
    let x = c.x.clamp(0.0, page.width_pt);
    let y = c.y.clamp(0.0, page.height_pt);
    let width = (c.x + c.width).clamp(0.0, page.width_pt) - x;
    let height = (c.y + c.height).clamp(0.0, page.height_pt) - y;
    let w = (width * scale).ceil();
    let h = (height * scale).ceil();
    if width <= 0.0 || height <= 0.0 || w > 2048.0 || h > 2048.0 || w * h > 4_000_000.0 {
        return Err(fail());
    }
    Ok((
        RenderCrop {
            x,
            y,
            width,
            height,
        },
        scale,
    ))
}

/// Compose and render only granted project bytes. Rendering never downloads packages.
pub fn render_page_png_granted(
    root: &Path,
    page: &ExportPage,
    files: &crate::GrantedFiles,
    crop: Option<RenderCrop>,
    scale: Option<f64>,
) -> Result<RenderedPng, ExportError> {
    let (crop, scale) = render_bounds(page, crop, scale)?;
    check_work_budget(std::slice::from_ref(page), EXPORT_WORK_BUDGET)?;
    validate_page(root, page, Some(files))?;
    let (source, overlay) = compose(root, std::slice::from_ref(page), Some(files))?;
    let document =
        crate::embedded::export_document(root, "page.typ", source, overlay, false, Some(files))
            .map_err(ExportError::CompilerFailed)?;
    let mut page = document
        .pages()
        .first()
        .ok_or_else(|| ExportError::InvalidPage("empty render".into()))?
        .clone();
    // A PDF's unpainted paper is transparent. Vision hosts may display that as black,
    // making black text disappear. Match the notebook canvas's white paper for PNG
    // context only; preserve explicit paper colours and the original PDF/export.
    if page.fill_or_white().is_none() {
        page.fill = typst::foundations::Smart::Custom(Some(typst::visualize::Paint::Solid(
            typst::visualize::Color::WHITE,
        )));
    }
    use typst::layout::{Abs, Point, Size};
    page.frame
        .translate(Point::new(Abs::pt(-crop.x), Abs::pt(-crop.y)));
    page.frame
        .set_size(Size::new(Abs::pt(crop.width), Abs::pt(crop.height)));
    // typst-render makes full-size textures for placed images; flatten vectors inside the crop
    // first so page-sized ink/PDF backgrounds cannot allocate a full-page raster (ADR 0041).
    let svg = typst_svg::svg(&page, &typst_svg::SvgOptions::default());
    let image = typst::visualize::SvgImage::new(typst::foundations::Bytes::from_string(svg))
        .map_err(|e| ExportError::CompilerFailed(format!("{e:?}")))?;
    let size = page.frame.size();
    page.frame = typst::layout::Frame::hard(size);
    page.frame.push(
        Point::zero(),
        typst::layout::FrameItem::Image(
            typst::visualize::Image::plain(image),
            size,
            typst::syntax::Span::detached(),
        ),
    );
    let pixmap = typst_render::render(
        &page,
        &typst_render::RenderOptions {
            pixel_per_pt: typst::utils::Scalar::new(scale),
            ..Default::default()
        },
    );
    let png = pixmap
        .encode_png()
        .map_err(|e| ExportError::CompilerFailed(e.to_string()))?;
    if png.len() > 4 * 1024 * 1024 {
        return Err(ExportError::InvalidPage("PNG exceeds 4 MiB".into()));
    }
    Ok(RenderedPng {
        png,
        width_px: pixmap.width(),
        height_px: pixmap.height(),
        origin_pt: (crop.x, crop.y),
        scale,
    })
}
