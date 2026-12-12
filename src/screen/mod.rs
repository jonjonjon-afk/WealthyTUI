//! Temporary Path of Exile 2 screen reader.
//!
//! The official PoE2 stash realm is still unavailable (HTTP 404 on 2026-11-28), so this module reads
//! the fixed premium stash tabs from the game window instead. It is deliberately narrow:
//!
//! - the ten fixed tabs the user owns, at 2560x1440 and 100% UI scale (the calibration the user
//!   has); Expedition/Breach/Abyss and the paged tabs are out of scope;
//! - manual reads only (the TUI's Sync action), no background watcher;
//! - no input injection and no game-memory access — a screenshot and a digit atlas;
//! - the variable/general slots the user does not want counted are marked `tracked: false`;
//! - an unreadable count is reported as unknown, never guessed.
//!
//! Vision is pure (`layout`, `digits`); capture is behind a trait (`capture`). The provider lives in
//! `providers::screen` and only translates a [`ScreenReading`] into [`crate::model::StashData`].

pub mod assets;
pub mod capture;
pub mod corpus;
pub mod debug;
pub mod digits;
pub mod error;
pub mod layout;
mod scale;

use image::{RgbImage, imageops};

pub use capture::{Capture, CaptureError, FixtureCapture, GameWindowCapture, StaticCapture};
pub use error::ScreenError;
use layout::Layout;
pub use scale::Scale;

/// Why one slot could not be counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnresolvedReason {
    /// No detected frame cell at or near the predicted slot.
    CellNotFound,
    /// The count region falls outside the captured frame.
    RegionOutOfFrame,
    /// A stackable slot looks filled but paints no digits.
    NoGlyphs,
    /// The best digit score is below the confidence threshold.
    LowScore,
    /// The best digit is not enough ahead of the runner-up.
    LowMargin,
    /// A glyph touches the count region's edge or is merged with nearby art.
    Clipped,
    /// Two nearby count-region offsets read different numbers.
    AmbiguousOffset,
    /// More than six glyphs were found.
    TooManyGlyphs,
    /// The glyphs did not parse as a `u32` count.
    InvalidCount,
}

impl UnresolvedReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CellNotFound => "cell_not_found",
            Self::RegionOutOfFrame => "region_out_of_frame",
            Self::NoGlyphs => "no_glyphs",
            Self::LowScore => "low_score",
            Self::LowMargin => "low_margin",
            Self::Clipped => "clipped",
            Self::AmbiguousOffset => "ambiguous_offset",
            Self::TooManyGlyphs => "too_many_glyphs",
            Self::InvalidCount => "invalid_count",
        }
    }
}

/// The result of reading one layout slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotStatus {
    Read(u32),
    Empty,
    Unresolved(UnresolvedReason),
}

impl SlotStatus {
    /// `Some(0)` for an empty slot, `None` for an unresolved count.
    pub fn quantity(self) -> Option<u32> {
        match self {
            Self::Read(quantity) => Some(quantity),
            Self::Empty => Some(0),
            Self::Unresolved(_) => None,
        }
    }

    pub fn is_unresolved(self) -> bool {
        matches!(self, Self::Unresolved(_))
    }
}

/// One slot after a read, including the variable/unnamed slots.
#[derive(Debug, Clone, PartialEq)]
pub struct SlotReading {
    /// Slot offset in the layout fingerprint.
    pub offset: [i32; 2],
    pub name: Option<String>,
    /// Whether the app prices this slot (the fixed, named slots).
    pub tracked: bool,
    pub status: SlotStatus,
    /// Native top-left of the count region's cell (snapped or predicted).
    pub cell: [i32; 2],
    /// Native top-left predicted by the refined registration.
    pub predicted: [i32; 2],
    /// Whether the slot's own frame cell was detected.
    pub detected: bool,
    /// Glyph-shaped components found in the count region.
    pub glyphs: usize,
    /// White mask, retained for `--screen-debug`.
    pub mask: Option<digits::WhiteMask>,
    /// Best and runner-up digit scores when classification failed.
    pub scores: Option<[f64; 2]>,
}

/// A layout that scored against this frame, for the debug report.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutCandidate {
    pub tab: String,
    pub recall: f64,
    pub inliers: usize,
    pub shift: [i32; 2],
}

