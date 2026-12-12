//! The temporary PoE2 screen source.
//!
//! `ScreenProvider` is the only bridge between the vision module and the rest of the app: it captures
//! one frame, translates the fixed Currency slots into [`StashItem`]s and lets the normal sync path
//! price them with poe.ninja. The variable/general slots are already excluded by the layout.

use std::path::PathBuf;
use std::sync::Mutex;

use crate::clock::Clock;
use crate::model::{StashData, StashItem, StashTab};
use crate::screen::{self, Capture, FixtureCapture, GameWindowCapture, ScreenReading, scan_tab};

use super::{LoadRequest, ProviderError, StashProvider};

pub const PROVIDER_NAME: &str = "screen";

/// How the temporary screen source captures a frame.
#[derive(Debug, Clone, Default)]
pub struct ScreenConfig {
    /// Read this PNG instead of the live window (offline tests and `--screen-fixture`).
    pub fixture: Option<PathBuf>,
    /// WM_CLASS or window title to match. `None` uses the game's Steam class/title.
    pub window: Option<String>,
    /// Write diagnostics for every scan to this folder (`--screen-debug`).
    pub debug: Option<PathBuf>,
}

/// Build the capture selected by the CLI; the provider owns it after that.
pub fn capture(config: &ScreenConfig) -> Box<dyn Capture> {
    if let Some(path) = &config.fixture {
        return Box::new(FixtureCapture::new(path.clone()));
    }
    match &config.window {
        Some(window) => Box::new(GameWindowCapture::new(window.clone(), window.clone())),
        None => Box::new(GameWindowCapture::default()),
    }
}

pub struct ScreenProvider {
    capture: Box<dyn Capture>,
    debug: Option<PathBuf>,
    warning: Mutex<Option<String>>,
}

impl ScreenProvider {
    pub fn new(capture: Box<dyn Capture>) -> Self {
        Self {
            capture,
            debug: None,
            warning: Mutex::new(None),
        }
    }

    /// Write raw frames, overlays and JSON reports for every scan (`--screen-debug`).
    pub fn with_debug(mut self, debug: Option<PathBuf>) -> Self {
        self.debug = debug;
        self
    }

    fn set_warning(&self, warning: Option<String>) {
        if let Ok(mut slot) = self.warning.lock() {
            *slot = warning;
        }
    }
}

