//! Diagnostics for the temporary screen source.
//!
//! `--screen-debug <dir>` writes one self-contained folder per scan: the raw frame, an overlay of
//! the detected cells and count regions, and a JSON report with one status per slot. Unresolved
//! slots also get their white count mask so the failure can be reproduced offline.
//!
//! These files can contain private stash data. The caller chooses the directory; they are never
//! written unless the flag is set and never committed by the app.

use std::fs;
use std::path::{Path, PathBuf};

use image::{Rgb, RgbImage};
use serde_json::{Value, json};

use crate::screen::{Scan, ScreenReading, SlotStatus, UnresolvedReason, digits::WhiteMask};

#[derive(Debug, thiserror::Error)]
pub enum DebugError {
    #[error("could not write {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("could not encode {path}: {source}")]
    Image {
        path: PathBuf,
        #[source]
        source: image::ImageError,
    },
}

/// Write every artifact for one scan. Returns the folder that was created.
pub fn write_scan(
    root: &Path,
    frame: &RgbImage,
    scan: &Scan,
    timestamp: i64,
) -> Result<PathBuf, DebugError> {
    let directory = unique_directory(root, timestamp)?;
    let mut report = json!({
        "scan": timestamp,
        "frame": { "width": frame.width(), "height": frame.height() },
        "scale": scan.scale.map(|scale| scale.factor()),
        "detected": scan.detected,
        "candidates": scan.candidates.iter().map(|candidate| json!({
            "tab": candidate.tab,
            "recall": candidate.recall,
            "inliers": candidate.inliers,
            "shift": candidate.shift,
        })).collect::<Vec<_>>(),
    });

    if let Err(error) = frame.save(directory.join("frame.png")) {
        return Err(DebugError::Image {
            path: directory.join("frame.png"),
            source: error,
        });
    }

    match &scan.reading {
        Ok(reading) => {
            report["tab"] = json!(reading.tab);
            report["display_name"] = json!(reading.display_name);
            report["category"] = json!(reading.category);
            report["recall"] = json!(reading.recall);
            report["cells"] = json!(reading.cells);
            report["detected_count"] = json!(reading.detected);
            report["shift"] = json!(reading.shift);
            report["unreadable"] = json!(reading.unreadable);
            report["untracked"] = json!(reading.untracked);
            report["untracked_filled"] = json!(reading.untracked_filled);
            report["slots"] = json!(slot_report(&directory, reading)?);
        }
        Err(error) => {
            report["error"] = json!(error.to_string());
            report["slots"] = json!([]);
        }
    }

    let report_path = directory.join("report.json");
    let bytes = serde_json::to_vec_pretty(&report).map_err(|error| DebugError::Io {
        path: report_path.clone(),
        source: std::io::Error::other(error),
    })?;
    fs::write(&report_path, bytes).map_err(|source| DebugError::Io {
        path: report_path,
        source,
    })?;

    let mut overlay = frame.clone();
    draw_overlay(&mut overlay, scan);
    let overlay_path = directory.join("overlay.png");
    overlay
        .save(&overlay_path)
        .map_err(|source| DebugError::Image {
            path: overlay_path,
            source,
        })?;

    Ok(directory)
}

fn unique_directory(root: &Path, timestamp: i64) -> Result<PathBuf, DebugError> {
    fs::create_dir_all(root).map_err(|source| DebugError::Io {
        path: root.to_owned(),
        source,
    })?;
    for suffix in 0..1000 {
        let name = if suffix == 0 {
            format!("scan-{timestamp}")
        } else {
            format!("scan-{timestamp}-{suffix}")
        };
        let directory = root.join(name);
        match fs::create_dir(&directory) {
            Ok(()) => return Ok(directory),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(source) => {
                return Err(DebugError::Io {
                    path: directory,
                    source,
                });
            }
        }
    }
    Err(DebugError::Io {
        path: root.to_owned(),
        source: std::io::Error::other("too many debug folders for one timestamp"),
    })
}

