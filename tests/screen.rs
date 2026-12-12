//! Local calibration tests for the temporary PoE2 screen source.
//!
//! These are `#[ignore]` because they need either the user's real 2560x1440 screenshots or the game
//! running. The committed, always-on coverage lives in `src/screen` (synthetic frame + digit atlas).
//!
//! Exact personal counts are private and must not be committed. Set `WEALTHYTUI_SCREEN_GOLDEN` to a
//! local JSON file such as `{"currency": {"Divine Orb": 1167}}` to assert them; otherwise these tests
//! assert that every tracked slot was readable on the screenshot.

use std::collections::BTreeMap;

use wealthytui::screen::{Capture, GameWindowCapture, read_tab};

const TABS: &[(&str, &str)] = &[
    ("currency", "Currency"),
    ("fragments", "Fragments"),
    ("essence", "Essence"),
    ("delirium", "Delirium"),
    ("ritual", "Ritual"),
    ("socketables_runes", "Runes"),
    ("socketables_kalguuran", "Kalguuran Runes"),
    ("socketables_soulcores", "Soul Cores"),
    ("socketables_idols", "Idols"),
    ("socketables_augments", "Ancient Augments"),
];

fn golden(key: &str) -> BTreeMap<String, u32> {
    let Some(path) = std::env::var_os("WEALTHYTUI_SCREEN_GOLDEN") else {
        return BTreeMap::new();
    };
    let text = std::fs::read_to_string(path).expect("read WEALTHYTUI_SCREEN_GOLDEN");
    let value: serde_json::Value = serde_json::from_str(&text).expect("parse golden JSON");
    value
        .get(key)
        .and_then(|tab| tab.as_object())
        .map(|slots| {
            slots
                .iter()
                .map(|(name, count)| (name.clone(), count.as_u64().expect("count") as u32))
                .collect()
        })
        .unwrap_or_default()
}

fn assert_screenshot(key: &str, display_name: &str, path: &std::path::Path) {
    let frame = image::open(path)
        .unwrap_or_else(|error| panic!("open {}: {error}", path.display()))
        .to_rgb8();
    let reading = read_tab(&frame).unwrap_or_else(|error| panic!("{key}: {error}"));
    assert_eq!(reading.tab, key);
    assert_eq!(reading.display_name, display_name);
    assert!(reading.recall >= 0.80, "{key} recall {}", reading.recall);
    let unreadable: Vec<String> = reading
        .slots
        .iter()
        .filter(|slot| slot.tracked && slot.status.is_unresolved())
        .map(|slot| {
            slot.name
                .clone()
                .unwrap_or_else(|| format!("slot {},{}", slot.offset[0], slot.offset[1]))
        })
        .collect();
    assert!(
        unreadable.is_empty(),
        "{key}: unreadable slots {unreadable:?}"
    );
    let actual: BTreeMap<_, _> = reading
        .slots
        .into_iter()
        .filter(|slot| slot.tracked)
        .filter_map(|slot| {
            slot.status
                .quantity()
                .map(|quantity| (slot.name.unwrap_or_default(), quantity))
        })
        .collect();
    assert!(
        key == "socketables_augments" || actual.values().any(|count| *count > 0),
        "{key}: no non-zero counts"
    );
    for (name, expected) in golden(key) {
        assert_eq!(
            actual.get(&name),
            Some(&expected),
            "{key}: {name} (reading: {actual:?})"
        );
    }
}

#[test]
#[ignore = "needs the real 2560x1440 Currency screenshot; set WEALTHYTUI_SCREEN_SCREENSHOT"]
fn real_currency_screenshot_reads_every_tracked_slot() {
    let path = std::env::var("WEALTHYTUI_SCREEN_SCREENSHOT")
        .expect("set WEALTHYTUI_SCREEN_SCREENSHOT to the real Currency screenshot");
    assert_screenshot("currency", "Currency", std::path::Path::new(&path));
}

#[test]
#[ignore = "needs the user's real tab screenshots; set WEALTHYTUI_SCREEN_TABS=<folder>"]
fn real_tab_screenshots_read_every_tracked_slot() {
    let folder = std::env::var("WEALTHYTUI_SCREEN_TABS")
        .expect("set WEALTHYTUI_SCREEN_TABS to the folder with <layout>.png captures");
    for (key, display_name) in TABS {
        let path = std::path::Path::new(&folder).join(format!("{key}.png"));
        if !path.exists() {
            eprintln!("skip {key}: {} is missing", path.display());
            continue;
        }
        assert_screenshot(key, display_name, &path);
    }
}

#[test]
#[ignore = "needs Path of Exile 2 running under XWayland with a supported tab open"]
fn live_window_reads_the_open_tab() {
    let frame = GameWindowCapture::default()
        .capture()
        .expect("capture the live game window");
    let reading = read_tab(&frame).expect("read the open tab");
    eprintln!(
        "live tab: {} ({}), detected {}, recall {:.3}, unreadable {}",
        reading.tab, reading.display_name, reading.detected, reading.recall, reading.unreadable
    );
    assert!(
        TABS.iter().any(|(key, _)| *key == reading.tab),
        "unexpected tab {}",
        reading.tab
    );
    assert!(reading.recall >= 0.80, "recall {}", reading.recall);
    assert_eq!(reading.unreadable, 0, "unreadable {}", reading.unreadable);
}
