//! Case-insensitive search across a notebook's Typst sources, and the list of PDF backgrounds
//! whose text the frontend searches with the PDF library it already renders them with.
//!
//! Read-only, and deliberately without an index: the canonical files are the index. Nothing here
//! writes, so a search can run against a notebook another window is editing.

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
    /// `pageText` for a page's Page text, `block` for a movable Typst block.
    pub kind: &'static str,
    pub excerpt: String,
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
            });
            if hits.len() >= MAX_SEARCH_RESULTS {
                return Ok(hits);
            }
        }
    }
    Ok(hits)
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
