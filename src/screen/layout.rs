//! Stash-grid detection and Currency layout matching.
//!
//! This is a small, dependency-free port of the reference's masked frame-ring match. It searches
//! only the left 900 px of the game window, where PoE2 draws the stash, and then identifies the
//! Currency tab from the set of cell offsets (the layout fingerprint).
//!
//! Everything here is pure: it takes a grayscale frame and returns coordinates. The caller owns
//! capture and error reporting.

use std::collections::{BTreeMap, HashMap, HashSet};

use image::{GrayImage, imageops};
use serde::Deserialize;

/// Ring thickness used for matching, in 2560x1440 pixels.
pub const RING: u32 = 12;
/// The reference's recall threshold.
pub const MIN_RECALL: f64 = 0.80;
/// The reference's coordinate tolerance, in pixels.
pub const MATCH_TOLERANCE: i32 = 6;
/// Only the stash column is searched.
const SEARCH_WIDTH: u32 = 900;

#[derive(Debug, Clone, Deserialize)]
pub struct Layout {
    pub name: String,
    pub display_name: String,
    pub category: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub colour: Option<String>,
    /// Frame ring the fixture draws for this tab (`currency`, `essence` or `large`).
    #[serde(default)]
    pub frame: Option<String>,
    /// Stackable items paint their count (including `1`); unique items (augments) do not.
    #[serde(default = "default_stackable")]
    pub stackable: bool,
    pub cell: u32,
    pub resolution: [u32; 2],
    pub signature: Vec<[i32; 2]>,
    pub slots: BTreeMap<String, SlotDef>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SlotDef {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub tracked: bool,
}

fn default_stackable() -> bool {
    true
}

impl Layout {
    /// `(offset, definition)` for every slot with a readable `"x,y"` key.
    pub fn parsed_slots(&self) -> impl Iterator<Item = ([i32; 2], &SlotDef)> {
        self.slots.iter().filter_map(|(key, definition)| {
            let (x, y) = key.split_once(',')?;
            Some(([x.trim().parse().ok()?, y.trim().parse().ok()?], definition))
        })
    }

    /// The fixed slots the app prices. The variable/general slots are `tracked: false`.
    pub fn tracked_slots(&self) -> impl Iterator<Item = ([i32; 2], &str)> {
        self.parsed_slots().filter_map(|(offset, definition)| {
            if definition.tracked {
                definition.name.as_deref().map(|name| (offset, name))
            } else {
                None
            }
        })
    }

    pub fn untracked_slots(&self) -> impl Iterator<Item = [i32; 2]> + '_ {
        self.parsed_slots()
            .filter_map(|(offset, definition)| (!definition.tracked).then_some(offset))
    }
}

/// One grayscale template plus its ring mask and precomputed sums.
pub struct FrameTemplate {
    /// Full-resolution image at the calibration scale.
    pub image: GrayImage,
    pub width: u32,
    pub height: u32,
    full: TemplateView,
    coarse: TemplateView,
}

/// One candidate frame position before cross-template suppression.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Detection {
    pub score: f64,
    pub x: i32,
    pub y: i32,
    /// Width of the template that produced it (92, 85 or 154).
    pub size: u32,
}

/// The best translation of a layout fingerprint onto the detected cells.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutMatch {
    /// In reference pixels.
    pub shift: (i32, i32),
    /// Signature points that have a detected cell within [`MATCH_TOLERANCE`].
    pub inliers: usize,
    /// `inliers / signature.len()`.
    pub recall: f64,
}

struct TemplateView {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    mask: Vec<bool>,
    sum2: f64,
}

impl FrameTemplate {
    pub fn new(image: GrayImage) -> Self {
        let (width, height) = image.dimensions();
        let mask = ring_mask(width, height);
        let full = TemplateView::new(&image, &mask);
        let coarse = full.downscaled(4);
        Self {
            image,
            width,
            height,
            full,
            coarse,
        }
    }

