//! Stack-count recognition.
//!
//! PoE2 draws a white count in the top-left corner of a filled fixed slot and draws nothing in an
//! empty one. The digits are small (about 14 px tall at 2560x1440), so this module:
//!
//! 1. keeps only neutral-white pixels (rejects gold/blue icon art),
//! 2. finds left-aligned glyph components on the count baseline,
//! 3. resizes each glyph to the calibrated 14x22 cell, and
//! 4. matches it against the ten-glyph atlas.
//!
//! A low-confidence glyph makes the whole count unreadable; it is never guessed.

use image::{GrayImage, Rgb, RgbImage};

/// Normalised glyph cell stored in `assets/screen/digits.png`.
const GLYPH_WIDTH: u32 = 14;
const GLYPH_HEIGHT: u32 = 22;
/// Count region inside a 92x92 frame, from the reference.
const COUNT_WIDTH: u32 = 64;
const COUNT_HEIGHT: u32 = 34;
const COUNT_OFFSET: i32 = 8;
/// Minimum template score for a confident digit.
const MIN_SCORE: f64 = 0.72;
/// A filled cell with no readable digits is "unknown", not zero.
const FILLED_TINT: f64 = 0.15;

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

    #[cfg(test)]
    fn glyph(&self, digit: usize) -> &[f64] {
        &self.glyphs[digit]
    }
}

/// Read the stack count in the cell whose frame top-left is `(x, y)`.
///
/// `Some(0)` is a confirmed empty cell; `None` is a filled cell whose count could not be read.
pub fn read_count(frame: &RgbImage, x: i32, y: i32, atlas: &DigitAtlas) -> Option<u32> {
    let region_x = x + COUNT_OFFSET;
    let region_y = y + COUNT_OFFSET;
    let mask = white_mask(frame, region_x, region_y)?;
    let glyphs = glyph_run(&mask);
    if glyphs.is_empty() {
        return if cell_is_filled(frame, x, y) {
            None
        } else {
            Some(0)
        };
    }
    if glyphs.len() > 6 {
        return None;
    }
    let mut digits = String::with_capacity(glyphs.len());
    for glyph in glyphs {
        let resized = resample(&mask, COUNT_WIDTH, glyph)?;
        let (digit, score) = atlas.best(&resized)?;
        if score < MIN_SCORE {
            return None;
        }
        digits.push(char::from(b'0' + digit as u8));
    }
    digits.parse::<u32>().ok()
}

#[derive(Debug, Clone, Copy)]
struct Glyph {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

fn white_mask(frame: &RgbImage, region_x: i32, region_y: i32) -> Option<Vec<bool>> {
    if region_x < 0 || region_y < 0 {
        return None;
    }
    let (region_x, region_y) = (region_x as u32, region_y as u32);
    if region_x + COUNT_WIDTH > frame.width() || region_y + COUNT_HEIGHT > frame.height() {
        return None;
    }
    let mut mask = vec![false; (COUNT_WIDTH * COUNT_HEIGHT) as usize];
    for y in 0..COUNT_HEIGHT {
        for x in 0..COUNT_WIDTH {
            let Rgb([red, green, blue]) = *frame.get_pixel(region_x + x, region_y + y);
            let min = red.min(green).min(blue);
            let max = red.max(green).max(blue);
            mask[(y * COUNT_WIDTH + x) as usize] =
                min > 140 && u32::from(max) - u32::from(min) < 30;
        }
    }
    Some(mask)
}

fn glyph_run(mask: &[bool]) -> Vec<Glyph> {
    let mut components = components(mask);
    components.retain(|glyph| {
        (12..=16).contains(&glyph.height)
            && (8..=12).contains(&glyph.y)
            && glyph.width >= 3
            && glyph.width <= 12
            && glyph.x <= 40
            && area(mask, glyph) >= 20
    });
    components.sort_by_key(|glyph| glyph.x);

    let mut run: Vec<Glyph> = Vec::new();
    for glyph in components {
        match run.last() {
            None => {
                if glyph.x > 22 {
                    break;
                }
                run.push(glyph);
            }
            Some(previous) => {
                if glyph.x <= previous.x + previous.width + 6 {
                    run.push(glyph);
                } else {
                    break;
                }
            }
        }
    }
    run
}

fn components(mask: &[bool]) -> Vec<Glyph> {
    let mut visited = vec![false; mask.len()];
    let mut out = Vec::new();
    for start in 0..mask.len() {
        if !mask[start] || visited[start] {
            continue;
        }
        visited[start] = true;
        let mut stack = vec![start];
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (u32::MAX, u32::MAX, 0, 0);
        while let Some(index) = stack.pop() {
            let x = index as u32 % COUNT_WIDTH;
            let y = index as u32 / COUNT_WIDTH;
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
                    if nx < 0 || ny < 0 || nx >= COUNT_WIDTH as i32 || ny >= COUNT_HEIGHT as i32 {
                        continue;
                    }
                    let neighbour = (ny as u32 * COUNT_WIDTH + nx as u32) as usize;
                    if mask[neighbour] && !visited[neighbour] {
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

fn area(mask: &[bool], glyph: &Glyph) -> u32 {
    let mut count = 0;
    for y in glyph.y..glyph.y + glyph.height {
        for x in glyph.x..glyph.x + glyph.width {
            if mask[(y * COUNT_WIDTH + x) as usize] {
                count += 1;
            }
        }
    }
    count
}

/// Area-resample one glyph's mask to the atlas cell (equivalent in spirit to `INTER_AREA`).
fn resample(mask: &[bool], stride: u32, glyph: Glyph) -> Option<Vec<f64>> {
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
                    if mask[index] {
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

/// PoE2 paints a dark navy (or special-state green/red) background behind a filled item.
fn cell_is_filled(frame: &RgbImage, x: i32, y: i32) -> bool {
    let start_x = x + 12;
    let start_y = y + 12;
    let size = 68i32;
    if start_x < 0 || start_y < 0 {
        return false;
    }
    let (start_x, start_y) = (start_x as u32, start_y as u32);
    if start_x + size as u32 > frame.width() || start_y + size as u32 > frame.height() {
        return false;
    }
    let mut tinted = 0u32;
    let mut total = 0u32;
    for py in 0..size as u32 {
        for px in 0..size as u32 {
            let Rgb([red, green, blue]) = *frame.get_pixel(start_x + px, start_y + py);
            total += 1;
            if is_tinted(red, green, blue) {
                tinted += 1;
            }
        }
    }
    total > 0 && f64::from(tinted) / f64::from(total) > FILLED_TINT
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
        assert_eq!(read_count(&frame, 40, 40, &atlas()), Some(0));
    }

    #[test]
    fn a_filled_cell_without_digits_is_unreadable() {
        let mut frame = canvas();
        filled_cell(&mut frame, 40, 40);
        assert_eq!(read_count(&frame, 40, 40, &atlas()), None);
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
                read_count(&frame, 40, 40, &atlas),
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
        assert_eq!(read_count(&frame, 40, 40, &atlas), Some(1254));
    }
}
