//! Offline screen-corpus runner (`wealthytui screen-check`).
//!
//! Reads every PNG in a folder, runs the normal screen pipeline, and compares the tracked slots
//! with an expected JSON file. It never opens a database, never touches the network and never
//! writes stash data unless an explicit `--debug` folder is given.
//!
//! Expected format: `{"currency": {"Divine Orb": 1167}, "fragments": {...}}`. A tab can also be
//! keyed by its capture file stem. Untracked/unnamed slots are reported as unresolved counts but
//! are not part of `correct`/`wrong`, because there is no expected name to compare.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::screen::{ScreenReading, SlotStatus, scan_tab};

use super::debug::{DebugError, write_scan};

#[derive(Debug, thiserror::Error)]
pub enum CorpusError {
    #[error("could not list captures in {path}: {source}")]
    Captures {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("could not read expected counts from {path}: {source}")]
    Expected {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("could not parse expected counts {path}: {source}")]
    ExpectedJson {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("could not decode {path}: {source}")]
    Image {
        path: PathBuf,
        #[source]
        source: image::ImageError,
    },
    #[error("debug artifacts: {0}")]
    Debug(#[from] DebugError),
}

/// Options for one corpus run.
#[derive(Debug, Clone)]
pub struct CorpusOptions {
    pub captures: PathBuf,
    pub expected: Option<PathBuf>,
    pub debug: Option<PathBuf>,
}

/// The text the CLI prints, plus the totals used by tests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CorpusReport {
    pub text: String,
    pub files: usize,
    pub correct: usize,
    pub wrong: usize,
    pub unresolved: usize,
    pub extra: usize,
    pub errors: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Totals {
    correct: usize,
    wrong: usize,
    unresolved: usize,
    extra: usize,
}

/// Run the corpus and build the printable report.
pub fn run(options: &CorpusOptions, now: i64) -> Result<CorpusReport, CorpusError> {
    let mut files: Vec<PathBuf> = fs::read_dir(&options.captures)
        .map_err(|source| CorpusError::Captures {
            path: options.captures.clone(),
            source,
        })?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
        })
        .collect();
    files.sort();
    if files.is_empty() {
        return Err(CorpusError::Captures {
            path: options.captures.clone(),
            source: std::io::Error::other("no .png captures found"),
        });
    }

    let expected = expected_counts(options.expected.as_deref())?;
    let mut report = CorpusReport::default();
    let mut tab_totals: BTreeMap<String, Totals> = BTreeMap::new();
    let mut text = String::new();
    text.push_str(&format!("captures: {}\n", options.captures.display()));
    if let Some(path) = &options.expected {
        text.push_str(&format!("expected: {}\n", path.display()));
    }
    text.push('\n');

    for (index, path) in files.iter().enumerate() {
        report.files += 1;
        let frame = match image::open(path) {
            Ok(image) => image.to_rgb8(),
            Err(source) => {
                report.errors += 1;
                text.push_str(&format!(
                    "{}: error: {source}\n",
                    path.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.display().to_string())
                ));
                continue;
            }
        };
        let scan = scan_tab(&frame);
        if let Some(directory) = &options.debug {
            write_scan(directory, &frame, &scan, now + index as i64)?;
        }
        let reading = match scan.reading {
            Ok(reading) => reading,
            Err(error) => {
                report.errors += 1;
                text.push_str(&format!(
                    "{}: error: {error}\n",
                    path.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.display().to_string())
                ));
                continue;
            }
        };
        let key = reading.tab.clone();
        let totals = compare_capture(&reading, expected.get(&key), path, &mut text);
        report.correct += totals.correct;
        report.wrong += totals.wrong;
        report.unresolved += totals.unresolved;
        report.extra += totals.extra;
        let entry = tab_totals.entry(key).or_default();
        entry.correct += totals.correct;
        entry.wrong += totals.wrong;
        entry.unresolved += totals.unresolved;
        entry.extra += totals.extra;
    }

    text.push('\n');
    text.push_str("tab totals:\n");
    for (tab, totals) in &tab_totals {
        text.push_str(&format!(
            "  {tab:<20} correct {:>4}  wrong {:>3}  unresolved {:>3}  extra {:>3}\n",
            totals.correct, totals.wrong, totals.unresolved, totals.extra
        ));
    }
    text.push_str(&format!(
        "summary: files {}  correct {}  wrong {}  unresolved {}  extra {}  errors {}\n",
        report.files, report.correct, report.wrong, report.unresolved, report.extra, report.errors
    ));
    report.text = text;
    Ok(report)
}

fn expected_counts(
    path: Option<&Path>,
) -> Result<BTreeMap<String, BTreeMap<String, u32>>, CorpusError> {
    let Some(path) = path else {
        return Ok(BTreeMap::new());
    };
    let bytes = fs::read(path).map_err(|source| CorpusError::Expected {
        path: path.to_owned(),
        source,
    })?;
    serde_json::from_slice(&bytes).map_err(|source| CorpusError::ExpectedJson {
        path: path.to_owned(),
        source,
    })
}