fn slot_report(directory: &Path, reading: &ScreenReading) -> Result<Vec<Value>, DebugError> {
    let mut slots = Vec::with_capacity(reading.slots.len());
    for (index, slot) in reading.slots.iter().enumerate() {
        let (status, count, reason) = match slot.status {
            SlotStatus::Read(quantity) => ("read", Some(quantity), None),
            SlotStatus::Empty => ("empty", Some(0), None),
            SlotStatus::Unresolved(reason) => ("unresolved", None, Some(reason)),
        };
        let mut mask_path = None;
        if matches!(slot.status, SlotStatus::Unresolved(_))
            && let Some(mask) = &slot.mask
        {
            let label = slot
                .name
                .clone()
                .unwrap_or_else(|| format!("slot-{}-{}", slot.offset[0], slot.offset[1]));
            let name = format!("{index:03}-{}.png", sanitize(&label));
            let path = directory.join("masks");
            fs::create_dir_all(&path).map_err(|source| DebugError::Io {
                path: path.clone(),
                source,
            })?;
            let path = path.join(name);
            save_mask(mask, &path)?;
            mask_path = Some(
                path.strip_prefix(directory)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
        }
        slots.push(json!({
            "offset": slot.offset,
            "name": slot.name.clone(),
            "tracked": slot.tracked,
            "status": status,
            "count": count,
            "reason": reason.map(UnresolvedReason::as_str),
            "cell": slot.cell,
            "predicted": slot.predicted,
            "detected": slot.detected,
            "glyphs": slot.glyphs,
            "scores": slot.scores,
            "mask": mask_path,
        }));
    }
    Ok(slots)
}

fn save_mask(mask: &WhiteMask, path: &Path) -> Result<(), DebugError> {
    let pixels: Vec<u8> = mask
        .pixels
        .iter()
        .map(|&set| if set { 255 } else { 0 })
        .collect();
    let image = image::GrayImage::from_raw(mask.width, mask.height, pixels).ok_or_else(|| {
        DebugError::Io {
            path: path.to_owned(),
            source: std::io::Error::other("mask dimensions do not match its pixels"),
        }
    })?;
    image.save(path).map_err(|source| DebugError::Image {
        path: path.to_owned(),
        source,
    })
}

fn sanitize(label: &str) -> String {
    let sanitized: String = label
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '_'
            }
        })
        .take(40)
        .collect();
    if sanitized.is_empty() {
        "slot".to_owned()
    } else {
        sanitized
    }
}

fn draw_overlay(image: &mut RgbImage, scan: &Scan) {
    let scale = scan.scale.map(|scale| scale.factor()).unwrap_or(1.0);
    let cell = (92.0 * scale).round() as i32;
    for &[x, y] in &scan.detected {
        draw_rect(image, x, y, cell as u32, cell as u32, Rgb([0, 220, 0]), 2);
    }
    match &scan.reading {
        Ok(reading) => {
            let header = format!(
                "{:?} recall {:.1}% detected {}/{} scale {:.1}",
                reading.tab,
                reading.recall * 100.0,
                reading.detected,
                reading.cells,
                reading.scale
            );
            draw_text(
                image,
                4,
                4,
                &header,
                Rgb([255, 255, 255]),
                if scale >= 1.5 { 2 } else { 1 },
            );
            for slot in &reading.slots {
                draw_rect(
                    image,
                    slot.predicted[0],
                    slot.predicted[1],
                    cell as u32,
                    cell as u32,
                    Rgb([240, 220, 0]),
                    1,
                );
                let offset = (8.0 * scale).round() as i32;
                let region = ((64.0 * scale).round() as u32, (34.0 * scale).round() as u32);
                draw_rect(
                    image,
                    slot.cell[0] + offset,
                    slot.cell[1] + offset,
                    region.0,
                    region.1,
                    Rgb([255, 0, 255]),
                    1,
                );
                let (label, colour) = match slot.status {
                    SlotStatus::Read(quantity) => {
                        (format!("{}={quantity}", short_name(slot)), Rgb([0, 220, 0]))
                    }
                    SlotStatus::Empty => ("EMPTY".to_owned(), Rgb([150, 150, 150])),
                    SlotStatus::Unresolved(reason) => {
                        (format!("?{}", reason.as_str()), Rgb([255, 80, 80]))
                    }
                };
                draw_text(
                    image,
                    slot.cell[0] + 2,
                    slot.cell[1] + 2,
                    &label,
                    colour,
                    if scale >= 1.5 { 2 } else { 1 },
                );
            }
        }
        Err(error) => {
            draw_text(
                image,
                4,
                4,
                &format!("ERROR {error}"),
                Rgb([255, 80, 80]),
                2,
            );
            for (index, candidate) in scan.candidates.iter().enumerate() {
                draw_text(
                    image,
                    4,
                    24 + index as i32 * 12,
                    &format!(
                        "{} {:.1}% inliers {} shift {} {}",
                        candidate.tab,
                        candidate.recall * 100.0,
                        candidate.inliers,
                        candidate.shift[0],
                        candidate.shift[1]
                    ),
                    Rgb([240, 220, 0]),
                    1,
                );
            }
        }
    }
}

fn short_name(slot: &crate::screen::SlotReading) -> String {
    let name = slot
        .name
        .clone()
        .unwrap_or_else(|| format!("@{},{}", slot.offset[0], slot.offset[1]));
    name.chars().take(12).collect()
}

fn draw_rect(
    image: &mut RgbImage,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    colour: Rgb<u8>,
    thickness: u32,
) {
    let left = x.max(0) as u32;
    let top = y.max(0) as u32;
    let right = (x + width as i32).min(image.width() as i32).max(0) as u32;
    let bottom = (y + height as i32).min(image.height() as i32).max(0) as u32;
    if left >= right || top >= bottom {
        return;
    }
    for step in 0..thickness {
        if top + step < bottom {
            for px in left..right {
                image.put_pixel(px, top + step, colour);
            }
        }
        if bottom > step && bottom - 1 - step >= top {
            for px in left..right {
                image.put_pixel(px, bottom - 1 - step, colour);
            }
        }
        if left + step < right {
            for py in top..bottom {
                image.put_pixel(left + step, py, colour);
            }
        }
        if right > step && right - 1 - step >= left {
            for py in top..bottom {
                image.put_pixel(right - 1 - step, py, colour);
            }
        }
    }
}

