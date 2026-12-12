//! Stack-count recognition.
//!
//! PoE2 draws a white count in the top-left corner of a filled fixed slot and draws nothing in an
//! empty one. The digits are small (about 14 px tall at 2560x1440), so this module:
//!
//! 1. keeps only neutral-white pixels (rejects gold/blue icon art),
//! 2. finds left-aligned glyph components on the count baseline,
//! 3. merges the fragments of one glyph (a `7` can be drawn as a bar plus a detached diagonal),
//! 4. resizes each glyph to the calibrated 14x22 cell, and
//! 5. matches it against the ten-glyph atlas, requiring both a minimum score and a margin over the
//!    runner-up.
//!
//! A low-confidence glyph makes the whole count unreadable; it is never guessed. A filled slot with
//! no painted number holds exactly one item (the game omits a `1` count), so that is `Some(1)`.

use image::{GrayImage, Rgb, RgbImage};

use crate::screen::UnresolvedReason;
use crate::screen::scale::Scale;

/// Normalised glyph cell stored in `assets/screen/digits.png`.
const GLYPH_WIDTH: u32 = 14;
const GLYPH_HEIGHT: u32 = 22;
/// Count region inside a 92x92 frame, from the reference (2560x1440 pixels).
const COUNT_WIDTH: u32 = 64;
const COUNT_HEIGHT: u32 = 34;
const COUNT_OFFSET: u32 = 8;
/// The count text is neutral white; item-art highlights are tinted. The reference used a looser
/// pair (190/30), which let bright icon art into the mask on the runes pages. PoE 2 1.0 renders
/// thinner, more anti-aliased digits than the pre-1.0 calibration; 160 keeps their grey edge pixels
/// while the low chroma limit still rejects coloured art.
const WHITE_MIN: u8 = 160;
const WHITE_CHROMA: u8 = 8;
/// Minimum template score and lead over the second-best digit for a confident glyph.
const MIN_SCORE: f64 = 0.75;
const MIN_MARGIN: f64 = 0.10;
/// Real glyphs are 13-15 px tall and 4-10 px wide; these bounds reject icon fragments.
const MIN_HEIGHT: u32 = 12;
const MAX_HEIGHT: u32 = 16;
const MIN_BASELINE: u32 = 8;
const MAX_BASELINE: u32 = 12;
const MIN_WIDTH: u32 = 3;
const MAX_WIDTH: u32 = 11;
const MIN_AREA: u32 = 12;
/// A count is left-aligned: its first glyph starts in the left part of the region.
const MAX_FIRST: u32 = 22;
/// Largest gap between two glyph boxes of one count. The game's font is proportional, so the gap
/// after a narrow `1` is wider than after an `8`; the reference allowed 6 px. A wider gap means the
/// count has ended.
const MAX_GAP: u32 = 6;
/// The reference never reads more than six digits.
const MAX_GLYPHS: usize = 6;
/// A filled cell is clearly tinted (currency) or has bright art (socketables). Empty fixed slots
/// still show a faint ghost of the item that belongs there; its tint stays below this fraction.
const FILLED_TINT: f64 = 0.25;
/// How far the count region may move while looking for a glyph run, in reference pixels.
const COUNT_PLAY: i32 = 2;

/// What one count region contained.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CountStatus {
    /// A confident stack count, including `1` for a unique item with no painted number.
    Read(u32),
    /// The slot positively looks empty (no glyphs and no fill).
    Empty,
    /// The count could not be read; never guessed.
    Unresolved(UnresolvedReason),
}

/// The white-pixel mask of one count region, retained for diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhiteMask {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<bool>,
}

impl WhiteMask {
    pub fn get(&self, x: u32, y: u32) -> bool {
        self.pixels[(y * self.width + x) as usize]
    }
}

/// Extra information about a failed count, used by `--screen-debug`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CountDiagnostics {
    /// The white mask of the nominal region (not the played offset).
    pub mask: Option<WhiteMask>,
    /// Best and runner-up glyph scores for the first glyph that could not be classified.
    pub scores: Option<[f64; 2]>,
    /// Number of glyph-shaped components in the run.
    pub glyphs: usize,
}

/// One read of a count region, with enough detail to explain an unresolved slot.
#[derive(Debug, Clone, PartialEq)]
pub struct CountOutcome {
    pub status: CountStatus,
    pub diagnostics: CountDiagnostics,
}

impl CountOutcome {
    fn empty(mask: WhiteMask, glyphs: usize) -> Self {
        Self {
            status: CountStatus::Empty,
            diagnostics: CountDiagnostics {
                mask: Some(mask),
                scores: None,
                glyphs,
            },
        }
    }

    fn unresolved(
        reason: UnresolvedReason,
        mask: Option<WhiteMask>,
        scores: Option<[f64; 2]>,
        glyphs: usize,
    ) -> Self {
        Self {
            status: CountStatus::Unresolved(reason),
            diagnostics: CountDiagnostics {
                mask,
                scores,
                glyphs,
            },
        }
    }
}