    /// Score every plausible position of this frame ring in a search region. Coordinates are
    /// relative to the region's top-left.
    fn candidates(&self, region: &GrayImage, coarse_frame: &GrayImage) -> Vec<Detection> {
        if region.width() < self.width || region.height() < self.height {
            return Vec::new();
        }
        if coarse_frame.width() < self.coarse.width || coarse_frame.height() < self.coarse.height {
            return Vec::new();
        }

        let mut candidates = Vec::new();
        for y in 0..=(coarse_frame.height() - self.coarse.height) {
            for x in 0..=(coarse_frame.width() - self.coarse.width) {
                let score = ncc_at(coarse_frame, x, y, &self.coarse);
                if score >= 0.30 {
                    candidates.push((score, x as i32, y as i32));
                }
            }
        }
        candidates.sort_by(|a, b| b.0.total_cmp(&a.0));

        let coarse_min = ((self.width as f64 * 0.55) / 4.0).max(1.0) as i32;
        let mut coarse_kept: Vec<(f64, i32, i32)> = Vec::new();
        for candidate in candidates {
            if coarse_kept
                .iter()
                .all(|(_, x, y)| (candidate.1 - x).abs().max((candidate.2 - y).abs()) > coarse_min)
            {
                coarse_kept.push(candidate);
            }
        }

        let mut refined = Vec::new();
        for (_, coarse_x, coarse_y) in coarse_kept {
            let base_x = coarse_x * 4;
            let base_y = coarse_y * 4;
            let mut best = (0.0, base_x, base_y);
            for dy in -6..=6 {
                for dx in -6..=6 {
                    let x = base_x + dx;
                    let y = base_y + dy;
                    if x < 0
                        || y < 0
                        || x as u32 + self.width > region.width()
                        || y as u32 + self.height > region.height()
                    {
                        continue;
                    }
                    let score = ncc_at(region, x as u32, y as u32, &self.full);
                    if score > best.0 {
                        best = (score, x, y);
                    }
                }
            }
            if best.0 >= 0.85 && has_dark_margin(region, best.1, best.2) {
                refined.push(Detection {
                    score: best.0,
                    x: best.1,
                    y: best.2,
                    size: self.width,
                });
            }
        }
        refined
    }
}

/// Detect the frame positions using every frame style, the way the reference does.
///
/// Each template scores its own positions; then duplicated positions from different templates
/// keep the best score, and neighbours closer than 60% of the smaller frame are suppressed.
/// Returned coordinates are top-left corners, sorted by y then x.
pub fn detect_cells(templates: &[FrameTemplate], frame: &GrayImage) -> Vec<(i32, i32)> {
    let region_width = frame.width().min(SEARCH_WIDTH);
    if region_width == 0 || frame.height() == 0 {
        return Vec::new();
    }
    let region = imageops::crop_imm(frame, 0, 0, region_width, frame.height()).to_image();
    let coarse_frame = downscale_gray(&region, 4);

    let mut detections = Vec::new();
    for template in templates {
        detections.extend(template.candidates(&region, &coarse_frame));
    }

    // Same position from several templates: keep the highest score.
    detections.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut distinct: Vec<Detection> = Vec::with_capacity(detections.len());
    for detection in detections {
        if distinct.iter().all(|kept| {
            (detection.x - kept.x)
                .abs()
                .max((detection.y - kept.y).abs())
                > 6
        }) {
            distinct.push(detection);
        }
    }

    // Cross-template suppression; cell pitch is never under 72 px, so 60% of the smaller frame
    // is safe.
    let mut cells: Vec<Detection> = Vec::new();
    for detection in distinct {
        let clear = cells.iter().all(|kept| {
            let limit = (f64::from(detection.size.min(kept.size)) * 0.6) as i32;
            (detection.x - kept.x)
                .abs()
                .max((detection.y - kept.y).abs())
                > limit
        });
        if clear {
            cells.push(detection);
        }
    }
    let mut positions: Vec<(i32, i32)> = cells.into_iter().map(|cell| (cell.x, cell.y)).collect();
    positions.sort_by_key(|(x, y)| (*y, *x));
    positions
}

impl TemplateView {
    fn new(image: &GrayImage, mask: &[bool]) -> Self {
        let (width, height) = image.dimensions();
        let pixels = image.as_raw().clone();
        let mut sum2 = 0.0;
        for (index, &inside) in mask.iter().enumerate() {
            if inside {
                let value = f64::from(pixels[index]);
                sum2 += value * value;
            }
        }
        Self {
            width,
            height,
            pixels,
            mask: mask.to_vec(),
            sum2,
        }
    }

