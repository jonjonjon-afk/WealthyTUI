//! Local calibration tests for the temporary PoE2 screen source.
//!
//! These are `#[ignore]` because they need either the user's real 2560x1440 screenshot or the game
//! running. The committed, always-on coverage lives in `src/screen` (synthetic frame + digit atlas).

use std::collections::BTreeMap;

use wealthytui::screen::{Capture, GameWindowCapture, read_currency};

const GOLDEN: &[(&str, u32)] = &[
    ("Orb of Transmutation", 426),
    ("Orb of Augmentation", 14),
    ("Regal Orb", 1193),
    ("Exalted Orb", 348),
    ("Chaos Orb", 228),
    ("Greater Orb of Transmutation", 621),
    ("Greater Orb of Augmentation", 2146),
    ("Greater Regal Orb", 247),
    ("Greater Exalted Orb", 568),
    ("Greater Chaos Orb", 47),
    ("Perfect Orb of Transmutation", 261),
    ("Perfect Orb of Augmentation", 13),
    ("Perfect Regal Orb", 78),
    ("Perfect Exalted Orb", 0),
    ("Perfect Chaos Orb", 0),
    ("Orb of Alchemy", 370),
    ("Orb of Chance", 211),
    ("Regal Shard", 7),
    ("Vaal Orb", 26),
    ("Orb of Annulment", 1),
    ("Divine Orb", 1167),
    ("Artificer's Shard", 7),
    ("Arcanist's Etcher", 168),
    ("Lesser Jeweller's Orb", 65),
    ("Armourer's Scrap", 149),
    ("Greater Jeweller's Orb", 3),
    ("Perfect Jeweller's Orb", 5),
    ("Artificer's Orb", 40),
    ("Gemcutter's Prism", 305),
    ("Scroll of Wisdom", 1254),
    ("Mirror of Kalandra", 0),
    ("Fracturing Orb", 0),
    ("Hinekora's Lock", 0),
    ("Chance Shard", 0),
    ("Glassblower's Bauble", 0),
    ("Blacksmith's Whetstone", 0),
    ("Transmutation Shard", 0),
];

fn assert_reading(frame: &image::RgbImage) {
    let reading = read_currency(frame).expect("read currency");
    assert_eq!(reading.tab, "currency");
    assert_eq!(reading.slots.len(), GOLDEN.len());
    assert_eq!(reading.untracked, 15);
    assert_eq!(reading.unreadable, 0);
    let actual: BTreeMap<_, _> = reading
        .slots
        .into_iter()
        .map(|slot| (slot.name, slot.quantity))
        .collect();
    for (name, expected) in GOLDEN {
        assert_eq!(
            actual.get(*name),
            Some(&Some(*expected)),
            "{name} (reading: {actual:?})"
        );
    }
}

#[test]
#[ignore = "needs the real 2560x1440 Currency screenshot; set WEALTHYTUI_SCREEN_SCREENSHOT"]
fn real_currency_screenshot_reads_golden_counts() {
    let path = std::env::var("WEALTHYTUI_SCREEN_SCREENSHOT")
        .expect("set WEALTHYTUI_SCREEN_SCREENSHOT to the real Currency screenshot");
    let frame = image::open(&path).expect("open screenshot").to_rgb8();
    assert_reading(&frame);
}

#[test]
#[ignore = "needs Path of Exile 2 running under XWayland with the Currency tab open"]
fn live_window_reads_currency() {
    let frame = GameWindowCapture::default()
        .capture()
        .expect("capture the live game window");
    let reading = read_currency(&frame).expect("read currency");
    assert_eq!(reading.tab, "currency");
    assert_eq!(reading.cells, 52);
    assert!(reading.detected >= 50, "detected {}", reading.detected);
    assert!(reading.recall >= 0.80, "recall {}", reading.recall);
    assert!(reading.unreadable == 0, "unreadable {}", reading.unreadable);
}