/// Pixel measurements for one calibration scale. At 4K every reference length is 1.5x, the glyph
/// bounds included, so the same segmentation rules apply to the native pixels.
#[derive(Debug, Clone, Copy)]
struct Metrics {
    offset: u32,
    width: u32,
    height: u32,
    min_height: u32,
    max_height: u32,
    min_baseline: u32,
    max_baseline: u32,
    min_width: u32,
    max_width: u32,
    min_area: u32,
    max_first: u32,
    max_gap: u32,
    fragment_gap: u32,
    fill_offset: u32,
    fill_size: u32,
    fill_bright: u32,
}

impl Metrics {
    fn new(scale: Scale) -> Self {
        Self {
            offset: scale.px(COUNT_OFFSET),
            width: scale.px(COUNT_WIDTH),
            height: scale.px(COUNT_HEIGHT),
            min_height: scale.px(MIN_HEIGHT),
            max_height: scale.px(MAX_HEIGHT),
            min_baseline: scale.px(MIN_BASELINE),
            max_baseline: scale.px(MAX_BASELINE),
            min_width: scale.px(MIN_WIDTH),
            max_width: scale.px(MAX_WIDTH),
            min_area: scale.area(MIN_AREA),
            max_first: scale.px(MAX_FIRST),
            max_gap: scale.px(MAX_GAP),
            // The 1.0 font can split a `5` into a top bar and a lower curve five pixels apart.
            fragment_gap: scale.px(6),
            fill_offset: scale.px(12),
            fill_size: scale.px(68),
            fill_bright: scale.area(8),
        }
    }
}

#[derive(Debug, Clone)]
pub struct DigitAtlas {
    glyphs: Vec<Vec<f64>>,
}

impl DigitAtlas {
    /// Split a 140x22 grayscale atlas into ten 14x22 glyphs.
    pub fn from_gray(image: GrayImage) -> Result<Self, String> {
        let (width, height) = image.dimensions();
        if width != GLYPH_WIDTH * 10 || height != GLYPH_HEIGHT {
            return Err(format!(
                "digit atlas is {width}x{height}, expected {}x{GLYPH_HEIGHT}",
                GLYPH_WIDTH * 10
            ));
        }
        let raw = image.as_raw();
        let mut glyphs = Vec::with_capacity(10);
        for digit in 0..10 {
            let mut glyph = Vec::with_capacity((GLYPH_WIDTH * GLYPH_HEIGHT) as usize);
            for y in 0..GLYPH_HEIGHT {
                for x in 0..GLYPH_WIDTH {
                    let source_x = digit * GLYPH_WIDTH + x;
                    glyph.push(f64::from(raw[(y * width + source_x) as usize]) / 255.0);
                }
            }
            glyphs.push(glyph);
        }
        Ok(Self { glyphs })
    }

    pub fn digit_count(&self) -> usize {
        self.glyphs.len()
    }

    #[cfg(test)]
    fn best(&self, glyph: &[f64]) -> Option<(usize, f64)> {
        let mut best: Option<(usize, f64)> = None;
        for (digit, template) in self.glyphs.iter().enumerate() {
            let score = ncc(glyph, template);
            if best.is_none_or(|(_, previous)| score > previous) {
                best = Some((digit, score));
            }
        }
        best
    }

    /// Best digit, or `None` when the score or the lead over the runner-up is too small.
    #[cfg(test)]
    fn classify(&self, glyph: &[f64]) -> Option<usize> {
        self.classify_detailed(glyph).ok()
    }

    /// Classify a glyph, keeping the reason and the two best scores when it fails.
    fn classify_detailed(&self, glyph: &[f64]) -> Result<usize, (UnresolvedReason, [f64; 2])> {
        let mut ranked: Option<(usize, f64)> = None;
        let mut second = f64::MIN;
        for (digit, template) in self.glyphs.iter().enumerate() {
            let score = ncc(glyph, template);
            match ranked {
                Some((_, best)) if score > best => {
                    second = best;
                    ranked = Some((digit, score));
                }
                Some(_) => second = second.max(score),
                None => ranked = Some((digit, score)),
            }
        }
        let Some((digit, score)) = ranked else {
            return Err((UnresolvedReason::InvalidCount, [0.0, 0.0]));
        };
        if score + f64::EPSILON < MIN_SCORE {
            return Err((UnresolvedReason::LowScore, [score, second]));
        }
        if score - second < MIN_MARGIN {
            return Err((UnresolvedReason::LowMargin, [score, second]));
        }
        Ok(digit)
    }

    #[cfg(test)]
    fn glyph(&self, digit: usize) -> &[f64] {
        &self.glyphs[digit]
    }
}

/// Read the stack count in the cell whose frame top-left is `(x, y)` at the 1440p calibration.
pub fn read_count(
    frame: &RgbImage,
    x: i32,
    y: i32,
    atlas: &DigitAtlas,
    stackable: bool,
) -> Option<u32> {
    read_count_at(frame, x, y, atlas, stackable, Scale::REFERENCE)
}

