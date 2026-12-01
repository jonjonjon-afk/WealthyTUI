//! Temporary Path of Exile 2 screen reader.
//!
//! The official PoE2 stash realm is still unavailable (HTTP 404 on 2026-11-28), so this module reads
//! the fixed Currency tab from the game window instead. It is deliberately narrow:
//!
//! - Currency only, at 2560x1440 and 100% UI scale (the calibration the user has);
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

use image::RgbImage;

pub use capture::{Capture, CaptureError, FixtureCapture, GameWindowCapture, StaticCapture};
pub use error::ScreenError;

/// One fixed Currency slot after a read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotCount {
    pub name: String,
    /// `None` means "the slot is filled but the count was unreadable".
    pub quantity: Option<u32>,
}

/// A complete Currency-tab observation.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenReading {
    pub tab: String,
    pub display_name: String,
    pub category: String,
    /// Cells in the Currency layout (52), including the variable/general slots.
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

/// Read the fixed Currency slots from one frame.
pub fn read_currency(frame: &RgbImage) -> Result<ScreenReading, ScreenError> {
    if frame.width() < 900 || frame.height() < 720 {
        return Err(ScreenError::TooSmall {
            width: frame.width(),
            height: frame.height(),
        });
    }
    let layout = assets::currency_layout()?;
    let template = assets::currency_frame()?;
    let atlas = assets::digit_atlas()?;

    let gray = image::DynamicImage::ImageRgb8(frame.clone()).to_luma8();
    let cells = template.detect_cells(&gray);
    let Some((dx, dy, recall)) = layout::match_layout(&cells, layout) else {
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
        let quantity = digits::read_count(frame, offset[0] + dx, offset[1] + dy, atlas);
        if quantity.is_none() {
            unreadable += 1;
        }
        slots.push(SlotCount {
            name: name.to_owned(),
            quantity,
        });
    }
    if slots.iter().all(|slot| slot.quantity.unwrap_or(0) == 0) {
        return Err(ScreenError::NoCounts);
    }
    Ok(ScreenReading {
        tab: layout.name.clone(),
        display_name: layout.display_name.clone(),
        category: layout.category.clone(),
        cells: layout.signature.len(),
        detected: cells.len(),
        recall,
        slots,
        untracked: layout.untracked_slots().count(),
        unreadable,
    })
}

#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;
    use image::{Rgb, imageops};

    /// A deterministic stand-in for a Currency screenshot: the real frame ring, a navy interior for
    /// tracked slots and real digit glyph shapes. The expected counts are chosen by the caller.
    pub(crate) fn synthetic_currency() -> (RgbImage, Vec<(String, u32)>) {
        let layout = assets::currency_layout().expect("layout");
        let frame = assets::currency_frame().expect("frame");
        let native = assets::native_digits().expect("native digits");
        let origin = (40i64, 40i64);
        let mut canvas = RgbImage::from_pixel(1000, 900, Rgb([7, 7, 7]));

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
            for py in 12..80 {
                for px in 12..80 {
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
    use super::fixtures::synthetic_currency;
    use super::*;
    use image::Rgb;

    #[test]
    fn synthetic_currency_reads_every_fixed_slot() {
        let (frame, expected) = synthetic_currency();
        let reading = read_currency(&frame).expect("read");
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
    fn a_blank_frame_is_not_visible() {
        let frame = RgbImage::from_pixel(1000, 900, Rgb([7, 7, 7]));
        assert!(matches!(
            read_currency(&frame),
            Err(ScreenError::NotVisible { .. })
        ));
    }

    #[test]
    fn a_tiny_frame_is_rejected() {
        let frame = RgbImage::from_pixel(320, 200, Rgb([0, 0, 0]));
        assert!(matches!(
            read_currency(&frame),
            Err(ScreenError::TooSmall { .. })
        ));
    }
}