fn draw_text(image: &mut RgbImage, x: i32, y: i32, text: &str, colour: Rgb<u8>, size: u32) {
    let mut cursor = x;
    for character in text.chars() {
        let glyph = glyph(character);
        for (row, bits) in glyph.iter().enumerate() {
            for column in 0..5 {
                if *bits & (1 << (4 - column)) == 0 {
                    continue;
                }
                for sy in 0..size {
                    for sx in 0..size {
                        let px = cursor + (column * size as i32) + sx as i32;
                        let py = y + (row as i32 * size as i32) + sy as i32;
                        if px >= 0
                            && py >= 0
                            && (px as u32) < image.width()
                            && (py as u32) < image.height()
                        {
                            image.put_pixel(px as u32, py as u32, colour);
                        }
                    }
                }
            }
        }
        cursor += 6 * size as i32;
    }
}

fn glyph(character: char) -> [u8; 7] {
    match character.to_ascii_uppercase() {
        'A' => [
            0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'B' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110,
        ],
        'C' => [
            0b01111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b01111,
        ],
        'D' => [
            0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110,
        ],
        'E' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
        ],
        'F' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'G' => [
            0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110,
        ],
        'H' => [
            0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'I' => [
            0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b11111,
        ],
        'J' => [
            0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100,
        ],
        'K' => [
            0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001,
        ],
        'L' => [
            0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111,
        ],
        'M' => [
            0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001,
        ],
        'N' => [
            0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001,
        ],
        'O' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'P' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'Q' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101,
        ],
        'R' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001,
        ],
        'S' => [
            0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        'T' => [
            0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'U' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'V' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100,
        ],
        'W' => [
            0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b10101, 0b01010,
        ],
        'X' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001,
        ],
        'Y' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'Z' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111,
        ],
        '0' => [
            0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
        ],
        '1' => [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        '2' => [
            0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111,
        ],
        '3' => [
            0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        '4' => [
            0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
        ],
        '5' => [
            0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
        ],
        '6' => [
            0b01110, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
        ],
        '7' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
        ],
        '8' => [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
        '9' => [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110,
        ],
        ':' => [
            0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000,
        ],
        '-' => [
            0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000,
        ],
        '.' => [
            0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100,
        ],
        '/' => [
            0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000,
        ],
        '(' => [
            0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010,
        ],
        ')' => [
            0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000,
        ],
        ',' => [
            0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100, 0b01000,
        ],
        '\'' => [
            0b00100, 0b00100, 0b01000, 0b00000, 0b00000, 0b00000, 0b00000,
        ],
        '+' => [
            0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000,
        ],
        '=' => [
            0b00000, 0b00000, 0b11111, 0b00000, 0b11111, 0b00000, 0b00000,
        ],
        ' ' => [0; 7],
        _ => [
            0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b00100, 0b00000,
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::fixtures::synthetic_tab;

    #[test]
    fn a_scan_writes_a_frame_overlay_and_report() {
        let (frame, _) = synthetic_tab("currency");
        let scan = crate::screen::scan_tab(&frame);
        let directory = tempfile::tempdir().expect("tempdir");
        let folder = write_scan(directory.path(), &frame, &scan, 1234).expect("debug");
        for name in ["frame.png", "overlay.png", "report.json"] {
            assert!(folder.join(name).exists(), "missing {name}");
        }
        let report: Value =
            serde_json::from_slice(&fs::read(folder.join("report.json")).expect("read"))
                .expect("json");
        assert_eq!(report["tab"], "currency");
        assert_eq!(report["slots"].as_array().expect("slots").len(), 52);
        assert!(
            report["slots"]
                .as_array()
                .expect("slots")
                .iter()
                .any(|slot| { slot["status"] == "empty" })
        );
    }

    #[test]
    fn an_unresolved_slot_saves_its_mask_and_scores() {
        let (mut frame, _) = synthetic_tab("currency");
        // A flat white block cannot be classified; the reader keeps the mask and the two scores.
        for y in 57..70 {
            for x in 58..68 {
                frame.put_pixel(x, y, image::Rgb([240, 240, 240]));
            }
        }
        let scan = crate::screen::scan_tab(&frame);
        let directory = tempfile::tempdir().expect("tempdir");
        let folder = write_scan(directory.path(), &frame, &scan, 77).expect("debug");
        let report: Value =
            serde_json::from_slice(&fs::read(folder.join("report.json")).expect("read"))
                .expect("json");
        let unresolved = report["slots"]
            .as_array()
            .expect("slots")
            .iter()
            .find(|slot| slot["status"] == "unresolved")
            .expect("unresolved slot");
        assert!(unresolved["scores"].is_array());
        let mask = unresolved["mask"].as_str().expect("mask path");
        assert!(folder.join(mask).exists(), "missing mask {mask}");
    }
}