    fn downscaled(&self, factor: u32) -> Self {
        let width = (self.width / factor).max(1);
        let height = (self.height / factor).max(1);
        let mut pixels = vec![0u8; (width * height) as usize];
        let mut mask = vec![false; (width * height) as usize];
        for y in 0..height {
            for x in 0..width {
                let (mut total, mut count, mut masked) = (0u32, 0u32, 0u32);
                for sy in 0..factor {
                    for sx in 0..factor {
                        let px = (x * factor + sx).min(self.width - 1);
                        let py = (y * factor + sy).min(self.height - 1);
                        let index = (py * self.width + px) as usize;
                        total += u32::from(self.pixels[index]);
                        count += 1;
                        if self.mask[index] {
                            masked += 1;
                        }
                    }
                }
                let index = (y * width + x) as usize;
                pixels[index] = ((total + count / 2) / count) as u8;
                mask[index] = masked * 2 >= count;
            }
        }
        let mut sum2 = 0.0;
        for (index, &inside) in mask.iter().enumerate() {
            if inside {
                let value = f64::from(pixels[index]);
                sum2 += value * value;
            }
        }
        Self {
            width,
            height,
            pixels,
            mask,
            sum2,
        }
    }
}

fn ring_mask(width: u32, height: u32) -> Vec<bool> {
    let mut mask = vec![false; (width * height) as usize];
    for y in 0..height {
        for x in 0..width {
            let inside = x >= RING && y >= RING && x + RING < width && y + RING < height;
            mask[(y * width + x) as usize] = !inside;
        }
    }
    mask
}

fn downscale_gray(image: &GrayImage, factor: u32) -> GrayImage {
    let width = (image.width() / factor).max(1);
    let height = (image.height() / factor).max(1);
    let mut out = GrayImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let (mut total, mut count) = (0u32, 0u32);
            for sy in 0..factor {
                for sx in 0..factor {
                    let px = (x * factor + sx).min(image.width() - 1);
                    let py = (y * factor + sy).min(image.height() - 1);
                    total += u32::from(image.get_pixel(px, py).0[0]);
                    count += 1;
                }
            }
            out.put_pixel(x, y, image::Luma([((total + count / 2) / count) as u8]));
        }
    }
    out
}

/// The same normalised correlation as OpenCV's `TM_CCORR_NORMED` with a mask: a normalised dot
/// product over the ring, with no mean subtraction. The reference uses this exact method; subtracting
/// means makes real frames score too low.
fn ncc_at(image: &GrayImage, x: u32, y: u32, template: &TemplateView) -> f64 {
    let stride = image.width() as usize;
    let raw = image.as_raw();
    let (mut sum_i2, mut sum_ti) = (0.0, 0.0);
    for ty in 0..template.height {
        let row = (y + ty) as usize * stride;
        for tx in 0..template.width {
            let index = (ty * template.width + tx) as usize;
            if !template.mask[index] {
                continue;
            }
            let pixel = f64::from(raw[row + (x + tx) as usize]);
            let value = f64::from(template.pixels[index]);
            sum_i2 += pixel * pixel;
            sum_ti += pixel * value;
        }
    }
    let denominator = (template.sum2 * sum_i2).sqrt();
    if denominator <= f64::EPSILON {
        0.0
    } else {
        sum_ti / denominator
    }
}

/// Real cells have a near-black margin just inside the frame; frame-like background art does not.
fn has_dark_margin(image: &GrayImage, x: i32, y: i32) -> bool {
    let start_x = x + RING as i32;
    let start_y = y + RING as i32;
    let size = 61i32;
    if start_x < 0 || start_y < 0 {
        return false;
    }
    let (start_x, start_y) = (start_x as u32, start_y as u32);
    if start_x + size as u32 > image.width() || start_y + size as u32 > image.height() {
        return false;
    }
    let mut values = Vec::with_capacity(61 * 20);
    for row in 0..size as u32 {
        for column in 0..size as u32 {
            let edge = row < 5 || row + 5 >= size as u32 || column < 5 || column + 5 >= size as u32;
            if edge {
                values.push(image.get_pixel(start_x + column, start_y + row).0[0]);
            }
        }
    }
    if values.len() < 20 {
        return false;
    }
    values.sort_unstable();
    values[values.len() / 4] <= 20
}

