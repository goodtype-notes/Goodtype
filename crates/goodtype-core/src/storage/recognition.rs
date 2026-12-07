//! The recognized-handwriting index (ADR 0056): one human-readable JSON file per page under
//! `recognition/`, derived from the page's pen strokes.
//!
//! Nothing here is canonical. The files are never fingerprinted, never part of a commit, and can
//! be deleted at any time; each one records the hash of the ink it was built from, so a stale or
//! hand-edited file is simply rebuilt. The recognizer itself lives in the desktop app: this module
//! only hands it the strokes in page points and stores what came back.

use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{NotebookManifest, Page, StrokeTool, layout};

use super::{StorageError, files::*, invalid, paths::*, validate::*};

pub const RECOGNITION_SCHEMA_VERSION: u32 = 1;
/// A dense handwritten page stores roughly 20 to 100 KB; this is only the ceiling on what is read
/// back from a file anyone can edit.
const MAX_RECOGNITION_BYTES: usize = 1024 * 1024;
const MAX_RECOGNIZED_TEXT_CHARS: usize = 2_000;
const MAX_RECOGNIZED_ITEMS: usize = 20_000;

/// The contents of `recognition/<page>.json`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PageRecognition {
    pub schema_version: u32,
    pub page_id: String,
    pub ink: InkRecognition,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InkRecognition {
    /// Which recognizer produced this, e.g. `windows-ink-analysis`.
    pub engine: String,
    /// The recognizer's language, as the engine names it.
    pub language: String,
    /// [`ink_hash`] of the strokes this was built from; a different hash means stale.
    pub ink_hash: String,
    pub lines: Vec<RecognizedLine>,
    /// Ink the recognizer judged to be drawing, not writing. Kept so sketches are known as such.
    #[serde(default)]
    pub drawings: Vec<RecognizedRegion>,
}