/// Read the stack count at an explicit calibration scale. `(x, y)` is the frame top-left in capture
/// pixels; the count region and the glyph bounds scale with it, so 4K text is read at native
/// resolution instead of being downsampled.
///
/// This compatibility wrapper keeps the old `Option<u32>` shape; the provider and the debug
/// report use [`read_count_at_detailed`] so an unreadable slot keeps its reason.
pub fn read_count_at(
    frame: &RgbImage,
    x: i32,
    y: i32,
    atlas: &DigitAtlas,
    stackable: bool,
    scale: Scale,
) -> Option<u32> {
    match read_count_at_detailed(frame, x, y, atlas, stackable, scale).status {
        CountStatus::Read(quantity) => Some(quantity),
        CountStatus::Empty => Some(0),
        CountStatus::Unresolved(_) => None,
    }
}

/// Read a count region with its status and diagnostics.
///
/// The nominal region is tried first. If it cannot be read, a few pixels of play around it are
/// tried, because a snapped cell can still land one or two reference pixels off. A recovered count
/// is accepted only when every successful offset agrees; conflicting counts are unresolved rather
/// than guessed.
pub fn read_count_at_detailed(
    frame: &RgbImage,
    x: i32,
    y: i32,
    atlas: &DigitAtlas,
    stackable: bool,
    scale: Scale,
) -> CountOutcome {
    let metrics = Metrics::new(scale);
    let nominal = read_count_once(frame, x, y, atlas, stackable, &metrics, (0, 0));
    // Baseline play is for a slot that is one or two pixels off vertically: the glyphs are outside
    // the 8..12 px baseline window, so the run is empty. When the run already contains glyphs but
    // one is low-confidence, moving the region would only change which glyphs survive; that is how
    // a `26` can become a confident `6`. Never play in that case.
    let playable = matches!(
        nominal.status,
        CountStatus::Unresolved(UnresolvedReason::NoGlyphs | UnresolvedReason::RegionOutOfFrame)
    );
    if !playable {
        return nominal;
    }

    let play = scale.px(COUNT_PLAY as u32) as i32;
    let mut recovered: Option<(u32, CountDiagnostics)> = None;
    let mut conflict = false;
    // Only the baseline may move. Playing horizontally can shift a low-confidence leading glyph
    // out of the run and turn `26` into a confident `6`, which is exactly the silent truncation
    // the reader must never do.
    for dy in -play..=play {
        if dy == 0 {
            continue;
        }
        let outcome = read_count_once(frame, x, y, atlas, stackable, &metrics, (0, dy));
        if let CountStatus::Read(quantity) = outcome.status {
            match &recovered {
                None => recovered = Some((quantity, outcome.diagnostics)),
                Some((previous, _)) if *previous != quantity => conflict = true,
                Some(_) => {}
            }
        }
    }
    if conflict {
        return CountOutcome::unresolved(
            UnresolvedReason::AmbiguousOffset,
            nominal.diagnostics.mask,
            nominal.diagnostics.scores,
            nominal.diagnostics.glyphs,
        );
    }
    match recovered {
        Some((quantity, diagnostics)) => CountOutcome {
            status: CountStatus::Read(quantity),
            diagnostics,
        },
        None => nominal,
    }
}

fn read_count_once(
    frame: &RgbImage,
    x: i32,
    y: i32,
    atlas: &DigitAtlas,
    stackable: bool,
    metrics: &Metrics,
    offset: (i32, i32),
) -> CountOutcome {
    let region_x = x + metrics.offset as i32 + offset.0;
    let region_y = y + metrics.offset as i32 + offset.1;
    let Some(mask) = white_mask(frame, region_x, region_y, metrics) else {
        return CountOutcome::unresolved(UnresolvedReason::RegionOutOfFrame, None, None, 0);
    };
    let glyphs = match glyph_run(&mask, metrics) {
        Ok(glyphs) => glyphs,
        Err(reason) => {
            return CountOutcome::unresolved(reason, Some(mask), None, 0);
        }
    };
    if glyphs.is_empty() {
        let filled = cell_is_filled(frame, x, y, metrics);
        return match (filled, stackable) {
            (false, _) => CountOutcome::empty(mask, 0),
            (true, false) => CountOutcome {
                status: CountStatus::Read(1),
                diagnostics: CountDiagnostics {
                    mask: Some(mask),
                    scores: None,
                    glyphs: 0,
                },
            },
            (true, true) => {
                CountOutcome::unresolved(UnresolvedReason::NoGlyphs, Some(mask), None, 0)
            }
        };
    }
    let glyph_count = glyphs.len();
    if glyph_count > MAX_GLYPHS {
        return CountOutcome::unresolved(
            UnresolvedReason::TooManyGlyphs,
            Some(mask),
            None,
            glyph_count,
        );
    }
    let mut digits = String::with_capacity(glyph_count);
    for glyph in glyphs {
        let Some(resized) = resample(&mask, metrics.width, glyph) else {
            return CountOutcome::unresolved(
                UnresolvedReason::InvalidCount,
                Some(mask),
                None,
                glyph_count,
            );
        };
        match atlas.classify_detailed(&resized) {
            Ok(digit) => digits.push(char::from(b'0' + digit as u8)),
            Err((reason, scores)) => {
                return CountOutcome::unresolved(reason, Some(mask), Some(scores), glyph_count);
            }
        }
    }
    match digits.parse::<u32>() {
        Ok(quantity) => CountOutcome {
            status: CountStatus::Read(quantity),
            diagnostics: CountDiagnostics {
                mask: Some(mask),
                scores: None,
                glyphs: glyph_count,
            },
        },
        Err(_) => CountOutcome::unresolved(
            UnresolvedReason::InvalidCount,
            Some(mask),
            None,
            glyph_count,
        ),
    }
}