/// Identify the layout and return the best translation.
///
/// Every `(detected cell, signature point)` pair proposes a shift. The shift with the most inliers
/// wins; equal inlier counts are broken by the smaller sum of residuals. The winner is then refined
/// with the median residual of its inliers, so one cell that moved by a few pixels cannot drag the
/// whole tab. Covering the first signature cell therefore no longer rejects the tab.
pub fn match_layout(cells: &[(i32, i32)], layout: &Layout) -> Option<LayoutMatch> {
    if cells.is_empty() || layout.signature.is_empty() {
        return None;
    }
    let index = CellIndex::new(cells);
    let mut seen = HashSet::new();
    let mut best: Option<(LayoutMatch, i64)> = None;
    for &(cell_x, cell_y) in cells {
        for offset in &layout.signature {
            let shift = (cell_x - offset[0], cell_y - offset[1]);
            if !seen.insert(shift) {
                continue;
            }
            let (inliers, residual) = score_shift(&index, &layout.signature, shift);
            let matched = LayoutMatch {
                shift,
                inliers,
                recall: inliers as f64 / layout.signature.len() as f64,
            };
            let better = match best {
                None => true,
                Some((current, current_residual)) => {
                    matched.inliers > current.inliers
                        || (matched.inliers == current.inliers && residual < current_residual)
                }
            };
            if better {
                best = Some((matched, residual));
            }
        }
    }
    let (mut matched, best_residual) = best?;

    let residual = median_residual(&index, &layout.signature, matched.shift);
    let refined = (matched.shift.0 + residual.0, matched.shift.1 + residual.1);
    if refined != matched.shift {
        let (inliers, residual_sum) = score_shift(&index, &layout.signature, refined);
        if inliers > matched.inliers || (inliers == matched.inliers && residual_sum < best_residual)
        {
            matched = LayoutMatch {
                shift: refined,
                inliers,
                recall: inliers as f64 / layout.signature.len() as f64,
            };
        }
    }
    Some(matched)
}

/// A bucketed index so tolerance checks do not scan every detected cell for every hypothesis.
struct CellIndex {
    cells: Vec<(i32, i32)>,
    buckets: HashMap<(i32, i32), Vec<usize>>,
}

impl CellIndex {
    fn new(cells: &[(i32, i32)]) -> Self {
        let mut buckets: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (index, &(x, y)) in cells.iter().enumerate() {
            buckets
                .entry((x.div_euclid(16), y.div_euclid(16)))
                .or_default()
                .push(index);
        }
        Self {
            cells: cells.to_vec(),
            buckets,
        }
    }

    /// The distance of the nearest cell within the match tolerance.
    fn nearest(&self, x: i32, y: i32) -> Option<i32> {
        let bucket = (x.div_euclid(16), y.div_euclid(16));
        let mut best = None;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let Some(indices) = self.buckets.get(&(bucket.0 + dx, bucket.1 + dy)) else {
                    continue;
                };
                for &index in indices {
                    let (cx, cy) = self.cells[index];
                    let distance = (cx - x).abs().max((cy - y).abs());
                    if distance <= MATCH_TOLERANCE && best.is_none_or(|value| distance < value) {
                        best = Some(distance);
                    }
                }
            }
        }
        best
    }

    /// The nearest cell within tolerance and its top-left in reference pixels.
    fn nearest_cell(&self, x: i32, y: i32) -> Option<(i32, i32)> {
        let bucket = (x.div_euclid(16), y.div_euclid(16));
        let mut best: Option<((i32, i32), i32)> = None;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let Some(indices) = self.buckets.get(&(bucket.0 + dx, bucket.1 + dy)) else {
                    continue;
                };
                for &index in indices {
                    let cell = self.cells[index];
                    let distance = (cell.0 - x).abs().max((cell.1 - y).abs());
                    if distance <= MATCH_TOLERANCE
                        && best.is_none_or(|(_, previous)| distance < previous)
                    {
                        best = Some((cell, distance));
                    }
                }
            }
        }
        best.map(|(cell, _)| cell)
    }
}

fn score_shift(index: &CellIndex, signature: &[[i32; 2]], shift: (i32, i32)) -> (usize, i64) {
    let mut inliers = 0;
    let mut residual = 0i64;
    for offset in signature {
        let x = offset[0] + shift.0;
        let y = offset[1] + shift.1;
        if let Some(distance) = index.nearest(x, y) {
            inliers += 1;
            residual += i64::from(distance);
        }
    }
    (inliers, residual)
}

fn median_residual(index: &CellIndex, signature: &[[i32; 2]], shift: (i32, i32)) -> (i32, i32) {
    let mut dx = Vec::new();
    let mut dy = Vec::new();
    for offset in signature {
        let x = offset[0] + shift.0;
        let y = offset[1] + shift.1;
        if let Some((cell_x, cell_y)) = index.nearest_cell(x, y) {
            dx.push(cell_x - x);
            dy.push(cell_y - y);
        }
    }
    (median(&mut dx), median(&mut dy))
}