/// The result of one frame attempt, including enough information to explain a rejection.
#[derive(Debug, Clone)]
pub struct Scan {
    pub reading: Result<ScreenReading, ScreenError>,
    pub scale: Option<Scale>,
    /// Detected cell top-left corners in native pixels.
    pub detected: Vec<[i32; 2]>,
    /// Layout candidates, best first.
    pub candidates: Vec<LayoutCandidate>,
}

/// A complete observation of one fixed tab.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenReading {
    /// Stable layout key (`currency`, `fragments`, …).
    pub tab: String,
    pub display_name: String,
    pub category: String,
    pub kind: Option<String>,
    pub colour: Option<String>,
    /// Stable position of the tab in the screen source's chip order.
    pub position: u32,
    /// Cells in the layout, including the variable/general slots.
    pub cells: usize,
    /// Frame cells actually detected in this frame.
    pub detected: usize,
    /// Signature recall, 0..=1.
    pub recall: f64,
    /// Refined registration shift in reference pixels.
    pub shift: [i32; 2],
    /// Calibration factor used for this reading.
    pub scale: f64,
    /// Every layout slot, tracked and untracked.
    pub slots: Vec<SlotReading>,
    /// Variable/general slots that are intentionally not counted.
    pub untracked: usize,
    /// Tracked slots whose count could not be read.
    pub unreadable: usize,
    /// Untracked slots that look filled with a readable non-zero count.
    pub untracked_filled: usize,
    /// Detected cell top-left corners in native pixels.
    pub detected_cells: Vec<[i32; 2]>,
}

impl ScreenReading {
    pub fn tracked_total(&self) -> usize {
        self.slots.iter().filter(|slot| slot.tracked).count()
    }

    pub fn tracked_unresolved(&self) -> impl Iterator<Item = &SlotReading> {
        self.slots
            .iter()
            .filter(|slot| slot.tracked && slot.status.is_unresolved())
    }

    /// A short, human-readable slot label for warnings.
    pub fn slot_label(slot: &SlotReading) -> String {
        slot.name
            .clone()
            .unwrap_or_else(|| format!("slot {},{}", slot.offset[0], slot.offset[1]))
    }
}

/// Read whichever supported fixed tab is open in one frame.
///
/// A live game window at 100% UI scale is 2560x1440 (2K) or 3840x2160 (4K); any other window size
/// fails with a typed error. Cropped frames (the `--screen-fixture` path and tests) are not full
/// windows, so the calibrated scales are tried in turn when the height does not identify one.
pub fn read_tab(frame: &RgbImage) -> Result<ScreenReading, ScreenError> {
    scan_tab(frame).reading
}

/// The full attempt, including detected cells and layout candidates for `--screen-debug`.
pub fn scan_tab(frame: &RgbImage) -> Scan {
    if frame.width() < 900 || frame.height() < 720 {
        return Scan {
            reading: Err(ScreenError::TooSmall {
                width: frame.width(),
                height: frame.height(),
            }),
            scale: None,
            detected: Vec::new(),
            candidates: Vec::new(),
        };
    }
    if let Some(scale) = Scale::for_frame(frame.height()) {
        return scan_tab_at(frame, scale);
    }
    let mut best: Option<Scan> = None;
    for scale in Scale::supported() {
        let scan = scan_tab_at(frame, scale);
        if scan.reading.is_ok() {
            return scan;
        }
        let not_visible = matches!(&scan.reading, Err(ScreenError::NotVisible { .. }));
        if !not_visible {
            return scan;
        }
        let score = scan
            .candidates
            .first()
            .map_or(0.0, |candidate| candidate.recall);
        let best_score = best
            .as_ref()
            .and_then(|candidate| candidate.candidates.first())
            .map_or(-1.0, |candidate| candidate.recall);
        if score > best_score {
            best = Some(scan);
        }
    }
    let mut scan = best.unwrap_or_else(|| Scan {
        reading: Err(ScreenError::NotVisible { recall: 0 }),
        scale: None,
        detected: Vec::new(),
        candidates: Vec::new(),
    });
    scan.reading = Err(ScreenError::UnsupportedScale {
        width: frame.width(),
        height: frame.height(),
    });
    scan
}

/// Read a frame at an explicit calibration scale. Used by the 4K tests, which build a synthetic
/// capture that is not a full game window.
pub fn read_tab_at(frame: &RgbImage, scale: Scale) -> Result<ScreenReading, ScreenError> {
    scan_tab_at(frame, scale).reading
}