#[derive(Debug, Clone, Copy)]
struct Glyph {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

fn white_mask(
    frame: &RgbImage,
    region_x: i32,
    region_y: i32,
    metrics: &Metrics,
) -> Option<WhiteMask> {
    if region_x < 0 || region_y < 0 {
        return None;
    }
    let (region_x, region_y) = (region_x as u32, region_y as u32);
    if region_x + metrics.width > frame.width() || region_y + metrics.height > frame.height() {
        return None;
    }
    let mut pixels = vec![false; (metrics.width * metrics.height) as usize];
    for y in 0..metrics.height {
        for x in 0..metrics.width {
            let Rgb([red, green, blue]) = *frame.get_pixel(region_x + x, region_y + y);
            let min = red.min(green).min(blue);
            let max = red.max(green).max(blue);
            pixels[(y * metrics.width + x) as usize] = min > WHITE_MIN && max - min < WHITE_CHROMA;
        }
    }
    Some(WhiteMask {
        width: metrics.width,
        height: metrics.height,
        pixels,
    })
}

fn glyph_run(mask: &WhiteMask, metrics: &Metrics) -> Result<Vec<Glyph>, UnresolvedReason> {
    let mut raw = components(mask, metrics);
    raw.sort_by_key(|glyph| (glyph.x, glyph.y));

    // Merge the fragments of one glyph before applying the shape filter. A `5` in the 1.0 font is
    // a top bar plus a detached lower curve, and each piece is too short to pass the filter alone;
    // filtering first would make the `5` disappear from a `15`. Adjacent digits do not overlap in
    // x, so this cannot join two digits.
    merge_fragments(&mut raw, metrics);
    raw.sort_by_key(|glyph| glyph.x);
    let shaped: Vec<bool> = raw
        .iter()
        .map(|glyph| glyph_shaped(mask, glyph, metrics))
        .collect();
    let mut glyphs: Vec<Glyph> = raw
        .iter()
        .zip(&shaped)
        .filter(|(_, shaped)| **shaped)
        .map(|(glyph, _)| *glyph)
        .collect();
    glyphs.sort_by_key(|glyph| glyph.x);

    let mut run: Vec<Glyph> = Vec::new();
    for glyph in glyphs {
        match run.last() {
            None => {
                if glyph.x > metrics.max_first {
                    break;
                }
                run.push(glyph);
            }
            Some(previous) => {
                if glyph.x <= previous.x + previous.width + metrics.max_gap {
                    run.push(glyph);
                } else {
                    break;
                }
            }
        }
    }
    if run.is_empty() {
        return Ok(run);
    }

    // Never return a prefix of the count. The font is proportional, so a fourth or fifth digit can
    // start well right of the first (e.g. `2659` puts the `9` at x=42); there is no absolute left
    // limit for a glyph that belongs to the run. If a component that is large enough to be a digit
    // overlaps the digit band just right of the run, or is clipped by the region edge, the count is
    // unreadable rather than silently shortened.
    let (Some(top), Some(bottom), Some(last)) = (
        run.iter().map(|glyph| glyph.y).min(),
        run.iter().map(|glyph| glyph.y + glyph.height).max(),
        run.last(),
    ) else {
        return Ok(run);
    };
    let end = last.x + last.width;
    if run
        .iter()
        .any(|glyph| glyph.x + glyph.width >= metrics.width)
    {
        return Err(UnresolvedReason::Clipped);
    }
    for (index, glyph) in raw.iter().enumerate() {
        if shaped[index] || !could_be_a_digit(glyph, metrics) {
            continue;
        }
        if glyph.y >= bottom || glyph.y + glyph.height <= top {
            continue;
        }
        if glyph.x + glyph.width >= metrics.width
            || (glyph.x >= end && glyph.x <= end + metrics.max_gap)
        {
            return Err(UnresolvedReason::Clipped);
        }
    }
    Ok(run)
}

/// A component tall enough to be (part of) a digit in the count row. Icon-art blobs beside the
/// count are shorter and are ignored; a digit clipped by the region edge or merged with art keeps
/// the full glyph height.
fn could_be_a_digit(glyph: &Glyph, metrics: &Metrics) -> bool {
    glyph.height >= metrics.min_height
}

fn glyph_shaped(mask: &WhiteMask, glyph: &Glyph, metrics: &Metrics) -> bool {
    (metrics.min_height..=metrics.max_height).contains(&glyph.height)
        && (metrics.min_baseline..=metrics.max_baseline).contains(&glyph.y)
        && (metrics.min_width..=metrics.max_width).contains(&glyph.width)
        && area(mask, glyph, metrics.width) >= metrics.min_area
}

fn components(mask: &WhiteMask, metrics: &Metrics) -> Vec<Glyph> {
    let mut visited = vec![false; mask.pixels.len()];
    let mut out = Vec::new();
    for start in 0..mask.pixels.len() {
        if !mask.pixels[start] || visited[start] {
            continue;
        }
        visited[start] = true;
        let mut stack = vec![start];
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (u32::MAX, u32::MAX, 0, 0);
        while let Some(index) = stack.pop() {
            let x = index as u32 % metrics.width;
            let y = index as u32 / metrics.width;
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx < 0 || ny < 0 || nx >= metrics.width as i32 || ny >= metrics.height as i32
                    {
                        continue;
                    }
                    let neighbour = (ny as u32 * metrics.width + nx as u32) as usize;
                    if mask.pixels[neighbour] && !visited[neighbour] {
                        visited[neighbour] = true;
                        stack.push(neighbour);
                    }
                }
            }
        }
        out.push(Glyph {
            x: min_x,
            y: min_y,
            width: max_x - min_x + 1,
            height: max_y - min_y + 1,
        });
    }
    out
}