fn median(values: &mut [i32]) -> i32 {
    if values.is_empty() {
        return 0;
    }
    values.sort_unstable();
    values[values.len() / 2]
}

/// The count region inside a 92x92 cell, matching the reference's `count_region`.
pub const fn count_region(x: i32, y: i32) -> (i32, i32, u32, u32) {
    (x + 8, y + 8, 64, 34)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> Layout {
        crate::screen::assets::layout("currency")
            .expect("layout")
            .clone()
    }

    fn synthetic_frame_with(template: &FrameTemplate, positions: &[(i32, i32)]) -> GrayImage {
        let mut frame = GrayImage::from_pixel(1000, 800, image::Luma([7]));
        for &(x, y) in positions {
            imageops::overlay(&mut frame, &template.image, i64::from(x), i64::from(y));
        }
        frame
    }

    #[test]
    fn exact_signature_matches_translated_cells() {
        let layout = layout();
        let shift = (40, 193);
        let cells: Vec<(i32, i32)> = layout
            .signature
            .iter()
            .map(|offset| (offset[0] + shift.0, offset[1] + shift.1))
            .collect();
        let matched = match_layout(&cells, &layout).expect("match");
        assert_eq!(matched.shift, shift);
        assert!((matched.recall - 1.0).abs() < 1e-9);
        assert_eq!(matched.inliers, layout.signature.len());
    }

    #[test]
    fn missing_cells_reduce_recall_below_threshold() {
        let layout = layout();
        let mut cells: Vec<(i32, i32)> = layout
            .signature
            .iter()
            .map(|offset| (offset[0] + 40, offset[1] + 193))
            .collect();
        cells.truncate(cells.len() * 3 / 4);
        let matched = match_layout(&cells, &layout).expect("match");
        assert!(matched.recall < MIN_RECALL, "recall was {}", matched.recall);
    }

    #[test]
    fn unrelated_cells_do_not_match() {
        let layout = layout();
        let cells: Vec<(i32, i32)> = (0..52).map(|index| (index * 13, index * 7)).collect();
        let matched = match_layout(&cells, &layout).expect("match");
        assert!(matched.recall < MIN_RECALL, "recall was {}", matched.recall);
    }

    #[test]
    fn a_missing_anchor_cell_keeps_the_true_shift() {
        let layout = layout();
        let shift = (40, 193);
        let mut cells: Vec<(i32, i32)> = layout
            .signature
            .iter()
            .map(|offset| (offset[0] + shift.0, offset[1] + shift.1))
            .collect();
        cells.remove(0);
        let matched = match_layout(&cells, &layout).expect("match");
        assert_eq!(matched.shift, shift);
        assert_eq!(matched.inliers, layout.signature.len() - 1);
        assert!(matched.recall >= MIN_RECALL);
    }

    #[test]
    fn a_moved_anchor_cell_does_not_drag_the_tab() {
        let layout = layout();
        let shift = (40, 193);
        for delta in [-5, -3, 3, 5] {
            let mut cells: Vec<(i32, i32)> = layout
                .signature
                .iter()
                .map(|offset| (offset[0] + shift.0, offset[1] + shift.1))
                .collect();
            cells[0].1 += delta;
            let matched = match_layout(&cells, &layout).expect("match");
            assert_eq!(
                matched.shift, shift,
                "delta {delta}: shift {:?}",
                matched.shift
            );
            assert_eq!(matched.inliers, layout.signature.len(), "delta {delta}");
            assert!((matched.recall - 1.0).abs() < 1e-9, "delta {delta}");
        }
    }

    #[test]
    fn detection_finds_a_known_frame() {
        let template = crate::screen::assets::frame("currency").expect("frame");
        let positions = [(40, 40), (130, 40), (220, 40), (40, 130), (130, 130)];
        let frame = synthetic_frame_with(template, &positions);
        let cells = detect_cells(std::slice::from_ref(template), &frame);
        for expected in positions {
            assert!(
                cells
                    .iter()
                    .any(|&(x, y)| (x - expected.0).abs() <= 1 && (y - expected.1).abs() <= 1),
                "missing {expected:?} in {cells:?}"
            );
        }
    }

    #[test]
    fn every_asset_slot_key_parses() {
        let layout = layout();
        assert_eq!(layout.parsed_slots().count(), layout.slots.len());
        assert_eq!(layout.tracked_slots().count(), 37);
        assert_eq!(layout.untracked_slots().count(), 15);
    }
}