/// The full attempt at one explicit scale.
pub fn scan_tab_at(frame: &RgbImage, scale: Scale) -> Scan {
    if frame.width() < 900 || frame.height() < 720 {
        return Scan {
            reading: Err(ScreenError::TooSmall {
                width: frame.width(),
                height: frame.height(),
            }),
            scale: Some(scale),
            detected: Vec::new(),
            candidates: Vec::new(),
        };
    }
    let (layouts, frames, atlas) =
        match (assets::layouts(), assets::frames(), assets::digit_atlas()) {
            (Ok(layouts), Ok(frames), Ok(atlas)) => (layouts, frames, atlas),
            (Err(error), _, _) | (_, Err(error), _) | (_, _, Err(error)) => {
                return Scan {
                    reading: Err(error),
                    scale: Some(scale),
                    detected: Vec::new(),
                    candidates: Vec::new(),
                };
            }
        };

    let gray = image::DynamicImage::ImageRgb8(frame.clone()).to_luma8();
    // Frame detection and the layout fingerprints are in reference (1440p) pixels. At 4K the
    // window is exactly 1.5x the calibration, so detect on a reference-size copy and scale the
    // resulting cell coordinates back to native pixels for the count reader.
    let detection = if scale == Scale::REFERENCE {
        gray
    } else {
        let (width, height) = scale.reference_size(frame.width(), frame.height());
        imageops::resize(&gray, width, height, imageops::FilterType::Triangle)
    };

    // Most fixed tabs use the 92 px ring. Try that alone first; only fall back to all three ring
    // styles when no layout matches (the essence tab uses the 85 px ring).
    let primary = match assets::frame("currency") {
        Ok(primary) => primary,
        Err(error) => {
            return Scan {
                reading: Err(error),
                scale: Some(scale),
                detected: Vec::new(),
                candidates: Vec::new(),
            };
        }
    };
    let mut cells = layout::detect_cells(std::slice::from_ref(primary), &detection);
    let mut ranked = rank_layouts(layouts, &cells);
    if ranked
        .first()
        .is_none_or(|(_, matched)| matched.recall + f64::EPSILON < layout::MIN_RECALL)
    {
        cells = layout::detect_cells(frames, &detection);
        ranked = rank_layouts(layouts, &cells);
    }
    let candidates = candidates(&ranked);
    let detected = cells
        .iter()
        .map(|&(x, y)| [scale.coord(x), scale.coord(y)])
        .collect();
    let (layout, matched) = match choose_layout(&ranked) {
        Ok(choice) => choice,
        Err(error) => {
            return Scan {
                reading: Err(error),
                scale: Some(scale),
                detected,
                candidates,
            };
        }
    };

    let mut slots = Vec::with_capacity(layout.slots.len());
    let mut unreadable = 0;
    let mut untracked_filled = 0;
    for (offset, definition) in layout.parsed_slots() {
        let predicted = [offset[0] + matched.shift.0, offset[1] + matched.shift.1];
        let (cell, detected_here) = nearest_cell(&cells, predicted);
        let cell_native = [scale.coord(cell[0]), scale.coord(cell[1])];
        let outcome = digits::read_count_at_detailed(
            frame,
            cell_native[0],
            cell_native[1],
            atlas,
            layout.stackable,
            scale,
        );
        let mut status = match outcome.status {
            digits::CountStatus::Read(quantity) => SlotStatus::Read(quantity),
            digits::CountStatus::Empty => SlotStatus::Empty,
            digits::CountStatus::Unresolved(reason) => SlotStatus::Unresolved(reason),
        };
        if !detected_here {
            status = match status {
                // A missing frame on a stackable tab can still be a darkened empty slot with its
                // faint ghost art. A bright cover/tooltip does not look empty and stays unresolved.
                SlotStatus::Empty
                    if layout.stackable
                        && digits::cell_looks_empty(
                            frame,
                            cell_native[0],
                            cell_native[1],
                            scale,
                        ) =>
                {
                    SlotStatus::Empty
                }
                // The slot's frame is missing, so a blank count region is not evidence of an
                // empty slot. Only a positively read count survives here.
                SlotStatus::Empty => SlotStatus::Unresolved(UnresolvedReason::CellNotFound),
                // A unique item with no painted count is only `1` when its cell was seen.
                SlotStatus::Read(1) if !layout.stackable && outcome.diagnostics.glyphs == 0 => {
                    SlotStatus::Unresolved(UnresolvedReason::CellNotFound)
                }
                other => other,
            };
        }
        if definition.tracked && status.is_unresolved() {
            unreadable += 1;
        }
        if !definition.tracked && matches!(status, SlotStatus::Read(quantity) if quantity > 0) {
            untracked_filled += 1;
        }
        slots.push(SlotReading {
            offset,
            name: definition.name.clone(),
            tracked: definition.tracked,
            status,
            cell: cell_native,
            predicted: [scale.coord(predicted[0]), scale.coord(predicted[1])],
            detected: detected_here,
            glyphs: outcome.diagnostics.glyphs,
            mask: outcome.diagnostics.mask,
            scores: outcome.diagnostics.scores,
        });
    }

    let reading = ScreenReading {
        tab: layout.name.clone(),
        display_name: layout.display_name.clone(),
        category: layout.category.clone(),
        kind: layout.kind.clone(),
        colour: layout.colour.clone(),
        position: layouts
            .iter()
            .position(|candidate| candidate.name == layout.name)
            .unwrap_or(0) as u32,
        cells: layout.signature.len(),
        detected: cells.len(),
        recall: matched.recall,
        shift: [matched.shift.0, matched.shift.1],
        scale: scale.factor(),
        slots,
        untracked: layout.untracked_slots().count(),
        unreadable,
        untracked_filled,
        detected_cells: candidates_detected(&cells, scale),
    };
    Scan {
        reading: Ok(reading),
        scale: Some(scale),
        detected,
        candidates,
    }
}