/// A glyph can be split into overlapping fragments (the `7` in the S0 captures is a top bar plus
/// a detached diagonal). Merge them back before applying the left-aligned run rule.
fn merge_fragments(components: &mut Vec<Glyph>, metrics: &Metrics) {
    let mut merged: Vec<Glyph> = Vec::with_capacity(components.len());
    for glyph in components.drain(..) {
        if let Some(previous) = merged.last_mut()
            && glyph.x < previous.x + previous.width
            && glyph.y.abs_diff(previous.y) <= metrics.fragment_gap
        {
            let right = (previous.x + previous.width).max(glyph.x + glyph.width);
            let bottom = (previous.y + previous.height).max(glyph.y + glyph.height);
            previous.x = previous.x.min(glyph.x);
            previous.y = previous.y.min(glyph.y);
            previous.width = right - previous.x;
            previous.height = bottom - previous.y;
        } else {
            merged.push(glyph);
        }
    }
    *components = merged;
}

fn area(mask: &WhiteMask, glyph: &Glyph, stride: u32) -> u32 {
    let mut count = 0;
    for y in glyph.y..glyph.y + glyph.height {
        for x in glyph.x..glyph.x + glyph.width {
            if mask.pixels[(y * stride + x) as usize] {
                count += 1;
            }
        }
    }
    count
}

/// Area-resample one glyph's mask to the atlas cell (equivalent in spirit to `INTER_AREA`).
fn resample(mask: &WhiteMask, stride: u32, glyph: Glyph) -> Option<Vec<f64>> {
    if glyph.width == 0 || glyph.height == 0 {
        return None;
    }
    let mut out = Vec::with_capacity((GLYPH_WIDTH * GLYPH_HEIGHT) as usize);
    for dy in 0..GLYPH_HEIGHT {
        let y0 = dy as f64 * f64::from(glyph.height) / f64::from(GLYPH_HEIGHT);
        let y1 = (dy + 1) as f64 * f64::from(glyph.height) / f64::from(GLYPH_HEIGHT);
        for dx in 0..GLYPH_WIDTH {
            let x0 = dx as f64 * f64::from(glyph.width) / f64::from(GLYPH_WIDTH);
            let x1 = (dx + 1) as f64 * f64::from(glyph.width) / f64::from(GLYPH_WIDTH);
            let mut weighted = 0.0;
            let mut total = 0.0;
            for sy in y0.floor() as u32..=(y1.max(y0 + 0.0001).ceil() as u32 - 1) {
                if sy >= glyph.height {
                    break;
                }
                let overlap_y = (y1.min(f64::from(sy + 1)) - y0.max(f64::from(sy))).max(0.0);
                if overlap_y <= 0.0 {
                    continue;
                }
                for sx in x0.floor() as u32..=(x1.max(x0 + 0.0001).ceil() as u32 - 1) {
                    if sx >= glyph.width {
                        break;
                    }
                    let overlap_x = (x1.min(f64::from(sx + 1)) - x0.max(f64::from(sx))).max(0.0);
                    if overlap_x <= 0.0 {
                        continue;
                    }
                    let weight = overlap_x * overlap_y;
                    let index = ((glyph.y + sy) * stride + glyph.x + sx) as usize;
                    if mask.pixels[index] {
                        weighted += weight;
                    }
                    total += weight;
                }
            }
            out.push(if total > 0.0 { weighted / total } else { 0.0 });
        }
    }
    Some(out)
}

