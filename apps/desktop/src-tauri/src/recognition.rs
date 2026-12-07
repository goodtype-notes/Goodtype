//! Handwriting transcription through Windows Ink and an optional math add-on (ADR 0040).
//!
//! The frontend sends a copy of the selected strokes in page points. Nothing here reads or writes
//! a notebook: a confirmed transcription becomes an ordinary
//! Typst block through the normal page commit, and the ink stays where it was.
//!
//! Text uses Windows Ink; math uses the optional offline add-on.

use serde::{Deserialize, Serialize};

mod latex;
pub(crate) mod math_process;

const MAX_STROKES: usize = 2_000;
const MAX_POINTS: usize = 200_000;
const MAX_COORDINATE_PT: f64 = 100_000.0;
const MAX_RECOGNIZER_NAME_CHARS: usize = 200;

/// Stroke polylines in page points, already through the stroke transform.
pub type Strokes = Vec<Vec<[f64; 2]>>;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    /// Installed handwriting recognizers, by their Windows display name. Empty means no text.
    pub recognizers: Vec<String>,
    pub math: crate::addons::ImporterStatus,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextRecognition {
    pub text: String,
}

/// Offline add-on proposal for review before insertion.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MathRecognition {
    /// Typst math content, without the surrounding `$`. Absent when the LaTeX could not be
    /// translated faithfully.
    pub typst: Option<String>,
    /// The first construct the translator refused, for the writer to see. Absent on success.
    pub unsupported: Option<String>,
    pub latex: String,
}

#[derive(Debug, Deserialize)]
pub struct InkSelection {
    strokes: Strokes,
}

fn validated(selection: InkSelection) -> Result<Strokes, String> {
    let strokes = selection.strokes;
    if strokes.is_empty() || strokes.len() > MAX_STROKES {
        return Err(format!("a transcription takes 1 to {MAX_STROKES} strokes"));
    }
    let points: usize = strokes.iter().map(Vec::len).sum();
    if points > MAX_POINTS {
        return Err(format!("a transcription takes at most {MAX_POINTS} points"));
    }
    let finite = strokes
        .iter()
        .flatten()
        .flatten()
        .all(|value| value.is_finite() && value.abs() <= MAX_COORDINATE_PT);
    if !finite {
        return Err("stroke coordinates must be finite page points".to_owned());
    }
    // A stroke without points has nothing to recognize and the native builders reject it.
    Ok(strokes
        .into_iter()
        .filter(|stroke| !stroke.is_empty())
        .collect())
}

#[cfg_attr(not(windows), allow(dead_code))]
fn origin(strokes: &Strokes) -> (f64, f64) {
    strokes
        .iter()
        .flatten()
        .fold((f64::INFINITY, f64::INFINITY), |(x, y), point| {
            (x.min(point[0]), y.min(point[1]))
        })
}

#[tauri::command]
pub async fn recognition_capabilities(
    app: tauri::AppHandle,
    importers: tauri::State<'_, crate::addons::Importers>,
) -> Result<Capabilities, String> {
    let math =
        crate::addons::importer_status(app, importers, crate::addons::recognize::MATH.id.into())
            .await?;
    let recognizers = tauri::async_runtime::spawn_blocking(native::capabilities)
        .await
        .map_err(|e| e.to_string())?;
    Ok(Capabilities { recognizers, math })
}