impl StashProvider for ScreenProvider {
    fn name(&self) -> &'static str {
        PROVIDER_NAME
    }

    fn load_stash(
        &self,
        request: &LoadRequest,
        clock: &dyn Clock,
    ) -> Result<StashData, ProviderError> {
        let frame = self
            .capture
            .capture()
            .map_err(|error| ProviderError::Unavailable {
                provider: PROVIDER_NAME,
                detail: error.to_string(),
            })?;
        let scan = scan_tab(&frame);
        if let Some(directory) = &self.debug
            && let Err(error) = screen::debug::write_scan(directory, &frame, &scan, clock.now())
        {
            tracing::warn!(%error, "could not write screen debug artifacts");
        }
        let reading = match scan.reading {
            Ok(reading) => reading,
            Err(error) => {
                return Err(ProviderError::Unavailable {
                    provider: PROVIDER_NAME,
                    detail: error.to_string(),
                });
            }
        };
        if reading.tracked_total() > 0 && reading.unreadable == reading.tracked_total() {
            return Err(ProviderError::Malformed {
                provider: PROVIDER_NAME,
                detail: "no stack counts could be read; is the tab fully visible?".to_owned(),
            });
        }

        let mut items = Vec::new();
        for slot in &reading.slots {
            if !slot.tracked {
                continue;
            }
            let Some(quantity) = slot.status.quantity() else {
                continue;
            };
            if quantity == 0 {
                continue;
            }
            let Some(name) = &slot.name else {
                continue;
            };
            items.push(StashItem {
                name: name.clone(),
                tab: reading.display_name.clone(),
                category: reading.category.clone(),
                quantity: u64::from(quantity),
                unit_price_chaos: 0.0,
                icon_url: None,
            });
        }
        let unresolved: Vec<String> = reading
            .tracked_unresolved()
            .map(ScreenReading::slot_label)
            .collect();
        let mut warning = Vec::new();
        if !unresolved.is_empty() {
            let shown = unresolved
                .iter()
                .take(6)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            let more = unresolved.len().saturating_sub(6);
            warning.push(format!(
                "{} {} slot(s) could not be read: {}{}; those stacks are excluded",
                unresolved.len(),
                reading.display_name,
                shown,
                if more == 0 {
                    String::new()
                } else {
                    format!(", … {more} more")
                }
            ));
        }
        let untracked_unresolved: Vec<String> = reading
            .slots
            .iter()
            .filter(|slot| !slot.tracked && slot.status.is_unresolved())
            .map(ScreenReading::slot_label)
            .collect();
        if !untracked_unresolved.is_empty() {
            let shown = untracked_unresolved
                .iter()
                .take(6)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            let more = untracked_unresolved.len().saturating_sub(6);
            warning.push(format!(
                "{} unnamed slot(s) could not be read: {}{}",
                untracked_unresolved.len(),
                shown,
                if more == 0 {
                    String::new()
                } else {
                    format!(", … {more} more")
                }
            ));
        }
        if reading.untracked_filled > 0 {
            warning.push(format!(
                "{} filled unnamed slot(s) are not counted",
                reading.untracked_filled
            ));
        }
        self.set_warning((!warning.is_empty()).then(|| warning.join("; ")));

        let now = clock.now();
        let tab = StashTab {
            id: reading.tab,
            name: reading.display_name,
            colour: reading.colour,
            position: reading.position,
            item_count: items.len() as u64,
            total_chaos: 0.0,
            stale: false,
            kind: reading.kind,
        };
        Ok(StashData {
            items,
            tabs: vec![tab],
            synced_at: now,
            read_at: now,
            league: Some(request.league().to_owned()),
        })
    }

    fn warning(&self) -> Option<String> {
        self.warning.lock().ok().and_then(|warning| warning.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::FakeClock;
    use crate::model::Game;
    use crate::screen::fixtures::synthetic_tab;
    use crate::screen::{Capture, StaticCapture};
    use image::{Rgb, RgbImage};

    fn request() -> LoadRequest {
        LoadRequest {
            game: Game::Poe2,
            league: Some("Forbidden Rites".to_owned()),
            seed: 1,
            tabs: None,
        }
    }

    fn provider(frame: RgbImage) -> ScreenProvider {
        ScreenProvider::new(Box::new(StaticCapture::new(frame)) as Box<dyn Capture>)
    }

    #[test]
    fn synthetic_currency_becomes_priced_items() {
        let (frame, expected) = synthetic_tab("currency");
        let provider = provider(frame);
        let clock = FakeClock::new(1_000);
        let stash = provider.load_stash(&request(), &clock).expect("stash");
        assert_eq!(stash.items.len(), expected.len());
        assert_eq!(stash.tabs.len(), 1);
        assert_eq!(stash.tabs[0].name, "Currency");
        assert_eq!(stash.tabs[0].kind.as_deref(), Some("CurrencyStash"));
        assert_eq!(stash.tabs[0].colour.as_deref(), Some("#b06ad9"));
        assert_eq!(stash.league.as_deref(), Some("Forbidden Rites"));
        assert!(provider.warning().is_none());
        for (name, quantity) in expected {
            let item = stash
                .items
                .iter()
                .find(|item| item.name == name)
                .unwrap_or_else(|| panic!("missing {name}"));
            assert_eq!(item.quantity, u64::from(quantity));
            assert_eq!(item.category, "Currency");
            assert_eq!(item.unit_price_chaos, 0.0);
        }
    }

    #[test]
    fn unreadable_counts_are_excluded_with_a_warning() {
        let (mut frame, _) = synthetic_tab("currency");
        // Erase the first tracked slot's count, then paint a flat white block where a digit would
        // be: it passes the component filter but cannot be classified, so the stack is unknown.
        for y in 48..82 {
            for x in 48..112 {
                frame.put_pixel(x, y, Rgb([8, 7, 20]));
            }
        }
        for y in 57..70 {
            for x in 58..68 {
                frame.put_pixel(x, y, Rgb([240, 240, 240]));
            }
        }
        let provider = provider(frame);
        let clock = FakeClock::new(1_000);
        let stash = provider.load_stash(&request(), &clock).expect("stash");
        assert_eq!(stash.items.len(), 36);
        let warning = provider.warning().expect("warning");
        assert!(warning.contains("could not be read"), "{warning}");
        assert!(warning.contains("Orb of Transmutation"), "{warning}");
    }

    #[test]
    fn a_filled_unnamed_slot_is_reported_not_silently_dropped() {
        let (mut frame, _) = synthetic_tab("currency");
        // Paint a filled navy interior into the first untracked variable slot. A stackable item
        // always paints a count; without one the slot is unresolved, not empty.
        let (x, y) = (40 + 117, 40 + 630);
        for py in 12..70 {
            for px in 12..70 {
                frame.put_pixel(x + px, y + py, Rgb([8, 7, 20]));
            }
        }
        let provider = provider(frame);
        let clock = FakeClock::new(1_000);
        let stash = provider.load_stash(&request(), &clock).expect("stash");
        assert_eq!(stash.items.len(), 37);
        let warning = provider.warning().expect("warning");
        assert!(
            warning.contains("unnamed slot(s) could not be read"),
            "{warning}"
        );
        assert!(warning.contains("slot 117,630"), "{warning}");
    }

    #[test]
    fn a_debug_scan_writes_an_overlay_and_report() {
        let (frame, _) = synthetic_tab("currency");
        let directory = tempfile::tempdir().expect("tempdir");
        let provider = provider(frame).with_debug(Some(directory.path().to_owned()));
        let clock = FakeClock::new(1_000);
        provider.load_stash(&request(), &clock).expect("stash");
        let scan = directory.path().join("scan-1000");
        assert!(scan.join("frame.png").exists());
        assert!(scan.join("overlay.png").exists());
        let report: serde_json::Value =
            serde_json::from_slice(&std::fs::read(scan.join("report.json")).expect("report"))
                .expect("json");
        assert_eq!(report["tab"], "currency");
        assert_eq!(report["slots"].as_array().expect("slots").len(), 52);
    }

    #[test]
    fn a_blank_frame_is_a_typed_error() {
        let provider = provider(RgbImage::from_pixel(1000, 900, Rgb([7, 7, 7])));
        let clock = FakeClock::new(1_000);
        let error = provider.load_stash(&request(), &clock).expect_err("error");
        assert!(matches!(error, ProviderError::Unavailable { .. }));
    }
}