fn ncc(a: &[f64], b: &[f64]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let n = a.len() as f64;
    let mean_a = a.iter().sum::<f64>() / n;
    let mean_b = b.iter().sum::<f64>() / n;
    let mut covariance = 0.0;
    let mut variance_a = 0.0;
    let mut variance_b = 0.0;
    for (left, right) in a.iter().zip(b) {
        let da = left - mean_a;
        let db = right - mean_b;
        covariance += da * db;
        variance_a += da * da;
        variance_b += db * db;
    }
    let denominator = (variance_a * variance_b).sqrt();
    if denominator <= f64::EPSILON {
        0.0
    } else {
        covariance / denominator
    }
}

/// Whether an undetected fixed slot looks like the dim ghost art of an empty slot.
///
/// PoE 2 1.0 blacks out empty slots enough that the frame ring sometimes falls below the detection
/// threshold, but it still draws a faint ghost of the item that belongs there. A ghost is not
/// filled and its brightest pixel stays below this limit; a tooltip, cursor item or real socketable
/// art is brighter. Called only for stackable tabs, where a missing count is not evidence of a
/// unique item.
pub fn cell_looks_empty(frame: &RgbImage, x: i32, y: i32, scale: Scale) -> bool {
    let metrics = Metrics::new(scale);
    if cell_is_filled(frame, x, y, &metrics) {
        return false;
    }
    let start_x = x + metrics.fill_offset as i32;
    let start_y = y + metrics.fill_offset as i32;
    let size = metrics.fill_size as i32;
    if start_x < 0 || start_y < 0 {
        return false;
    }
    let (start_x, start_y) = (start_x as u32, start_y as u32);
    if start_x + size as u32 > frame.width() || start_y + size as u32 > frame.height() {
        return false;
    }
    let mut bright = 0u32;
    let mut total = 0u32;
    let mut sum = 0u64;
    for py in 0..size as u32 {
        for px in 0..size as u32 {
            let Rgb([red, green, blue]) = *frame.get_pixel(start_x + px, start_y + py);
            let brightest = red.max(green).max(blue);
            if brightest > GHOST_MAX_BRIGHTNESS {
                bright += 1;
            }
            sum += u64::from(brightest);
            total += 1;
        }
    }
    // Ghost art can have one or two stray bright specks; a tooltip or real item has many.
    bright < metrics.fill_bright && (sum as f64 / f64::from(total.max(1))) < GHOST_MAX_MEAN
}

/// A ghost's stray pixels are dim, and its average luminance is low.
const GHOST_MAX_BRIGHTNESS: u8 = 170;
const GHOST_MAX_MEAN: f64 = 50.0;

/// PoE2 paints a dark navy (or special-state green/red) background behind a filled item, and the
/// fixed slots also show a faint "ghost" of the item that belongs there. A real item is either
/// clearly tinted (currency) or has bright art (runes and other socketables); the ghost art does
/// not (its brightest pixel stays around 147 at this resolution).
fn cell_is_filled(frame: &RgbImage, x: i32, y: i32, metrics: &Metrics) -> bool {
    let start_x = x + metrics.fill_offset as i32;
    let start_y = y + metrics.fill_offset as i32;
    let size = metrics.fill_size as i32;
    if start_x < 0 || start_y < 0 {
        return false;
    }
    let (start_x, start_y) = (start_x as u32, start_y as u32);
    if start_x + size as u32 > frame.width() || start_y + size as u32 > frame.height() {
        return false;
    }
    let mut tinted = 0u32;
    let mut bright = 0u32;
    let mut total = 0u32;
    for py in 0..size as u32 {
        for px in 0..size as u32 {
            let Rgb([red, green, blue]) = *frame.get_pixel(start_x + px, start_y + py);
            total += 1;
            if is_tinted(red, green, blue) {
                tinted += 1;
            }
            if red.max(green).max(blue) >= 200 {
                bright += 1;
            }
        }
    }
    if total == 0 {
        return false;
    }
    f64::from(tinted) / f64::from(total) > FILLED_TINT || bright >= metrics.fill_bright
}

