//! Case-insensitive search across a notebook's Typst sources, and the list of PDF backgrounds
//! whose text the frontend searches with the PDF library it already renders them with.
//!
//! Read-only. Typed content is searched in the canonical files themselves; handwriting is searched
//! in the derived `recognition/` index (ADR 0056), and only where that index matches the current
//! ink. Nothing here writes, so a search can run against a notebook another window is editing.

use std::path::Path;

use serde::Serialize;

use crate::{NotebookManifest, Page, PageBackground, SourceRole, layout};

use super::{StorageError, files::*, invalid, paths::*, validate::*};

const MAX_SEARCH_RESULTS: usize = 200;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub page_id: String,
    pub page_number: usize,
    pub object_id: String,
    /// `pageText` for a page's Page text, `block` for a movable Typst block, `handwriting` for a
    /// line of recognized ink.
    pub kind: &'static str,
    pub excerpt: String,
    /// Where a handwriting match sits, as fractions of the page from its top left.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub boxes: Vec<MatchBox>,
}

/// A highlight box in fractions of the page, the same shape PDF text matches use.
#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct MatchBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Case-insensitive search across the notebook's Typst block sources, in manifest page order.
/// The index is the canonical files themselves; nothing is cached or persisted.
pub fn search_notebook(selected_root: &Path, query: &str) -> Result<Vec<SearchHit>, StorageError> {
    let Some(needle) = search_needle(query) else {
        return invalid("search text must be between 1 and 200 characters");
    };
    let root = canonical_root(selected_root)?;
    let manifest: NotebookManifest = read_json(&root, layout::MANIFEST)?;
    validate_manifest(&manifest)?;

    let mut hits = Vec::new();
    for (page_index, reference) in manifest.pages.iter().enumerate() {
        let Ok(page) = read_json::<Page>(&root, &reference.path) else {
            continue;
        };
        for object in &page.objects {
            let Some(source_path) = object.searchable_source() else {
                continue;
            };
            let Ok(bytes) = read_limited(
                match resolve_existing(&root, source_path) {
                    Ok(path) => path,
                    Err(_) => continue,
                },
                SourceRole::Block.max_bytes(),
            ) else {
                continue;
            };
            let Some(excerpt) = match_excerpt(&String::from_utf8_lossy(&bytes), &needle) else {
                continue;
            };
            hits.push(SearchHit {
                page_id: page.id.clone(),
                page_number: page_index + 1,
                object_id: object.fields().id.clone(),
                kind: if matches!(object, crate::PageObject::PageTypst { .. }) {
                    "pageText"
                } else {
                    "block"
                },
                excerpt,
                boxes: Vec::new(),
            });
            if hits.len() >= MAX_SEARCH_RESULTS {
                return Ok(hits);
            }
        }
        for hit in handwriting_hits(&root, &page, page_index + 1, &needle) {
            hits.push(hit);
            if hits.len() >= MAX_SEARCH_RESULTS {
                return Ok(hits);
            }
        }
    }
    Ok(hits)
}

/// Recognized-handwriting matches on one page, for a caller that searches only the pages it was
/// granted. Empty when the page has no current recognition.
pub fn search_page_handwriting(
    selected_root: &Path,
    page_id: &str,
    query: &str,
) -> Result<Vec<SearchHit>, StorageError> {
    let Some(needle) = search_needle(query) else {
        return invalid("search text must be between 1 and 200 characters");
    };
    let root = canonical_root(selected_root)?;
    let manifest: NotebookManifest = read_json(&root, layout::MANIFEST)?;
    validate_manifest(&manifest)?;
    let Some(index) = manifest.pages.iter().position(|page| page.id == page_id) else {
        return invalid("page is not referenced by the notebook manifest");
    };
    let page: Page = read_json(&root, &manifest.pages[index].path)?;
    Ok(handwriting_hits(&root, &page, index + 1, &needle))
}

