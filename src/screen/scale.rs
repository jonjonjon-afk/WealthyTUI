//! Calibration scale for the screen source.
//!
//! Every vision constant (frame rings, layout offsets, the count region, glyph bounds) is in
//! 2560x1440 pixels at 100% UI scale. PoE2 draws the stash as a fixed fraction of the window
//! height, so a 3840x2160 window at 100% scale is exactly 1.5x the calibration. Detection runs on
//! a reference-size copy of the frame; stack counts are always read from the native pixels, so the
//! digit text is never resampled.

/// Calibration height: 2560x1440 at 100% UI scale.
pub const REFERENCE_HEIGHT: u32 = 1440;

/// A supported calibration factor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scale {
    factor: f64,
}

impl Scale {
    /// 2560x1440 at 100% UI scale.
    pub const REFERENCE: Self = Self { factor: 1.0 };

    /// The supported factors: 2K (1.0) and 4K (1.5). Anything else is `None` rather than a guess.
    pub fn new(factor: f64) -> Option<Self> {
        [1.0, 1.5]
            .into_iter()
            .find(|supported| (factor - supported).abs() * f64::from(REFERENCE_HEIGHT) < 1.0)
            .map(|supported| Self { factor: supported })
    }

    /// Both calibrated factors, reference first.
    pub fn supported() -> [Self; 2] {
        [Self::REFERENCE, Self { factor: 1.5 }]
    }

    /// Scale for a captured game window at 100% UI scale.
    pub fn for_frame(height: u32) -> Option<Self> {
        Self::new(f64::from(height) / f64::from(REFERENCE_HEIGHT))
    }

    pub fn factor(self) -> f64 {
        self.factor
    }

    /// A reference-pixel length in capture pixels.
    pub fn px(self, reference: u32) -> u32 {
        (f64::from(reference) * self.factor).round() as u32
    }

    /// A reference-pixel coordinate in capture pixels.
    pub fn coord(self, reference: i32) -> i32 {
        (f64::from(reference) * self.factor).round() as i32
    }

    /// A reference-pixel area in capture pixels.
    pub fn area(self, reference: u32) -> u32 {
        (f64::from(reference) * self.factor * self.factor).round() as u32
    }

    /// Size of the reference-geometry copy used for grid detection.
    pub fn reference_size(self, width: u32, height: u32) -> (u32, u32) {
        (
            (f64::from(width) / self.factor).round().max(1.0) as u32,
            (f64::from(height) / self.factor).round().max(1.0) as u32,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_calibrated_heights_map_to_their_scale() {
        assert_eq!(Scale::for_frame(1440).map(Scale::factor), Some(1.0));
        assert_eq!(Scale::for_frame(2160).map(Scale::factor), Some(1.5));
        // Ultrawide keeps the 1440p calibration.
        assert_eq!(Scale::for_frame(1440).map(Scale::factor), Some(1.0));
    }

    #[test]
    fn other_heights_are_rejected() {
        for height in [720, 1080, 1200, 1441, 1600, 2159] {
            assert!(
                Scale::for_frame(height).is_none(),
                "{height} should be unsupported"
            );
        }
    }

    #[test]
    fn reference_lengths_scale_with_rounding() {
        let four_k = Scale::new(1.5).expect("4k");
        assert_eq!(four_k.px(12), 18);
        assert_eq!(four_k.px(64), 96);
        assert_eq!(four_k.px(34), 51);
        assert_eq!(four_k.area(12), 27);
        assert_eq!(four_k.coord(-40), -60);
        assert_eq!(four_k.reference_size(3840, 2160), (2560, 1440));
    }
}
