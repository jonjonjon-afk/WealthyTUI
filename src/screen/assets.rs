//! Embedded, versioned screen-reading assets.
//!
//! The layout and frame rings come from `turlockmike/poe2-stash-tracker` (MIT), adapted by
//! `scripts/screen_layouts.py`; the digit atlas was calibrated from the user's 2560x1440 captures
//! by `scripts/screen_calibrate.py` because the upstream templates do not match this game's
//! rendered font. See `THIRD_PARTY.md`.

use std::sync::OnceLock;

use image::{GrayImage, ImageFormat};

use crate::screen::digits::DigitAtlas;
use crate::screen::error::ScreenError;
use crate::screen::layout::{FrameTemplate, Layout};

const LAYOUT_FILES: &[(&str, &[u8])] = &[
    (
        "currency",
        include_bytes!("../../assets/screen/tabs/currency.json"),
    ),
    (
        "fragments",
        include_bytes!("../../assets/screen/tabs/fragments.json"),
    ),
    (
        "essence",
        include_bytes!("../../assets/screen/tabs/essence.json"),
    ),
    (
        "delirium",
        include_bytes!("../../assets/screen/tabs/delirium.json"),
    ),
    (
        "ritual",
        include_bytes!("../../assets/screen/tabs/ritual.json"),
    ),
    (
        "socketables_runes",
        include_bytes!("../../assets/screen/tabs/socketables_runes.json"),
    ),
    (
        "socketables_kalguuran",
        include_bytes!("../../assets/screen/tabs/socketables_kalguuran.json"),
    ),
    (
        "socketables_soulcores",
        include_bytes!("../../assets/screen/tabs/socketables_soulcores.json"),
    ),
    (
        "socketables_idols",
        include_bytes!("../../assets/screen/tabs/socketables_idols.json"),
    ),
    (
        "socketables_augments",
        include_bytes!("../../assets/screen/tabs/socketables_augments.json"),
    ),
];

const FRAME_FILES: &[&[u8]] = &[
    include_bytes!("../../assets/screen/frames/currency.png"),
    include_bytes!("../../assets/screen/frames/essence.png"),
    include_bytes!("../../assets/screen/frames/large.png"),
];
const DIGITS: &[u8] = include_bytes!("../../assets/screen/digits.png");
#[cfg(test)]
const NATIVE_DIGITS: &[u8] = include_bytes!("../../assets/screen/digits_native.png");

static LAYOUTS: OnceLock<Result<Vec<Layout>, String>> = OnceLock::new();
static FRAMES: OnceLock<Result<Vec<FrameTemplate>, String>> = OnceLock::new();
static ATLAS: OnceLock<Result<DigitAtlas, String>> = OnceLock::new();
#[cfg(test)]
static NATIVE: OnceLock<Result<GrayImage, String>> = OnceLock::new();

/// Every adapted fixed-tab layout the app can recognise.
pub fn layouts() -> Result<&'static [Layout], ScreenError> {
    match LAYOUTS.get_or_init(|| {
        LAYOUT_FILES
            .iter()
            .map(|(key, bytes)| {
                serde_json::from_slice::<Layout>(bytes)
                    .map_err(|error| format!("{key} layout: {error}"))
            })
            .collect::<Result<Vec<_>, _>>()
    }) {
        Ok(layouts) => Ok(layouts),
        Err(error) => Err(ScreenError::Assets(error.clone())),
    }
}

/// One layout by its stable key (`currency`, `fragments`, …).
pub fn layout(key: &str) -> Result<&'static Layout, ScreenError> {
    layouts()?
        .iter()
        .find(|layout| layout.name == key)
        .ok_or_else(|| ScreenError::Assets(format!("unknown screen layout: {key}")))
}

/// The three frame ring styles (92x92, 85x85 and 154x154) and their masks.
pub fn frames() -> Result<&'static [FrameTemplate], ScreenError> {
    match FRAMES.get_or_init(|| {
        FRAME_FILES
            .iter()
            .map(|bytes| decode_gray(bytes).map(FrameTemplate::new))
            .collect::<Result<Vec<_>, _>>()
    }) {
        Ok(frames) => Ok(frames),
        Err(error) => Err(ScreenError::Assets(error.clone())),
    }
}

/// One frame ring by its calibration key (`currency`, `essence`, `large`).
pub fn frame(key: &str) -> Result<&'static FrameTemplate, ScreenError> {
    let index = match key {
        "currency" => 0,
        "essence" => 1,
        "large" => 2,
        _ => {
            return Err(ScreenError::Assets(format!("unknown screen frame: {key}")));
        }
    };
    frames()?
        .get(index)
        .ok_or_else(|| ScreenError::Assets(format!("screen frame {key} is missing")))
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
        let layouts = layouts().expect("layouts");
        assert_eq!(layouts.len(), 10);
        let currency = layout("currency").expect("currency layout");
        assert_eq!(currency.display_name, "Currency");
        assert_eq!(currency.category, "Currency");
        assert_eq!(currency.signature.len(), 52);
        assert_eq!(currency.tracked_slots().count(), 37);
        assert_eq!(currency.untracked_slots().count(), 15);

        let frames = frames().expect("frames");
        let sizes: Vec<u32> = frames.iter().map(|frame| frame.width).collect();
        assert_eq!(sizes, [92, 85, 154]);

        let atlas = digit_atlas().expect("atlas");
        assert_eq!(atlas.digit_count(), 10);
    }

    #[test]
    fn every_layout_has_a_display_name_category_and_slots() {
        for layout in layouts().expect("layouts") {
            assert!(!layout.display_name.is_empty(), "{}", layout.name);
            assert!(!layout.category.is_empty(), "{}", layout.name);
            assert!(layout.tracked_slots().count() > 0, "{}", layout.name);
            assert_eq!(layout.parsed_slots().count(), layout.slots.len());
        }
    }
}