/// Matches in a page's recognized handwriting, one per line. Stale recognition is skipped: the
/// boxes would point at ink that has since moved or been erased.
fn handwriting_hits(
    root: &Path,
    page: &Page,
    page_number: usize,
    needle: &str,
) -> Vec<SearchHit> {
    let Some(recognition) = super::recognition::current_recognition(root, page) else {
        return Vec::new();
    };
    let (width, height) = (page.geometry.width_pt, page.geometry.height_pt);
    recognition
        .ink
        .lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| {
            let rects = super::recognition::line_match_rects(line, needle)?;
            let excerpt = match_excerpt(&line.text, needle).unwrap_or_else(|| line.text.clone());
            Some(SearchHit {
                page_id: page.id.clone(),
                page_number,
                object_id: format!("ink-line-{}", index + 1),
                kind: "handwriting",
                excerpt,
                boxes: rects
                    .iter()
                    .filter_map(|rect| page_box(*rect, width, height))
                    .collect(),
            })
        })
        .collect()
}

/// A box in page points as page fractions, clipped to the page; `None` when it lies off it.
fn page_box(rect: [f64; 4], width: f64, height: f64) -> Option<MatchBox> {
    if !(width > 0.0 && height > 0.0) || rect.iter().any(|value| !value.is_finite()) {
        return None;
    }
    let left = rect[0].clamp(0.0, width);
    let top = rect[1].clamp(0.0, height);
    let right = (rect[0] + rect[2]).clamp(0.0, width);
    let bottom = (rect[1] + rect[3]).clamp(0.0, height);
    (right > left && bottom > top).then(|| MatchBox {
        x: left / width,
        y: top / height,
        width: (right - left) / width,
        height: (bottom - top) / height,
    })
}

/// A page whose background is one page of an imported PDF.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfBackgroundPage {
    pub page_id: String,
    pub page_number: usize,
    pub source_path: String,
    /// One-based page of the PDF at `source_path`.
    pub page: u32,
}

/// Every PDF-backed page, in manifest page order. Unreadable pages are skipped, as in search.
pub fn pdf_background_pages(selected_root: &Path) -> Result<Vec<PdfBackgroundPage>, StorageError> {
    let root = canonical_root(selected_root)?;
    let manifest: NotebookManifest = read_json(&root, layout::MANIFEST)?;
    validate_manifest(&manifest)?;
    let pages = manifest.pages.iter().enumerate();
    Ok(pages
        .filter_map(|(page_index, reference)| {
            let page = read_json::<Page>(&root, &reference.path).ok()?;
            let PageBackground::Pdf {
                source_path,
                page: pdf_page,
            } = page.background
            else {
                return None;
            };
            Some(PdfBackgroundPage {
                page_id: page.id,
                page_number: page_index + 1,
                source_path,
                page: pdf_page,
            })
        })
        .collect())
}

/// The one normalisation every notebook search uses: trimmed, 1 to 200 characters, lower case.
pub fn search_needle(query: &str) -> Option<String> {
    let trimmed = query.trim();
    (!trimmed.is_empty() && trimmed.len() <= 200).then(|| trimmed.to_lowercase())
}

/// The one matching rule every notebook search uses: case-insensitive, and an excerpt around
/// the first match. Callers walk their own sources (files, or a granted snapshot).
pub fn match_excerpt(source: &str, needle: &str) -> Option<String> {
    let position = source.to_lowercase().find(needle)?;
    let (position, length) = original_match(source, position, needle.len());
    Some(excerpt_around(source, position, length))
}