fn compare_capture(
    reading: &ScreenReading,
    expected: Option<&BTreeMap<String, u32>>,
    path: &Path,
    text: &mut String,
) -> Totals {
    let file = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    let tracked: BTreeMap<&str, SlotStatus> = reading
        .slots
        .iter()
        .filter(|slot| slot.tracked)
        .filter_map(|slot| slot.name.as_deref().map(|name| (name, slot.status)))
        .collect();
    let unresolved: Vec<String> = reading
        .tracked_unresolved()
        .map(ScreenReading::slot_label)
        .collect();
    let mut totals = Totals {
        unresolved: unresolved.len(),
        ..Totals::default()
    };
    let mut details = String::new();

    if let Some(expected) = expected {
        for (name, wanted) in expected {
            match tracked.get(name.as_str()) {
                Some(SlotStatus::Read(quantity)) if quantity == wanted => totals.correct += 1,
                Some(SlotStatus::Read(quantity)) => {
                    totals.wrong += 1;
                    details.push_str(&format!(
                        "  wrong: {name} expected {wanted}, read {quantity}\n"
                    ));
                }
                Some(SlotStatus::Empty) if *wanted == 0 => totals.correct += 1,
                Some(SlotStatus::Empty) => {
                    totals.wrong += 1;
                    details.push_str(&format!("  wrong: {name} expected {wanted}, read empty\n"));
                }
                Some(SlotStatus::Unresolved(reason)) => {
                    // Already counted in `unresolved`; keep the reason next to it.
                    details.push_str(&format!("  unresolved: {name} ({})\n", reason.as_str()));
                }
                None => {
                    totals.wrong += 1;
                    details.push_str(&format!("  wrong: {name} is not a tracked slot\n"));
                }
            }
        }
        for (name, status) in &tracked {
            if expected.contains_key(*name) {
                continue;
            }
            if matches!(status, SlotStatus::Read(quantity) if *quantity > 0) {
                totals.extra += 1;
                details.push_str(&format!(
                    "  extra: {name} = {}\n",
                    status.quantity().unwrap_or(0)
                ));
            }
        }
    }

    let expectation = if expected.is_some() {
        format!(
            "correct {}  wrong {}  unresolved {}  extra {}",
            totals.correct, totals.wrong, totals.unresolved, totals.extra
        )
    } else {
        let read = tracked
            .values()
            .filter(|status| matches!(status, SlotStatus::Read(_)))
            .count();
        format!(
            "no expected counts (tracked read {read}, unresolved {})",
            totals.unresolved
        )
    };
    text.push_str(&format!(
        "{file}: tab={} recall={:.1}% detected {}/{}  {expectation}\n",
        reading.tab,
        reading.recall * 100.0,
        reading.detected,
        reading.cells
    ));
    text.push_str(&details);
    totals
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::fixtures::synthetic_tab;

    fn save(frame: &image::RgbImage, path: &Path) {
        frame.save(path).expect("save capture");
    }

    #[test]
    fn a_corpus_reports_correct_wrong_and_unresolved() {
        let directory = tempfile::tempdir().expect("tempdir");
        let captures = directory.path().join("captures");
        fs::create_dir_all(&captures).expect("captures");
        let (currency, expected) = synthetic_tab("currency");
        save(&currency, &captures.join("currency.png"));
        let (fragments, fragments_expected) = synthetic_tab("fragments");
        save(&fragments, &captures.join("fragments.png"));

        let mut wanted = BTreeMap::new();
        let currency_expected: BTreeMap<String, u32> = expected.iter().cloned().collect();
        let fragments_expected: BTreeMap<String, u32> =
            fragments_expected.iter().cloned().collect();
        wanted.insert("currency".to_owned(), currency_expected);
        wanted.insert("fragments".to_owned(), fragments_expected);
        // One expected value is deliberately wrong.
        wanted
            .get_mut("currency")
            .expect("currency")
            .insert("Orb of Transmutation".to_owned(), 99);
        let expected_path = directory.path().join("expected.json");
        fs::write(&expected_path, serde_json::to_vec(&wanted).expect("json")).expect("write");

        let report = run(
            &CorpusOptions {
                captures,
                expected: Some(expected_path),
                debug: None,
            },
            1,
        )
        .expect("corpus");
        assert_eq!(report.files, 2);
        assert_eq!(report.wrong, 1);
        assert_eq!(report.unresolved, 0);
        assert!(report.correct >= 36);
        assert!(report.text.contains("currency"), "{}", report.text);
        assert!(
            report.text.contains("Orb of Transmutation expected 99"),
            "{}",
            report.text
        );
    }

    #[test]
    fn an_unresolved_slot_is_counted_and_named() {
        let directory = tempfile::tempdir().expect("tempdir");
        let captures = directory.path().join("captures");
        fs::create_dir_all(&captures).expect("captures");
        let (mut frame, expected) = synthetic_tab("currency");
        for y in 57..70 {
            for x in 58..68 {
                frame.put_pixel(x, y, image::Rgb([240, 240, 240]));
            }
        }
        save(&frame, &captures.join("currency.png"));
        let wanted: BTreeMap<String, BTreeMap<String, u32>> =
            [("currency".to_owned(), expected.into_iter().collect())]
                .into_iter()
                .collect();
        let expected_path = directory.path().join("expected.json");
        fs::write(&expected_path, serde_json::to_vec(&wanted).expect("json")).expect("write");
        let report = run(
            &CorpusOptions {
                captures,
                expected: Some(expected_path),
                debug: None,
            },
            1,
        )
        .expect("corpus");
        assert_eq!(report.unresolved, 1);
        assert!(report.text.contains("unresolved: Orb of Transmutation"));
    }
}
