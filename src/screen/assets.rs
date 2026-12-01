//! Embedded, versioned screen-reading assets.
//!
//! The layout and frame ring come from `turlockmike/poe2-stash-tracker` (MIT); the digit atlas was
//! calibrated from the user's 2560x1440 Currency screenshot on 2026-12-01 because the upstream
//! templates do not match this game's rendered font. See `THIRD_PARTY.md`.

use std::sync::OnceLock;

use image::{GrayImage, ImageFormat};

use crate::screen::digits::DigitAtlas;
use crate::screen::error::ScreenError;
use crate::screen::layout::{FrameTemplate, Layout};

const CURRENCY_LAYOUT: &[u8] = include_bytes!("../../assets/screen/currency.json");
const CURRENCY_FRAME: &[u8] = include_bytes!("../../assets/screen/frames/currency.png");
const DIGITS: &[u8] = include_bytes!("../../assets/screen/digits.png");
#[cfg(test)]
const NATIVE_DIGITS: &[u8] = include_bytes!("../../assets/screen/digits_native.png");

static LAYOUT: OnceLock<Result<Layout, String>> = OnceLock::new();
static FRAME: OnceLock<Result<FrameTemplate, String>> = OnceLock::new();
static ATLAS: OnceLock<Result<DigitAtlas, String>> = OnceLock::new();
#[cfg(test)]
static NATIVE: OnceLock<Result<GrayImage, String>> = OnceLock::new();

/// The named Currency slot map. The slots marked `tracked: false` are the variable/general slots
/// the user does not want counted.
pub fn currency_layout() -> Result<&'static Layout, ScreenError> {
    match LAYOUT.get_or_init(|| {
        serde_json::from_slice::<Layout>(CURRENCY_LAYOUT).map_err(|error| error.to_string())
    }) {
        Ok(layout) => Ok(layout),
        Err(error) => Err(ScreenError::Assets(error.clone())),
    }
}

/// The 92x92 Currency frame ring and its mask.
pub fn currency_frame() -> Result<&'static FrameTemplate, ScreenError> {
    match FRAME.get_or_init(|| {
        let image = decode_gray(CURRENCY_FRAME)?;
        Ok(FrameTemplate::new(image))
    }) {
        Ok(template) => Ok(template),
        Err(error) => Err(ScreenError::Assets(error.clone())),
    }
}

/// The ten 14x22 digits calibrated for this render.
pub fn digit_atlas() -> Result<&'static DigitAtlas, ScreenError> {
    match ATLAS.get_or_init(|| {
        let image = decode_gray(DIGITS)?;
        DigitAtlas::from_gray(image)
    }) {
        Ok(atlas) => Ok(atlas),
        Err(error) => Err(ScreenError::Assets(error.clone())),
    }
}

/// One native-size sample of each digit, used to build synthetic fixtures in tests.
#[cfg(test)]
pub fn native_digits() -> Result<&'static GrayImage, ScreenError> {
    match NATIVE.get_or_init(|| decode_gray(NATIVE_DIGITS)) {
        Ok(image) => Ok(image),
        Err(error) => Err(ScreenError::Assets(error.clone())),
    }
}

fn decode_gray(bytes: &[u8]) -> Result<GrayImage, String> {
    image::load_from_memory_with_format(bytes, ImageFormat::Png)
        .map(|image| image.to_luma8())
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assets_load() {
        let layout = currency_layout().expect("layout");
        assert_eq!(layout.name, "currency");
        assert_eq!(layout.signature.len(), 52);
        assert_eq!(layout.tracked_slots().count(), 37);
        assert_eq!(layout.untracked_slots().count(), 15);

        let frame = currency_frame().expect("frame");
        assert_eq!(frame.image.dimensions(), (92, 92));

        let atlas = digit_atlas().expect("atlas");
        assert_eq!(atlas.digit_count(), 10);
    }
}