fn original_match(source: &str, start: usize, length: usize) -> (usize, usize) {
    let mut lowered_offset = 0;
    let mut original_start = None;
    for (offset, character) in source.char_indices() {
        if original_start.is_none() && lowered_offset >= start {
            original_start = Some(offset);
        }
        lowered_offset += character.to_lowercase().map(char::len_utf8).sum::<usize>();
        if lowered_offset > start && original_start.is_none() {
            original_start = Some(offset);
        }
        if lowered_offset >= start + length {
            let from = original_start.unwrap_or(offset);
            return (from, offset + character.len_utf8() - from);
        }
    }
    let from = original_start.unwrap_or(source.len());
    (from, source.len() - from)
}

fn excerpt_around(source: &str, position: usize, length: usize) -> String {
    const CONTEXT: usize = 40;
    // The match has been mapped back to the original UTF-8 offsets.
    let position = position.min(source.len());
    let start = source
        .char_indices()
        .map(|(index, _)| index)
        .take_while(|index| *index <= position.saturating_sub(CONTEXT))
        .last()
        .unwrap_or(0);
    let end = source
        .char_indices()
        .map(|(index, _)| index)
        .find(|index| *index >= (position + length + CONTEXT).min(source.len()))
        .unwrap_or(source.len());
    source[start..end]
        .replace(['\n', '\r'], " ")
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use crate::storage::{fixtures::*, *};

    #[test]
    fn expanded_lowercase_offsets_keep_the_match_in_the_original_excerpt() {
        for (source, needle) in [
            (
                format!("{} TARGET {}", "İ".repeat(100), "z".repeat(100)),
                "target",
            ),
            ("abc İ XYZ".into(), "i"),
            ("abc ΣΟΣ end".into(), "σος"),
        ] {
            let position = source.to_lowercase().find(needle).unwrap();
            let (start, length) = super::original_match(&source, position, needle.len());
            assert!(
                source[start..start + length]
                    .to_lowercase()
                    .contains(needle)
            );
            assert!(
                super::excerpt_around(&source, start, length)
                    .contains(&source[start..start + length])
            );
        }
    }

    #[test]
    fn lists_pdf_backed_pages_in_page_order() {
        let temporary = tempfile::tempdir().unwrap();
        let notebook_root = temporary.path().join("notebook");
        create_notebook(&notebook_root, &snapshot()).unwrap();
        assert!(
            super::pdf_background_pages(&notebook_root)
                .unwrap()
                .is_empty()
        );
        std::fs::create_dir_all(notebook_root.join("references")).unwrap();
        std::fs::write(notebook_root.join("references/script.pdf"), b"%PDF-1.7").unwrap();
        import_pdf_pages(
            &notebook_root,
            "2026-07-23T19:00:00Z",
            &PagePosition::Last,
            "references/script.pdf",
            &[snapshot().page.geometry],
            Some(&[3]),
            None,
        )
        .unwrap();

        let pages = super::pdf_background_pages(&notebook_root).unwrap();
        assert_eq!(pages.len(), 1);
        assert_eq!((pages[0].page_number, pages[0].page), (2, 3));
        assert_eq!(pages[0].source_path, "references/script.pdf");
    }

    #[test]
    fn searches_typst_sources_across_pages() {
        let temporary = tempfile::tempdir().unwrap();
        let notebook_root = temporary.path().join("notebook");
        create_notebook(&notebook_root, &snapshot()).unwrap();
        duplicate_page(&notebook_root, "page-001", "2026-07-23T19:00:00Z").unwrap();

        let hits = search_notebook(&notebook_root, "F = m a").unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(
            (hits[0].page_number, hits[0].page_id.as_str()),
            (1, "page-001")
        );
        assert_eq!(
            (hits[1].page_number, hits[1].page_id.as_str()),
            (2, "page-002")
        );
        assert!(hits[0].excerpt.contains("F = m a"));
        // Case-insensitive; no hit for absent text.
        assert_eq!(search_notebook(&notebook_root, "f = M A").unwrap().len(), 2);
        assert!(
            search_notebook(&notebook_root, "entropy")
                .unwrap()
                .is_empty()
        );
        assert!(search_notebook(&notebook_root, "   ").is_err());
    }
}