fn candidates_detected(cells: &[(i32, i32)], scale: Scale) -> Vec<[i32; 2]> {
    cells
        .iter()
        .map(|&(x, y)| [scale.coord(x), scale.coord(y)])
        .collect()
}

fn rank_layouts<'a>(
    layouts: &'a [Layout],
    cells: &[(i32, i32)],
) -> Vec<(&'a Layout, layout::LayoutMatch)> {
    let mut ranked: Vec<(&Layout, layout::LayoutMatch)> = layouts
        .iter()
        .filter_map(|candidate| {
            layout::match_layout(cells, candidate).map(|matched| (candidate, matched))
        })
        .collect();
    ranked.sort_by(|(left_layout, left), (right_layout, right)| {
        right
            .inliers
            .cmp(&left.inliers)
            .then_with(|| right.recall.total_cmp(&left.recall))
            .then_with(|| {
                right_layout
                    .signature
                    .len()
                    .cmp(&left_layout.signature.len())
            })
    });
    ranked
}

fn candidates(ranked: &[(&Layout, layout::LayoutMatch)]) -> Vec<LayoutCandidate> {
    ranked
        .iter()
        .take(6)
        .map(|(layout, matched)| LayoutCandidate {
            tab: layout.name.clone(),
            recall: matched.recall,
            inliers: matched.inliers,
            shift: [matched.shift.0, matched.shift.1],
        })
        .collect()
}

