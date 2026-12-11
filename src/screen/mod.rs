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
pub mod digits;
pub mod error;
pub mod layout;
mod scale;

use image::{RgbImage, imageops};

pub use capture::{Capture, CaptureError, FixtureCapture, GameWindowCapture, StaticCapture};
pub use error::ScreenError;
use layout::Layout;
pub use scale::Scale;

/// One fixed slot after a read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotCount {
    pub name: String,
    /// `None` means "the slot is filled but the count was unreadable".
    pub quantity: Option<u32>,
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
    pub slots: Vec<SlotCount>,
    /// Variable/general slots that are intentionally not counted.
    pub untracked: usize,
    pub unreadable: usize,
}

/// Read whichever supported fixed tab is open in one frame.
///
/// A live game window at 100% UI scale is 2560x1440 (2K) or 3840x2160 (4K); any other window size
/// fails with a typed error. Cropped frames (the `--screen-fixture` path and tests) are not full
/// windows, so the calibrated scales are tried in turn when the height does not identify one.
pub fn read_tab(frame: &RgbImage) -> Result<ScreenReading, ScreenError> {
    if frame.width() < 900 || frame.height() < 720 {
        return Err(ScreenError::TooSmall {
            width: frame.width(),
            height: frame.height(),
        });
    }
    if let Some(scale) = Scale::for_frame(frame.height()) {
        return read_tab_at(frame, scale);
    }
    for scale in Scale::supported() {
        match read_tab_at(frame, scale) {
            Ok(reading) => return Ok(reading),
            // A recognised tab with unreadable counts is a real result, not a scale mismatch.
            Err(ScreenError::NotVisible { .. }) => {}
            Err(error) => return Err(error),
        }
    }
    Err(ScreenError::UnsupportedScale {
        width: frame.width(),
        height: frame.height(),
    })
}

/// Read a frame at an explicit calibration scale. Used by the 4K tests, which build a synthetic
/// capture that is not a full game window.
pub fn read_tab_at(frame: &RgbImage, scale: Scale) -> Result<ScreenReading, ScreenError> {
    if frame.width() < 900 || frame.height() < 720 {
        return Err(ScreenError::TooSmall {
            width: frame.width(),
            height: frame.height(),
        });
    }
    let layouts = assets::layouts()?;
    let frames = assets::frames()?;
    let atlas = assets::digit_atlas()?;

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
    let primary = assets::frame("currency")?;
    let mut cells = layout::detect_cells(std::slice::from_ref(primary), &detection);
    let mut best = best_layout(layouts, &cells);
    if best.is_none_or(|(_, _, _, recall)| recall + f64::EPSILON < layout::MIN_RECALL) {
        cells = layout::detect_cells(frames, &detection);
        best = best_layout(layouts, &cells);
    }
    let Some((layout, dx, dy, recall)) = best else {
        return Err(ScreenError::NotVisible { recall: 0 });
    };
    if recall + f64::EPSILON < layout::MIN_RECALL {
        return Err(ScreenError::NotVisible {
            recall: (recall * 100.0).round() as u8,
        });
    }

    let mut slots = Vec::new();
    let mut unreadable = 0;
    for (offset, name) in layout.tracked_slots() {
        let quantity = digits::read_count_at(
            frame,
            scale.coord(offset[0] + dx),
            scale.coord(offset[1] + dy),
            atlas,
            layout.stackable,
            scale,
        );
        if quantity.is_none() {
            unreadable += 1;
        }
        slots.push(SlotCount {
            name: name.to_owned(),
            quantity,
        });
    }
    if slots.iter().all(|slot| slot.quantity.is_none()) {
        return Err(ScreenError::NoCounts);
    }
    Ok(ScreenReading {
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
        recall,
        slots,
        untracked: layout.untracked_slots().count(),
        unreadable,
    })
}

/// Pick the layout with the highest recall; a tie goes to the more specific (larger) grid.
fn best_layout<'a>(
    layouts: &'a [Layout],
    cells: &[(i32, i32)],
) -> Option<(&'a Layout, i32, i32, f64)> {
    let mut best: Option<(&Layout, i32, i32, f64)> = None;
    for candidate in layouts {
        let Some((dx, dy, recall)) = layout::match_layout(cells, candidate) else {
            continue;
        };
        let better = match best {
            None => true,
            Some((current, _, _, current_recall)) => {
                recall > current_recall + 1e-9
                    || ((recall - current_recall).abs() <= 1e-9
                        && candidate.signature.len() > current.signature.len())
            }
        };
        if better {
            best = Some((candidate, dx, dy, recall));
        }
    }
    best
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
        assert_eq!(reading.slots.len(), expected.len());
        let actual: std::collections::BTreeMap<_, _> = reading
            .slots
            .into_iter()
            .map(|slot| (slot.name, slot.quantity))
            .collect();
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
                .map(|slot| (slot.name, slot.quantity))
                .collect();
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
            reading.slots.iter().all(|slot| slot.quantity == Some(0)),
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
            .map(|slot| (slot.name, slot.quantity))
            .collect();
        for (name, value) in expected {
            assert_eq!(actual.get(&name), Some(&Some(value)), "{name}");
        }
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