fn is_tinted(red: u8, green: u8, blue: u8) -> bool {
    let (red, green, blue) = (i32::from(red), i32::from(green), i32::from(blue));
    let red_green = red.max(green);
    if blue - red_green >= 12 && red_green <= 22 && blue >= 18 {
        return true;
    }
    if blue - red_green >= 7 && red_green <= 12 && blue >= 14 {
        return true;
    }
    if red_green <= 28 && (26..=40).contains(&blue) && blue - red_green >= 5 && red >= green - 2 {
        return true;
    }
    if blue - red_green >= 16 && blue >= 60 {
        return true;
    }
    if green - red.max(blue) >= 15 && green >= 20 && red.max(blue) <= 12 {
        return true;
    }
    if red - green.max(blue) >= 24 && red >= 50 && f64::from(green) < f64::from(red) * 0.6 {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn atlas() -> DigitAtlas {
        crate::screen::assets::digit_atlas().expect("atlas").clone()
    }

    fn native_strip() -> GrayImage {
        crate::screen::assets::native_digits()
            .expect("native digits")
            .clone()
    }

    fn native_glyph(strip: &GrayImage, digit: usize) -> GrayImage {
        image::imageops::crop_imm(strip, (digit as u32) * GLYPH_WIDTH, 0, GLYPH_WIDTH, 16)
            .to_image()
    }

    fn reference_metrics() -> Metrics {
        Metrics::new(Scale::REFERENCE)
    }

    fn canvas() -> RgbImage {
        RgbImage::from_pixel(200, 200, Rgb([7, 7, 7]))
    }

    fn filled_cell(frame: &mut RgbImage, x: u32, y: u32) {
        for py in y + 12..y + 80 {
            for px in x + 12..x + 80 {
                frame.put_pixel(px, py, Rgb([8, 7, 20]));
            }
        }
    }

    fn draw_glyph(frame: &mut RgbImage, glyph: &GrayImage, x: u32, y: u32) {
        for gy in 0..glyph.height() {
            for gx in 0..glyph.width() {
                let value = glyph.get_pixel(gx, gy).0[0];
                if value > 0 {
                    frame.put_pixel(x + gx, y + gy, Rgb([value, value, value]));
                }
            }
        }
    }

    fn tight_width(glyph: &GrayImage) -> u32 {
        let mut right = 0;
        for x in 0..glyph.width() {
            if (0..glyph.height()).any(|y| glyph.get_pixel(x, y).0[0] > 0) {
                right = x + 1;
            }
        }
        right
    }

    #[test]
    fn the_atlas_has_ten_digits() {
        assert_eq!(atlas().digit_count(), 10);
    }

    #[test]
    fn every_glyph_matches_itself() {
        let atlas = atlas();
        for digit in 0..10 {
            let (best, score) = atlas.best(atlas.glyph(digit)).expect("match");
            assert_eq!(best, digit);
            assert!(score > 0.99, "digit {digit} scored {score}");
        }
    }

    #[test]
    fn a_dark_empty_cell_reads_zero() {
        let frame = canvas();
        assert_eq!(read_count(&frame, 40, 40, &atlas(), true), Some(0));
    }

    #[test]
    fn a_filled_unique_slot_without_digits_is_one_item() {
        let mut frame = canvas();
        filled_cell(&mut frame, 40, 40);
        assert_eq!(read_count(&frame, 40, 40, &atlas(), false), Some(1));
    }

    #[test]
    fn a_filled_stackable_slot_without_digits_is_unreadable() {
        let mut frame = canvas();
        filled_cell(&mut frame, 40, 40);
        // Stackable items always paint their count, including `1`.
        assert_eq!(read_count(&frame, 40, 40, &atlas(), true), None);
    }

    #[test]
    fn a_ghost_art_slot_is_empty() {
        let mut frame = canvas();
        // The fixed-slot ghost art is dim (max 147) and must not count as an item.
        for y in 40..80 {
            for x in 40..80 {
                frame.put_pixel(x, y, Rgb([60, 58, 55]));
            }
        }
        assert_eq!(read_count(&frame, 40, 40, &atlas(), false), Some(0));
        assert_eq!(read_count(&frame, 40, 40, &atlas(), true), Some(0));
    }

    #[test]
    fn native_digits_are_recognised() {
        let strip = native_strip();
        let atlas = atlas();
        for digit in 0..10 {
            let mut frame = canvas();
            filled_cell(&mut frame, 40, 40);
            let glyph = native_glyph(&strip, digit);
            draw_glyph(&mut frame, &glyph, 40 + 18, 40 + 17);
            assert_eq!(
                read_count(&frame, 40, 40, &atlas, true),
                Some(digit as u32),
                "digit {digit}"
            );
        }
    }

    #[test]
    fn multi_digit_counts_are_recognised() {
        let strip = native_strip();
        let atlas = atlas();
        let mut frame = canvas();
        filled_cell(&mut frame, 40, 40);
        let mut x = 40 + 18;
        for digit in [1usize, 2, 5, 4] {
            let glyph = native_glyph(&strip, digit);
            draw_glyph(&mut frame, &glyph, x, 40 + 17);
            x += tight_width(&glyph) + 1;
        }
        assert_eq!(read_count(&frame, 40, 40, &atlas, true), Some(1254));
    }

    /// Draw `digits` left-aligned in the cell at (40, 40), leaving `gap` blank pixels between the
    /// glyph boxes (the real captures use 2-3 px; the font is proportional).
    fn draw_count(frame: &mut RgbImage, digits: &str, gap: u32) {
        let strip = native_strip();
        let mut x = 40 + 18;
        for character in digits.chars() {
            let digit = character.to_digit(10).expect("digit") as usize;
            let glyph = native_glyph(&strip, digit);
            draw_glyph(frame, &glyph, x, 40 + 17);
            x += tight_width(&glyph) + gap;
        }
    }

    #[test]
    fn a_low_confidence_leading_glyph_is_not_dropped_by_baseline_play() {
        // The 1.0 font can put a narrow leading digit on a lower baseline than the next one. A
        // vertical play must not discard it and return the suffix as a confident count.
        let strip = native_strip();
        let mut frame = canvas();
        filled_cell(&mut frame, 40, 40);
        // A solid, unclassifiable block where the first digit would be.
        for y in 59..71 {
            for x in 58..65 {
                frame.put_pixel(x, y, Rgb([240, 240, 240]));
            }
        }
        // A real `6` one pixel higher, starting three pixels to the right.
        draw_glyph(&mut frame, &native_glyph(&strip, 6), 68, 57);
        let outcome = read_count_at_detailed(&frame, 40, 40, &atlas(), true, Scale::REFERENCE);
        assert!(
            matches!(outcome.status, CountStatus::Unresolved(_)),
            "{:?}",
            outcome.status
        );
    }

    #[test]
    fn a_four_digit_count_is_not_truncated() {
        // The old reader rejected any glyph starting past x=40, so a proportional-font count such
        // as `2659` (whose `9` starts at x=42 with a 3 px gap) silently read as `265`.
        for (digits, gap) in [("2659", 2), ("2659", 3), ("2666", 2), ("9999", 2)] {
            let mut frame = canvas();
            filled_cell(&mut frame, 40, 40);
            draw_count(&mut frame, digits, gap);
            assert_eq!(
                read_count(&frame, 40, 40, &atlas(), true),
                Some(digits.parse().expect("count")),
                "{digits} at gap {gap}"
            );
        }
    }

    #[test]
    fn a_five_digit_count_is_read_in_full() {
        let mut frame = canvas();
        filled_cell(&mut frame, 40, 40);
        draw_count(&mut frame, "12659", 2);
        assert_eq!(read_count(&frame, 40, 40, &atlas(), true), Some(12659));
    }

    #[test]
    fn a_digit_clipped_by_the_region_is_unreadable() {
        let mut frame = canvas();
        filled_cell(&mut frame, 40, 40);
        draw_count(&mut frame, "265", 2);
        // The left edge of a fourth glyph at the region's right border: only 1 px is visible.
        for y in 57..71 {
            frame.put_pixel(48 + 63, y, Rgb([240, 240, 240]));
        }
        assert_eq!(read_count(&frame, 40, 40, &atlas(), true), None);
    }

    #[test]
    fn a_trailing_glyph_merged_with_icon_art_is_unreadable() {
        let mut frame = canvas();
        filled_cell(&mut frame, 40, 40);
        draw_count(&mut frame, "2659", 2);
        // A neutral-white icon highlight touching the `9` widens its component past the glyph
        // limit. The reader must not fall back to the `265` prefix.
        for y in 57 + 10..57 + 24 {
            for x in 48 + 48..48 + 52 {
                frame.put_pixel(x, y, Rgb([235, 235, 235]));
            }
        }
        assert_eq!(read_count(&frame, 40, 40, &atlas(), true), None);
    }

    #[test]
    fn overlapping_fragments_merge_into_one_glyph() {
        let mut fragments = vec![
            Glyph {
                x: 10,
                y: 10,
                width: 6,
                height: 13,
            },
            Glyph {
                x: 14,
                y: 11,
                width: 6,
                height: 12,
            },
        ];
        merge_fragments(&mut fragments, &reference_metrics());
        assert_eq!(fragments.len(), 1);
        assert_eq!(
            (
                fragments[0].x,
                fragments[0].y,
                fragments[0].width,
                fragments[0].height
            ),
            (10, 10, 10, 13)
        );
    }

    #[test]
    fn adjacent_digits_are_not_merged() {
        let mut digits = vec![
            Glyph {
                x: 10,
                y: 10,
                width: 4,
                height: 13,
            },
            Glyph {
                x: 16,
                y: 10,
                width: 7,
                height: 14,
            },
        ];
        merge_fragments(&mut digits, &reference_metrics());
        assert_eq!(digits.len(), 2);
    }

    #[test]
    fn tinted_icon_highlights_do_not_become_digits() {
        let strip = native_strip();
        let mut frame = canvas();
        filled_cell(&mut frame, 40, 40);
        // The real count `3`, then a bright but visibly blue highlight right next to it, like the
        // S0 runes pages. Only neutral white pixels may become glyphs.
        draw_glyph(&mut frame, &native_glyph(&strip, 3), 40 + 18, 40 + 17);
        for y in 57..70 {
            for x in 67..77 {
                frame.put_pixel(x, y, Rgb([238, 246, 255]));
            }
        }
        assert_eq!(read_count(&frame, 40, 40, &atlas(), true), Some(3));
    }

    #[test]
    fn an_ambiguous_glyph_is_not_guessed() {
        let atlas = atlas();
        let zero = atlas.glyph(0);
        let eight = atlas.glyph(8);
        let blend: Vec<f64> = zero
            .iter()
            .zip(eight)
            .map(|(left, right)| (left + right) / 2.0)
            .collect();
        assert_eq!(atlas.classify(&blend), None);
    }
}