/// One written line. `text` is its words joined by single spaces.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RecognizedLine {
    pub text: String,
    /// `[x, y, width, height]` in page points.
    pub rect: [f64; 4],
    pub words: Vec<RecognizedWord>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RecognizedWord {
    pub text: String,
    pub rect: [f64; 4],
    pub stroke_ids: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RecognizedRegion {
    pub rect: [f64; 4],
    pub stroke_ids: Vec<String>,
}

/// A page's pen strokes as the recognizer sees them: polylines in page points.
#[derive(Clone, Debug)]
pub struct RecognitionInk {
    pub ink_hash: String,
    pub strokes: Vec<RecognitionStroke>,
}

#[derive(Clone, Debug)]
pub struct RecognitionStroke {
    pub id: String,
    pub points: Vec<[f64; 2]>,
}

/// Hash of a page's ink files exactly as stored. Any committed ink change, including an erase,
/// changes it.
fn ink_hash(root: &Path, page: &Page) -> Result<String, StorageError> {
    let mut hash = Sha256::new();
    for layer in &page.ink_layers {
        hash.update(layer.path.as_bytes());
        hash.update([0]);
        hash.update(file_digest(&resolve_existing(root, &layer.path)?)?);
    }
    Ok(format!("{:x}", hash.finalize()))
}

/// SHA-256 of one ink file, remembered per path, size and modification time. The staleness check
/// runs after every idle pause; without this it would reread every page's ink each time.
fn file_digest(path: &Path) -> Result<[u8; 32], StorageError> {
    use std::{collections::HashMap, path::PathBuf, sync::Mutex, time::SystemTime};
    type Digests = HashMap<PathBuf, ((u64, SystemTime), [u8; 32])>;
    static DIGESTS: Mutex<Option<Digests>> = Mutex::new(None);
    let metadata = fs::metadata(path)?;
    let key = (metadata.len(), metadata.modified()?);
    let mut digests = DIGESTS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let digests = digests.get_or_insert_with(HashMap::new);
    if let Some((known, digest)) = digests.get(path)
        && *known == key
    {
        return Ok(*digest);
    }
    let bytes = read_limited(path.to_path_buf(), super::MAX_INK_BYTES)?;
    let digest: [u8; 32] = Sha256::digest(&bytes).into();
    if digests.len() >= 4_096 {
        digests.clear();
    }
    digests.insert(path.to_path_buf(), (key, digest));
    Ok(digest)
}

fn load_page(root: &Path, page_id: &str) -> Result<Page, StorageError> {
    let manifest: NotebookManifest = read_json(root, layout::MANIFEST)?;
    validate_manifest(&manifest)?;
    let reference = page_reference(&manifest, page_id)?;
    let page: Page = read_json(root, &reference.path)?;
    if page.id != page_id {
        return invalid("page file does not match its manifest entry");
    }
    Ok(page)
}

/// The pen strokes of one page in page points, with the hash that identifies them. Highlighter
/// sweeps are left out: they mark text, they are not text.
pub fn recognition_ink(
    selected_root: &Path,
    page_id: &str,
) -> Result<RecognitionInk, StorageError> {
    let root = canonical_root(selected_root)?;
    let page = load_page(&root, page_id)?;
    let ink_hash = ink_hash(&root, &page)?;
    let mut strokes = Vec::new();
    for reference in &page.ink_layers {
        for stroke in read_ink(&root, &reference.path)?.strokes {
            if stroke.tool != StrokeTool::Pen || stroke.points.is_empty() {
                continue;
            }
            let points = stroke
                .points
                .iter()
                .map(|point| {
                    let (x, y) = stroke.transform.apply(point.x, point.y);
                    [x, y]
                })
                .collect();
            strokes.push(RecognitionStroke {
                id: stroke.id,
                points,
            });
        }
    }
    Ok(RecognitionInk { ink_hash, strokes })
}

/// The stored recognition of a page, if there is a readable one. A malformed or oversized file
/// reads as absent, so it is rebuilt rather than trusted.
pub fn read_recognition(
    selected_root: &Path,
    page_id: &str,
) -> Result<Option<PageRecognition>, StorageError> {
    let root = canonical_root(selected_root)?;
    Ok(read_recognition_file(&root, page_id))
}

fn read_recognition_file(root: &Path, page_id: &str) -> Option<PageRecognition> {
    let path = resolve_existing(root, &layout::recognition_path(page_id)).ok()?;
    let bytes = read_limited(path, MAX_RECOGNITION_BYTES).ok()?;
    let recognition: PageRecognition = serde_json::from_slice(&bytes).ok()?;
    (recognition.schema_version == RECOGNITION_SCHEMA_VERSION && recognition.page_id == page_id)
        .then_some(recognition)
}

/// The recognition of a page whose ink is unchanged since it was built; `None` when it is
/// missing or stale.
pub(crate) fn current_recognition(root: &Path, page: &Page) -> Option<PageRecognition> {
    let recognition = read_recognition_file(root, &page.id)?;
    let hash = ink_hash(root, page).ok()?;
    (recognition.ink.ink_hash == hash).then_some(recognition)
}

/// Pages whose recognition is missing or stale, in manifest order. A page without a recognition
/// file is listed only when it has pen strokes, so blank pages never gain an empty file.
pub fn stale_recognition_pages(selected_root: &Path) -> Result<Vec<String>, StorageError> {
    let root = canonical_root(selected_root)?;
    let manifest: NotebookManifest = read_json(&root, layout::MANIFEST)?;
    validate_manifest(&manifest)?;
    let mut stale = Vec::new();
    for reference in &manifest.pages {
        let Ok(page) = read_json::<Page>(&root, &reference.path) else {
            continue;
        };
        if page.ink_layers.is_empty() && read_recognition_file(&root, &page.id).is_none() {
            continue;
        }
        let Ok(hash) = ink_hash(&root, &page) else {
            continue;
        };
        match read_recognition_file(&root, &page.id) {
            Some(recognition) if recognition.ink.ink_hash == hash => {}
            Some(_) => stale.push(page.id),
            None if has_pen_ink(&root, &page) => stale.push(page.id),
            None => {}
        }
    }
    Ok(stale)
}

fn has_pen_ink(root: &Path, page: &Page) -> bool {
    page.ink_layers.iter().any(|layer| {
        read_ink(root, &layer.path).is_ok_and(|ink| {
            ink.strokes
                .iter()
                .any(|stroke| stroke.tool == StrokeTool::Pen)
        })
    })
}

/// Store a page's recognition, or remove its file when the page has no pen ink left.
/// Returns `false` without writing when the ink changed since `recognition.ink_hash` was taken,
/// so the page stays stale and is recognized again.
pub fn store_recognition(
    selected_root: &Path,
    page_id: &str,
    recognition: InkRecognition,
) -> Result<bool, StorageError> {
    let root = canonical_root(selected_root)?;
    let page = load_page(&root, page_id)?;
    if ink_hash(&root, &page)? != recognition.ink_hash {
        return Ok(false);
    }
    validate_recognition(&recognition)?;
    let relative = layout::recognition_path(page_id);
    // An empty result for real ink is still stored, or the page would be recognized again on every
    // idle pause; only a page whose pen ink is gone loses its file.
    if !has_pen_ink(&root, &page) {
        match fs::remove_file(prepare_target(&root, &relative)?) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        return Ok(true);
    }
    let file = PageRecognition {
        schema_version: RECOGNITION_SCHEMA_VERSION,
        page_id: page_id.to_owned(),
        ink: rounded(recognition),
    };
    let mut bytes = serde_json::to_vec_pretty(&file)?;
    bytes.push(b'\n');
    if bytes.len() > MAX_RECOGNITION_BYTES {
        return invalid("recognized text is too large to store");
    }
    write_atomic(&root, &relative, &bytes)?;
    Ok(true)
}

/// Boxes to 0.1 pt: finer than any pen, and it keeps the file short enough to read.
fn rounded(mut recognition: InkRecognition) -> InkRecognition {
    let round = |rect: &mut [f64; 4]| {
        for value in rect {
            *value = (*value * 10.0).round() / 10.0;
        }
    };
    for line in &mut recognition.lines {
        round(&mut line.rect);
        line.words.iter_mut().for_each(|word| round(&mut word.rect));
    }
    recognition
        .drawings
        .iter_mut()
        .for_each(|region| round(&mut region.rect));
    recognition
}

fn validate_recognition(recognition: &InkRecognition) -> Result<(), StorageError> {
    let rect_ok = |rect: &[f64; 4]| {
        rect.iter()
            .all(|value| value.is_finite() && value.abs() <= 1.0e6)
            && rect[2] >= 0.0
            && rect[3] >= 0.0
    };
    let text_ok = |text: &str| text.chars().count() <= MAX_RECOGNIZED_TEXT_CHARS;
    let words: usize = recognition.lines.iter().map(|line| line.words.len()).sum();
    if recognition.lines.len() + recognition.drawings.len() + words > MAX_RECOGNIZED_ITEMS
        || !text_ok(&recognition.engine)
        || !text_ok(&recognition.language)
    {
        return invalid("recognized text exceeds its limits");
    }
    let lines_ok = recognition.lines.iter().all(|line| {
        rect_ok(&line.rect)
            && text_ok(&line.text)
            && line
                .words
                .iter()
                .all(|word| rect_ok(&word.rect) && text_ok(&word.text))
    });
    if !lines_ok
        || !recognition
            .drawings
            .iter()
            .all(|region| rect_ok(&region.rect))
    {
        return invalid("recognized text has an invalid box or oversized text");
    }
    Ok(())
}

/// Where `needle` (already lower case) first occurs in a line, as the boxes of the words it
/// touches. Matching runs on the words joined by single spaces, so a query may span words.
pub(crate) fn line_match_rects(line: &RecognizedLine, needle: &str) -> Option<Vec<[f64; 4]>> {
    let mut joined = String::new();
    let mut spans = Vec::with_capacity(line.words.len());
    for word in &line.words {
        if !joined.is_empty() {
            joined.push(' ');
        }
        let start = joined.len();
        joined.push_str(&word.text.to_lowercase());
        spans.push((start, joined.len()));
    }
    let start = joined.find(needle)?;
    let end = start + needle.len();
    let rects: Vec<[f64; 4]> = line
        .words
        .iter()
        .zip(spans)
        .filter(|(_, (from, to))| *from < end && start < *to)
        .map(|(word, _)| word.rect)
        .collect();
    Some(if rects.is_empty() {
        vec![line.rect]
    } else {
        rects
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(words: &[&str]) -> RecognizedLine {
        RecognizedLine {
            text: words.join(" "),
            rect: [0.0, 0.0, 100.0, 10.0],
            words: words
                .iter()
                .enumerate()
                .map(|(index, text)| RecognizedWord {
                    text: (*text).to_owned(),
                    rect: [index as f64 * 20.0, 0.0, 18.0, 10.0],
                    stroke_ids: vec![format!("s{index}")],
                })
                .collect(),
        }
    }

    #[test]
    fn matches_mark_the_words_they_touch() {
        let line = line(&["Bernoulli", "Gleichung", "gilt"]);
        assert_eq!(
            line_match_rects(&line, "gleichung").unwrap(),
            vec![[20.0, 0.0, 18.0, 10.0]]
        );
        assert_eq!(line_match_rects(&line, "lli gle").unwrap().len(), 2);
        assert!(line_match_rects(&line, "euler").is_none());
    }

    #[test]
    fn stores_rebuildable_recognition_and_searches_it() {
        use crate::storage::{create_notebook, fixtures::snapshot, search_notebook};
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("notebook");
        create_notebook(&root, &snapshot()).unwrap();
        assert_eq!(stale_recognition_pages(&root).unwrap(), vec!["page-001"]);

        let ink = recognition_ink(&root, "page-001").unwrap();
        assert_eq!(ink.strokes.len(), 1);
        let recognition = |hash: &str| InkRecognition {
            engine: "test".into(),
            language: "de-DE".into(),
            ink_hash: hash.into(),
            lines: vec![line(&["Bernoulli", "Gleichung"])],
            drawings: Vec::new(),
        };
        // Ink that changed after it was read is not stored over.
        assert!(!store_recognition(&root, "page-001", recognition("old")).unwrap());
        assert!(store_recognition(&root, "page-001", recognition(&ink.ink_hash)).unwrap());
        assert!(stale_recognition_pages(&root).unwrap().is_empty());
        let stored = read_recognition(&root, "page-001").unwrap().unwrap();
        assert_eq!(stored.ink.lines[0].text, "Bernoulli Gleichung");

        let hits = search_notebook(&root, "gleichung").unwrap();
        let hit = hits.iter().find(|hit| hit.kind == "handwriting").unwrap();
        assert_eq!(hit.boxes.len(), 1);
        assert!(hit.boxes[0].x > 0.0 && hit.boxes[0].width > 0.0);

        // A hand-edited, unreadable file reads as absent and is rebuilt, never trusted.
        std::fs::write(root.join("recognition/page-001.json"), b"{").unwrap();
        assert!(read_recognition(&root, "page-001").unwrap().is_none());
        assert_eq!(stale_recognition_pages(&root).unwrap(), vec!["page-001"]);
        assert!(
            search_notebook(&root, "gleichung")
                .unwrap()
                .iter()
                .all(|hit| hit.kind != "handwriting")
        );
    }

    #[test]
    fn rejects_boxes_that_are_not_on_a_page() {
        let mut recognition = InkRecognition {
            engine: "test".into(),
            language: "en".into(),
            ink_hash: String::new(),
            lines: vec![line(&["a"])],
            drawings: Vec::new(),
        };
        assert!(validate_recognition(&recognition).is_ok());
        recognition.lines[0].words[0].rect[0] = f64::NAN;
        assert!(validate_recognition(&recognition).is_err());
    }
}