#[tauri::command]
pub async fn prepare_math_recognition(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        // A session install starts on explicit invocation, so prewarming never precedes a grant.
        if crate::addons::selection::is_session_math(&app) {
            return Ok(());
        }
        app.state::<math_process::MathProcess>().prepare(&app)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn recognize_ink_text(
    selection: InkSelection,
    recognizer: Option<String>,
) -> Result<TextRecognition, String> {
    let strokes = validated(selection)?;
    if recognizer
        .as_ref()
        .is_some_and(|name| name.chars().count() > MAX_RECOGNIZER_NAME_CHARS)
    {
        return Err("the recognizer name is too long".to_owned());
    }
    tauri::async_runtime::spawn_blocking(move || {
        native::recognize_text(&strokes, recognizer.as_deref())
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Where a recognition request comes from. A warm session worker never crosses notebooks or
/// switches between the writer's own panel and an assistant grant.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MathContext {
    pub root: String,
    pub page: goodtype_core::PageGeometry,
}

#[tauri::command]
pub async fn recognize_ink_math(
    app: tauri::AppHandle,
    selection: math_process::MathSelection,
    context: MathContext,
) -> Result<MathRecognition, String> {
    recognize_math(app, selection, context, "notebook").await
}

/// Shared by the panel and the read-only AI bridge transcription. Neither mutates the page.
pub async fn recognize_math(
    app: tauri::AppHandle,
    selection: math_process::MathSelection,
    context: MathContext,
    grant: &'static str,
) -> Result<MathRecognition, String> {
    selection.validate()?;
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        if let Some(result) = crate::addons::selection::session_math(
            &app,
            &selection,
            &context.page,
            grant,
            std::path::Path::new(&context.root),
        )? {
            // The addon translated in its own build; unsupported output carries the LaTeX only.
            return Ok(match result {
                Ok(typst) => MathRecognition {
                    typst: Some(typst),
                    unsupported: None,
                    latex: String::new(),
                },
                Err(latex) => MathRecognition {
                    typst: None,
                    unsupported: Some(String::new()),
                    latex,
                },
            });
        }
        let latex = app
            .state::<math_process::MathProcess>()
            .recognize(&app, selection)?;
        Ok(match latex::latex_to_typst(&latex) {
            Ok(typst) => MathRecognition {
                typst: Some(typst),
                unsupported: None,
                latex,
            },
            Err(unsupported) => MathRecognition {
                typst: None,
                unsupported: Some(unsupported),
                latex,
            },
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Whether the machine is saving energy. Background recognition never runs in a saver mode.
#[derive(Debug, Clone, Copy, Default)]
pub struct Power {
    pub on_battery: bool,
    pub saver: bool,
}

/// One step of background handwriting indexing (ADR 0056).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexStep {
    /// The page whose recognition was just stored.
    pub indexed: Option<String>,
    /// Pages still missing or stale after this step.
    pub remaining: usize,
    /// `saver` or `battery` when the step did nothing because of power; the caller waits.
    pub paused: Option<&'static str>,
}

/// Recognize at most one stale page, `prefer` first, and store it under `recognition/`. One page
/// per call keeps each step short, so the frontend can stop between pages the moment the pen
/// comes down. Reads the stored ink only; canonical files are never written.
#[tauri::command]
pub async fn index_handwriting(
    roots: tauri::State<'_, crate::workspace::AllowedRoots>,
    root: String,
    prefer: Option<String>,
    plugged_only: bool,
) -> Result<IndexStep, crate::notebook::NotebookError> {
    use crate::notebook::NotebookError;
    use goodtype_core::storage;
    crate::notebook::on_root(&roots, root, move |root| {
        let power = native::power();
        let paused = if power.saver {
            Some("saver")
        } else if plugged_only && power.on_battery {
            Some("battery")
        } else {
            None
        };
        let stale = storage::stale_recognition_pages(root)?;
        if paused.is_some() || stale.is_empty() {
            return Ok(IndexStep {
                indexed: None,
                remaining: stale.len(),
                paused,
            });
        }
        let page_id = prefer
            .filter(|page| stale.contains(page))
            .unwrap_or_else(|| stale[0].clone());
        let ink = storage::recognition_ink(root, &page_id)?;
        let (lines, drawings) = if ink.strokes.is_empty() {
            (Vec::new(), Vec::new())
        } else {
            native::analyze(&ink.strokes).map_err(NotebookError::other)?
        };
        let stored = storage::store_recognition(
            root,
            &page_id,
            storage::InkRecognition {
                engine: "windows-ink-analysis".into(),
                language: native::language(),
                ink_hash: ink.ink_hash,
                lines,
                drawings,
            },
        )?;
        Ok(IndexStep {
            indexed: stored.then_some(page_id),
            remaining: stale.len() - usize::from(stored),
            paused: None,
        })
    })
    .await
}

#[cfg(not(windows))]
mod native {
    use super::{Strokes, TextRecognition};
    pub fn capabilities() -> Vec<String> {
        Vec::new()
    }
    pub fn recognize_text(
        _strokes: &Strokes,
        _recognizer: Option<&str>,
    ) -> Result<TextRecognition, String> {
        Err("handwriting recognition is only available on Windows".into())
    }
    pub fn analyze(
        _strokes: &[goodtype_core::storage::RecognitionStroke],
    ) -> Result<
        (
            Vec<goodtype_core::storage::RecognizedLine>,
            Vec<goodtype_core::storage::RecognizedRegion>,
        ),
        String,
    > {
        Err("handwriting recognition is only available on Windows".into())
    }
    pub fn language() -> String {
        String::new()
    }
    pub fn power() -> super::Power {
        super::Power::default()
    }
}

#[cfg(windows)]
mod native {
    use super::{Strokes, TextRecognition, origin};
    use goodtype_core::storage::{RecognizedLine, RecognizedRegion, RecognizedWord};
    use windows::Foundation::Point;
    use windows::UI::Input::Inking::{
        InkRecognitionTarget, InkRecognizerContainer, InkStrokeBuilder, InkStrokeContainer,
    };
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
    use windows::core::HSTRING;
    const DIP_PER_PT: f64 = 96.0 / 72.0;
    const MARGIN_DIP: f64 = 10.0;

    /// Each recognition runs on its own thread with its own COM apartment, so neither the async
    /// runtime's pooled threads nor the UI thread inherit an apartment they did not ask for.
    fn on_com_thread<T: Send + 'static>(
        apartment: windows::Win32::System::Com::COINIT,
        work: impl FnOnce() -> windows::core::Result<T> + Send + 'static,
    ) -> Result<T, String> {
        // Windows ink analysis caches COM objects process-wide. If the multithreaded apartment
        // is torn down when a recognition thread exits, the next analysis crashes, so the
        // apartment is kept alive for the life of the process.
        static KEEP_MTA: std::sync::Once = std::sync::Once::new();
        KEEP_MTA.call_once(|| {
            // SAFETY: plain Win32 call; the cookie is deliberately never released.
            let _ = unsafe { windows::Win32::System::Com::CoIncrementMTAUsage() };
        });
        std::thread::spawn(move || unsafe {
            CoInitializeEx(None, apartment)
                .ok()
                .map_err(|error| error.message())?;
            // A WinRT error holds COM error info; it must become text and be released while the
            // apartment is still open, or releasing it afterwards crashes the process.
            let result = work().map_err(|error| error.message());
            CoUninitialize();
            result
        })
        .join()
        .map_err(|_| "the recognition thread stopped unexpectedly".to_owned())?
    }

    pub fn capabilities() -> Vec<String> {
        on_com_thread(COINIT_MULTITHREADED, || {
            let names = InkRecognizerContainer::new()?.GetRecognizers()?;
            names
                .into_iter()
                .map(|recognizer| Ok(recognizer.Name()?.to_string()))
                .collect::<windows::core::Result<Vec<_>>>()
        })
        .unwrap_or_default()
    }

    pub fn recognize_text(
        strokes: &Strokes,
        recognizer: Option<&str>,
    ) -> Result<TextRecognition, String> {
        let strokes = strokes.clone();
        let recognizer = recognizer.map(str::to_owned);
        on_com_thread(COINIT_MULTITHREADED, move || {
            let engine = InkRecognizerContainer::new()?;
            if let Some(name) = recognizer {
                let wanted = HSTRING::from(name);
                if let Some(found) = engine
                    .GetRecognizers()?
                    .into_iter()
                    .find(|candidate| candidate.Name().is_ok_and(|n| n == wanted))
                {
                    engine.SetDefaultRecognizer(&found)?;
                }
            }
            let (left, top) = origin(&strokes);
            let builder = InkStrokeBuilder::new()?;
            let container = InkStrokeContainer::new()?;
            for stroke in &strokes {
                let points: Vec<Point> = stroke
                    .iter()
                    .map(|point| Point {
                        X: (MARGIN_DIP + (point[0] - left) * DIP_PER_PT) as f32,
                        Y: (MARGIN_DIP + (point[1] - top) * DIP_PER_PT) as f32,
                    })
                    .collect();
                container.AddStroke(
                    &builder.CreateStroke(&windows_collections::IIterable::from(points))?,
                )?;
            }
            let segments = engine
                .RecognizeAsync(&container, InkRecognitionTarget::All)?
                .get()?;
            let mut words = Vec::new();
            for segment in segments {
                if let Ok(best) = segment.GetTextCandidates()?.GetAt(0) {
                    words.push(best.to_string());
                }
            }
            Ok(TextRecognition {
                text: words.join(" "),
            })
        })
    }

    /// Whole-page layout analysis: Windows splits ink into written lines of words and drawings,
    /// so sketches never pose as text. Boxes come back in page points; stroke ids are ours.
    pub fn analyze(
        strokes: &[goodtype_core::storage::RecognitionStroke],
    ) -> Result<(Vec<RecognizedLine>, Vec<RecognizedRegion>), String> {
        use std::collections::HashMap;
        use windows::UI::Input::Inking::Analysis::{
            IInkAnalysisNode, InkAnalysisInkWord, InkAnalysisNodeKind, InkAnalyzer,
        };
        use windows::core::Interface;
        let strokes = strokes.to_vec();
        on_com_thread(COINIT_MULTITHREADED, move || {
            let polylines: Strokes = strokes.iter().map(|stroke| stroke.points.clone()).collect();
            let (left, top) = origin(&polylines);
            let builder = InkStrokeBuilder::new()?;
            let analyzer = InkAnalyzer::new()?;
            let mut ids = HashMap::new();
            for stroke in &strokes {
                let points: Vec<Point> = stroke
                    .points
                    .iter()
                    .map(|point| Point {
                        X: (MARGIN_DIP + (point[0] - left) * DIP_PER_PT) as f32,
                        Y: (MARGIN_DIP + (point[1] - top) * DIP_PER_PT) as f32,
                    })
                    .collect();
                let native = builder.CreateStroke(&windows_collections::IIterable::from(points))?;
                ids.insert(native.Id()?, stroke.id.clone());
                analyzer.AddDataForStroke(&native)?;
            }
            analyzer.AnalyzeAsync()?.get()?;
            let to_page = |r: windows::Foundation::Rect| {
                [
                    (f64::from(r.X) - MARGIN_DIP) / DIP_PER_PT + left,
                    (f64::from(r.Y) - MARGIN_DIP) / DIP_PER_PT + top,
                    f64::from(r.Width) / DIP_PER_PT,
                    f64::from(r.Height) / DIP_PER_PT,
                ]
            };
            let stroke_ids = |node: &IInkAnalysisNode| -> windows::core::Result<Vec<String>> {
                Ok(node
                    .GetStrokeIds()?
                    .into_iter()
                    .filter_map(|id| ids.get(&id).cloned())
                    .collect())
            };
            let root = analyzer.AnalysisRoot()?;
            let mut lines = Vec::new();
            for node in root.FindNodes(InkAnalysisNodeKind::Line)? {
                let mut words = Vec::new();
                for child in node.Children()? {
                    if child.Kind()? != InkAnalysisNodeKind::InkWord {
                        continue;
                    }
                    let word: InkAnalysisInkWord = child.cast()?;
                    let text = word.RecognizedText()?.to_string();
                    if text.trim().is_empty() {
                        continue;
                    }
                    words.push(RecognizedWord {
                        text,
                        rect: to_page(child.BoundingRect()?),
                        stroke_ids: stroke_ids(&child)?,
                    });
                }
                if words.is_empty() {
                    continue;
                }
                // Built from the words, so a search match maps back onto word boxes exactly.
                let text = words
                    .iter()
                    .map(|word| word.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                lines.push(RecognizedLine {
                    text,
                    rect: to_page(node.BoundingRect()?),
                    words,
                });
            }
            let mut drawings = Vec::new();
            for node in root.FindNodes(InkAnalysisNodeKind::InkDrawing)? {
                drawings.push(RecognizedRegion {
                    rect: to_page(node.BoundingRect()?),
                    stroke_ids: stroke_ids(&node)?,
                });
            }
            Ok((lines, drawings))
        })
    }

    /// The user's locale, which is what selects the Windows handwriting recognizer.
    pub fn language() -> String {
        use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
        let mut buffer = [0u16; 85];
        // SAFETY: the buffer and its length are passed together; the call writes at most that.
        let written = unsafe { GetUserDefaultLocaleName(buffer.as_mut_ptr(), buffer.len() as i32) };
        if written <= 1 {
            return String::new();
        }
        String::from_utf16_lossy(&buffer[..written as usize - 1])
    }

    /// Battery saver or Energy saver is on. Background recognition waits while it is.
    pub fn power() -> super::Power {
        use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
        let mut status: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
        // SAFETY: a plain out-parameter struct owned by this frame.
        if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
            return super::Power::default();
        }
        super::Power {
            on_battery: status.ACLineStatus == 0,
            saver: status.SystemStatusFlag == 1,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    /// Needs an installed Windows handwriting recognizer: `cargo test -- --ignored native_text`.
    #[test]
    #[ignore = "depends on the recognizers installed on this Windows machine"]
    fn native_text_recognizes_synthetic_digits() {
        let capabilities = native::capabilities();
        assert!(
            !capabilities.is_empty(),
            "no handwriting recognizer installed"
        );
        // "1", then "7": vertical bar; bar with a top stroke. Page points, roughly 20pt tall.
        let strokes: Strokes = vec![
            (0..=20).map(|i| [10.0, 10.0 + f64::from(i)]).collect(),
            (0..=10)
                .map(|i| [24.0 + f64::from(i), 10.0])
                .chain((0..=20).map(|i| [34.0 - f64::from(i) * 0.4, 10.0 + f64::from(i)]))
                .collect(),
        ];
        let ink: Vec<_> = strokes
            .iter()
            .enumerate()
            .map(
                |(index, points)| goodtype_core::storage::RecognitionStroke {
                    id: format!("stroke-{index}"),
                    points: points.clone(),
                },
            )
            .collect();
        let (lines, _) = native::analyze(&ink).expect("ink analysis");
        eprintln!("analysis {lines:?}, language {:?}", native::language());
        let words = lines.iter().flat_map(|line| &line.words);
        assert!(words.clone().all(|word| !word.stroke_ids.is_empty()));
        assert!(
            words
                .flat_map(|word| &word.stroke_ids)
                .all(|id| id.starts_with("stroke-"))
        );
        let result = native::recognize_text(&strokes, None).expect("text recognition");
        eprintln!("recognizers {:?}, text {:?}", capabilities, result.text);
        assert!(!result.text.trim().is_empty());
    }

    /// Indexes a real notebook end to end and prints what search would find. Point it at a copy:
    /// `GOODTYPE_INDEX_NOTEBOOK=<dir> cargo test -- --ignored --nocapture indexes_a_real_notebook`.
    #[test]
    #[ignore = "needs a notebook copy in GOODTYPE_INDEX_NOTEBOOK"]
    fn indexes_a_real_notebook() {
        use goodtype_core::storage;
        let Ok(root) = std::env::var("GOODTYPE_INDEX_NOTEBOOK") else {
            return;
        };
        let root = std::path::PathBuf::from(root);
        let stale = storage::stale_recognition_pages(&root).unwrap();
        eprintln!("stale pages: {stale:?}");
        for page in &stale {
            let started = std::time::Instant::now();
            let ink = storage::recognition_ink(&root, page).unwrap();
            let (lines, drawings) = native::analyze(&ink.strokes).unwrap();
            let elapsed = started.elapsed();
            let text: Vec<_> = lines.iter().map(|line| line.text.as_str()).collect();
            eprintln!(
                "{page}: {} strokes, {} lines, {} drawings, {elapsed:?}\n  {}",
                ink.strokes.len(),
                lines.len(),
                drawings.len(),
                text.join("\n  ")
            );
            let stored = storage::store_recognition(
                &root,
                page,
                storage::InkRecognition {
                    engine: "windows-ink-analysis".into(),
                    language: native::language(),
                    ink_hash: ink.ink_hash,
                    lines,
                    drawings,
                },
            )
            .unwrap();
            assert!(stored);
        }
        assert!(storage::stale_recognition_pages(&root).unwrap().is_empty());
        if let Ok(query) = std::env::var("GOODTYPE_INDEX_QUERY") {
            for hit in storage::search_notebook(&root, &query).unwrap() {
                eprintln!(
                    "hit p{} {} {:?} {:?}",
                    hit.page_number, hit.kind, hit.excerpt, hit.boxes
                );
            }
        }
    }

    #[test]
    fn rejects_unbounded_ink() {
        assert!(
            validated(InkSelection {
                strokes: Vec::new()
            })
            .is_err()
        );
        assert!(
            validated(InkSelection {
                strokes: vec![vec![[f64::NAN, 0.0]]]
            })
            .is_err()
        );
        assert!(
            validated(InkSelection {
                strokes: vec![vec![[0.0, 0.0]; MAX_POINTS + 1]]
            })
            .is_err()
        );
        assert_eq!(
            validated(InkSelection {
                strokes: vec![vec![[1.0, 2.0]], Vec::new()]
            })
            .map(|s| s.len()),
            Ok(1)
        );
    }
}