/// Pick the layout with the most inliers; report a near-tie instead of guessing.
fn choose_layout<'a>(
    ranked: &[(&'a Layout, layout::LayoutMatch)],
) -> Result<(&'a Layout, layout::LayoutMatch), ScreenError> {
    let Some((layout, best)) = ranked.first().copied() else {
        return Err(ScreenError::NotVisible { recall: 0 });
    };
    if best.recall + f64::EPSILON < layout::MIN_RECALL {
        return Err(ScreenError::NotVisible {
            recall: (best.recall * 100.0).round() as u8,
        });
    }
    if let Some((second_layout, second)) = ranked.get(1) {
        let close = second.recall + f64::EPSILON >= layout::MIN_RECALL
            && second.inliers + 1 >= best.inliers
            && (best.recall - second.recall).abs() <= 0.02;
        if close {
            return Err(ScreenError::AmbiguousLayout {
                first: layout.name.clone(),
                second: second_layout.name.clone(),
                recall: (best.recall * 100.0).round() as u8,
            });
        }
    }
    Ok((layout, best))
}

/// The nearest detected cell within the match tolerance, or the refined prediction.
fn nearest_cell(cells: &[(i32, i32)], predicted: [i32; 2]) -> ([i32; 2], bool) {
    let mut best: Option<([i32; 2], i32)> = None;
    for &(x, y) in cells {
        let distance = (x - predicted[0]).abs().max((y - predicted[1]).abs());
        if distance <= layout::MATCH_TOLERANCE
            && best.is_none_or(|(_, previous)| distance < previous)
        {
            best = Some(([x, y], distance));
        }
    }
    best.map_or((predicted, false), |(cell, _)| (cell, true))
}

#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;
    use image::{Rgb, imageops};

    /// A deterministic stand-in for one tab's screenshot: the real frame ring, a navy interior for
    /// tracked slots and real digit glyph shapes. The expected counts are chosen by the caller.
    pub(crate) fn synthetic_tab(key: &str) -> (RgbImage, Vec<(String, u32)>) {
        let layout = assets::layout(key).expect("layout");
        let frame = assets::frame(layout.frame.as_deref().unwrap_or("currency")).expect("frame");
        let native = assets::native_digits().expect("native digits");
        let origin = (40i64, 40i64);
        let mut canvas = RgbImage::from_pixel(1100, 1200, Rgb([7, 7, 7]));

        for offset in &layout.signature {
            let x = origin.0 + i64::from(offset[0]);
            let y = origin.1 + i64::from(offset[1]);
            for py in 0..frame.height {
                for px in 0..frame.width {
                    let value = frame.image.get_pixel(px, py).0[0];
                    if value > 0 {
                        canvas.put_pixel(
                            (x as u32) + px,
                            (y as u32) + py,
                            Rgb([value, value, value]),
                        );
                    }
                }
            }
        }

        // Every slot, including the untracked variable/general ones, has a dark interior in the
        // real game. Paint it so the frame ring is not mistaken for a digit fragment.
        for (offset, _) in layout.parsed_slots() {
            let cell_x = origin.0 as u32 + offset[0] as u32;
            let cell_y = origin.1 as u32 + offset[1] as u32;
            for py in 12..70 {
                for px in 12..70 {
                    canvas.put_pixel(cell_x + px, cell_y + py, Rgb([12, 11, 10]));
                }
            }
        }

        let mut expected = Vec::new();
        for (index, (offset, name)) in layout.tracked_slots().enumerate() {
            let cell_x = origin.0 as u32 + offset[0] as u32;
            let cell_y = origin.1 as u32 + offset[1] as u32;
            // Stay inside the smallest cell pitch (essence frames are 85 px on a 72 px grid) so
            // the navy interior never paints over the neighbouring frame ring.
            for py in 12..70 {
                for px in 12..70 {
                    canvas.put_pixel(cell_x + px, cell_y + py, Rgb([8, 7, 20]));
                }
            }
            let value = (index as u32 + 1) * 3;
            let mut x = cell_x + 18;
            for character in value.to_string().chars() {
                let digit = character.to_digit(10).expect("digit");
                let glyph = imageops::crop_imm(native, digit * 14, 0, 14, 16).to_image();
                for gy in 0..glyph.height() {
                    for gx in 0..glyph.width() {
                        let shade = glyph.get_pixel(gx, gy).0[0];
                        if shade > 0 {
                            canvas.put_pixel(x + gx, cell_y + 17 + gy, Rgb([shade, shade, shade]));
                        }
                    }
                }
                x += tight_width(&glyph) + 1;
            }
            expected.push((name.to_owned(), value));
        }
        (canvas, expected)
    }

    fn tight_width(glyph: &image::GrayImage) -> u32 {
        let mut right = 0;
        for x in 0..glyph.width() {
            if (0..glyph.height()).any(|y| glyph.get_pixel(x, y).0[0] > 0) {
                right = x + 1;
            }
        }
        right
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::synthetic_tab;
    use super::*;
    use image::Rgb;

    const TABS: &[&str] = &[
        "currency",
        "fragments",
        "essence",
        "delirium",
        "ritual",
        "socketables_runes",
        "socketables_kalguuran",
        "socketables_soulcores",
        "socketables_idols",
        "socketables_augments",
    ];

    #[test]
    fn synthetic_currency_reads_every_fixed_slot() {
        let (frame, expected) = synthetic_tab("currency");
        let reading = read_tab(&frame).expect("read");
        assert_eq!(reading.tab, "currency");
        assert_eq!(reading.cells, 52);
        assert!(reading.detected >= 40, "detected {}", reading.detected);
        assert!(
            reading.recall >= layout::MIN_RECALL,
            "recall {}",
            reading.recall
        );
        assert_eq!(reading.untracked, 15);
        assert_eq!(reading.unreadable, 0);
        assert_eq!(reading.slots.len(), reading.cells);
        let actual: std::collections::BTreeMap<_, _> = reading
            .slots
            .into_iter()
            .filter(|slot| slot.tracked)
            .filter_map(|slot| slot.name.map(|name| (name, slot.status.quantity())))
            .collect();
        assert_eq!(actual.len(), expected.len());
        for (name, value) in expected {
            assert_eq!(actual.get(&name), Some(&Some(value)), "{name}");
        }
    }

    #[test]
    fn every_supported_layout_is_recognised_and_read() {
        for key in TABS {
            let (frame, expected) = synthetic_tab(key);
            let reading = read_tab(&frame).unwrap_or_else(|error| panic!("{key}: {error}"));
            assert_eq!(reading.tab, *key);
            assert!(reading.recall >= layout::MIN_RECALL, "{key} recall");
            assert_eq!(reading.unreadable, 0, "{key}");
            let actual: std::collections::BTreeMap<_, _> = reading
                .slots
                .into_iter()
                .filter(|slot| slot.tracked)
                .filter_map(|slot| slot.name.map(|name| (name, slot.status.quantity())))
                .collect();
            assert_eq!(actual.len(), expected.len(), "{key}");
            for (name, value) in expected {
                assert_eq!(actual.get(&name), Some(&Some(value)), "{key}: {name}");
            }
        }
    }

    #[test]
    fn the_reading_carries_the_layout_metadata() {
        let (frame, _) = synthetic_tab("socketables_kalguuran");
        let reading = read_tab(&frame).expect("read");
        assert_eq!(reading.display_name, "Kalguuran Runes");
        assert_eq!(reading.category, "Runes");
        assert_eq!(reading.kind.as_deref(), Some("RunesStash"));
        assert_eq!(reading.colour.as_deref(), Some("#b06ad9"));
    }

    #[test]
    fn an_empty_unique_tab_reads_zero_for_every_slot() {
        // Ancient Augments is a unique-item tab: an empty fixed slot is ghost art, not one item.
        let (mut frame, _) = synthetic_tab("socketables_augments");
        let layout = assets::layout("socketables_augments").expect("layout");
        for (offset, _) in layout.tracked_slots() {
            let (x, y) = (40 + offset[0] as u32, 40 + offset[1] as u32);
            for py in 12..70 {
                for px in 12..70 {
                    frame.put_pixel(x + px, y + py, image::Rgb([12, 11, 10]));
                }
            }
        }
        let reading = read_tab(&frame).expect("read");
        assert_eq!(reading.tab, "socketables_augments");
        assert_eq!(reading.unreadable, 0);
        assert!(
            reading
                .slots
                .iter()
                .filter(|slot| slot.tracked)
                .all(|slot| slot.status == SlotStatus::Empty),
            "{:?}",
            reading.slots
        );
    }

    #[test]
    fn a_blank_frame_is_not_visible() {
        let frame = RgbImage::from_pixel(1100, 1200, Rgb([7, 7, 7]));
        assert!(matches!(
            read_tab_at(&frame, Scale::REFERENCE),
            Err(ScreenError::NotVisible { .. })
        ));
        // A full-window frame of an unsupported size gives the clearer size error.
        let unsupported = RgbImage::from_pixel(1920, 1080, Rgb([7, 7, 7]));
        assert!(matches!(
            read_tab(&unsupported),
            Err(ScreenError::UnsupportedScale {
                width: 1920,
                height: 1080
            })
        ));
    }

    #[test]
    fn a_synthetic_tab_scaled_to_4k_reads_every_slot() {
        let (frame, expected) = synthetic_tab("currency");
        let big = image::imageops::resize(
            &frame,
            frame.width() * 3 / 2,
            frame.height() * 3 / 2,
            image::imageops::FilterType::Nearest,
        );
        let scale = Scale::new(1.5).expect("4k scale");
        let reading = read_tab_at(&big, scale).expect("read");
        assert_eq!(reading.tab, "currency");
        assert!(reading.recall >= layout::MIN_RECALL, "{}", reading.recall);
        assert_eq!(reading.unreadable, 0);
        let actual: std::collections::BTreeMap<_, _> = reading
            .slots
            .into_iter()
            .filter(|slot| slot.tracked)
            .filter_map(|slot| slot.name.map(|name| (name, slot.status.quantity())))
            .collect();
        assert_eq!(actual.len(), expected.len());
        for (name, value) in expected {
            assert_eq!(actual.get(&name), Some(&Some(value)), "{name}");
        }
    }

    #[test]
    fn every_layout_slot_gets_a_status() {
        let (frame, expected) = synthetic_tab("currency");
        let reading = read_tab(&frame).expect("read");
        assert_eq!(reading.slots.len(), reading.cells);
        let tracked: Vec<_> = reading.slots.iter().filter(|slot| slot.tracked).collect();
        assert_eq!(tracked.len(), expected.len());
        for slot in &reading.slots {
            if slot.tracked {
                assert!(
                    matches!(slot.status, SlotStatus::Read(_)),
                    "{}: {:?}",
                    ScreenReading::slot_label(slot),
                    slot.status
                );
            } else {
                assert_eq!(slot.status, SlotStatus::Empty, "{:?}", slot.offset);
            }
        }
        assert_eq!(reading.untracked_filled, 0);
    }

    fn cover_cell(frame: &mut RgbImage, offset: [i32; 2]) {
        let x = 40 + offset[0] as u32;
        let y = 40 + offset[1] as u32;
        // A real occlusion is a bright tooltip/cursor item, not a flat dark block. Use a bright
        // red cover so it is positively *not* the ghost art of an empty slot.
        for py in 0..92 {
            for px in 0..92 {
                frame.put_pixel(x + px, y + py, Rgb([220, 60, 60]));
            }
        }
    }

    fn move_first_cell(frame: &mut RgbImage, dy: i32) {
        let origin = 40u32;
        let size = 92u32;
        let mut buffer = RgbImage::new(size, size);
        for y in 0..size {
            for x in 0..size {
                buffer.put_pixel(x, y, *frame.get_pixel(origin + x, origin + y));
            }
        }
        for y in 0..size {
            for x in 0..size {
                frame.put_pixel(origin + x, origin + y, Rgb([7, 7, 7]));
            }
        }
        let target = (origin as i32 + dy) as u32;
        for y in 0..size {
            for x in 0..size {
                frame.put_pixel(origin + x, target + y, *buffer.get_pixel(x, y));
            }
        }
    }

    fn expected_map(expected: &[(String, u32)]) -> std::collections::BTreeMap<String, u32> {
        expected.iter().cloned().collect()
    }

    #[test]
    fn covering_the_first_signature_cell_keeps_the_tab_and_reads_the_rest() {
        let (mut frame, expected) = synthetic_tab("currency");
        cover_cell(&mut frame, [0, 0]);
        let reading = read_tab(&frame).expect("read");
        assert_eq!(reading.tab, "currency");
        assert!(reading.recall >= layout::MIN_RECALL, "{}", reading.recall);
        let covered = reading
            .slots
            .iter()
            .find(|slot| slot.offset == [0, 0] && slot.tracked)
            .expect("covered slot");
        assert!(
            matches!(covered.status, SlotStatus::Unresolved(_)),
            "{:?}",
            covered.status
        );
        assert!(covered.mask.is_some(), "covered slot should keep its mask");
        let expected = expected_map(&expected);
        for slot in reading.slots.iter().filter(|slot| slot.tracked) {
            if slot.offset == [0, 0] {
                continue;
            }
            let name = slot.name.as_deref().expect("tracked name");
            assert_eq!(
                slot.status,
                SlotStatus::Read(expected[name]),
                "{name}: {:?}",
                slot.status
            );
        }
    }

    #[test]
    fn moving_the_first_cell_by_a_few_pixels_keeps_the_other_slots() {
        for delta in [-5, -3, 3, 5] {
            let (mut frame, expected) = synthetic_tab("currency");
            move_first_cell(&mut frame, delta);
            let reading = read_tab(&frame).unwrap_or_else(|error| panic!("{delta}: {error}"));
            let expected = expected_map(&expected);
            let mut first_ok = false;
            for slot in reading.slots.iter().filter(|slot| slot.tracked) {
                let name = slot.name.as_deref().expect("tracked name");
                if slot.offset == [0, 0] {
                    first_ok =
                        matches!(slot.status, SlotStatus::Read(_) | SlotStatus::Unresolved(_));
                    continue;
                }
                assert_eq!(
                    slot.status,
                    SlotStatus::Read(expected[name]),
                    "delta {delta}: {name}: {:?}",
                    slot.status
                );
            }
            assert!(first_ok, "delta {delta}: moved slot has no valid status");
        }
    }

    #[test]
    fn a_dim_ghost_slot_without_a_frame_is_empty_not_unresolved() {
        let (mut frame, _) = synthetic_tab("currency");
        // The first variable slot has no count and a dim ghost interior. Erase its bright frame
        // ring so frame detection misses it, as it does on the user's darkened 1.0 captures.
        let offset = [117, 630];
        let x = 40 + offset[0] as u32;
        let y = 40 + offset[1] as u32;
        for py in 0..92 {
            for px in 0..92 {
                frame.put_pixel(x + px, y + py, Rgb([25, 22, 18]));
            }
        }
        let reading = read_tab(&frame).expect("read");
        let slot = reading
            .slots
            .iter()
            .find(|slot| slot.offset == offset)
            .expect("ghost slot");
        assert!(!slot.detected);
        assert_eq!(slot.status, SlotStatus::Empty, "{:?}", slot.status);
    }

    #[test]
    fn covering_any_other_single_cell_is_unresolved_never_empty() {
        let (frame, expected) = synthetic_tab("currency");
        let expected = expected_map(&expected);
        let layout = assets::layout("currency").expect("layout");
        for (offset, definition) in layout.parsed_slots() {
            if !definition.tracked || offset == [0, 0] {
                continue;
            }
            let mut frame = frame.clone();
            cover_cell(&mut frame, offset);
            let reading = read_tab(&frame).expect("read");
            let covered = reading
                .slots
                .iter()
                .find(|slot| slot.offset == offset)
                .expect("covered slot");
            assert!(
                matches!(covered.status, SlotStatus::Unresolved(_)),
                "{offset:?}: {:?}",
                covered.status
            );
            for slot in reading.slots.iter().filter(|slot| slot.tracked) {
                if slot.offset == offset {
                    continue;
                }
                let name = slot.name.as_deref().expect("tracked name");
                assert_eq!(
                    slot.status,
                    SlotStatus::Read(expected[name]),
                    "{offset:?}: {name}: {:?}",
                    slot.status
                );
            }
        }
    }

    fn fake_layout(name: &str, signature: Vec<[i32; 2]>) -> layout::Layout {
        layout::Layout {
            name: name.to_owned(),
            display_name: name.to_owned(),
            category: "Test".to_owned(),
            kind: None,
            colour: None,
            frame: None,
            stackable: true,
            cell: 92,
            resolution: [2560, 1440],
            signature,
            slots: std::collections::BTreeMap::new(),
        }
    }

    #[test]
    fn two_layouts_that_score_the_same_are_ambiguous() {
        let signature = vec![[0, 0], [0, 90], [90, 0], [90, 90]];
        let first = fake_layout("first", signature.clone());
        let second = fake_layout("second", signature.clone());
        let cells: Vec<(i32, i32)> = signature
            .iter()
            .map(|offset| (offset[0] + 40, offset[1] + 40))
            .collect();
        let layouts = [first, second];
        let ranked = rank_layouts(&layouts, &cells);
        let error = choose_layout(&ranked).expect_err("ambiguous");
        assert!(
            matches!(error, ScreenError::AmbiguousLayout { .. }),
            "{error}"
        );
    }

    #[test]
    fn a_clear_winner_is_not_ambiguous() {
        let signature = vec![[0, 0], [0, 90], [90, 0], [90, 90]];
        let first = fake_layout("first", signature.clone());
        let second = fake_layout("second", vec![[0, 0], [0, 90]]);
        let cells: Vec<(i32, i32)> = signature
            .iter()
            .map(|offset| (offset[0] + 40, offset[1] + 40))
            .collect();
        let layouts = [first, second];
        let ranked = rank_layouts(&layouts, &cells);
        let (chosen, _) = choose_layout(&ranked).expect("winner");
        assert_eq!(chosen.name, "first");
    }

    #[test]
    fn a_tiny_frame_is_rejected() {
        let frame = RgbImage::from_pixel(320, 200, Rgb([0, 0, 0]));
        assert!(matches!(
            read_tab(&frame),
            Err(ScreenError::TooSmall { .. })
        ));
    }
}
