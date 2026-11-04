//! Checked-in, screenshot-derived Path of Exile 1 fixture at the golden 394c divine rate.
//!
//! This is **synthetic**: quantities, unit prices and tab colours come from the SPEC's golden table
//! and the layout screenshot. It exists so the UI can be built and snapshotted before live data.
//! It never touches the network and only works with `--game poe1`.

use crate::clock::Clock;
use crate::model::{Game, PriceData, StashData, StashItem, StashTab};

use super::{LoadRequest, PriceProvider, ProviderError, StashProvider};

/// The implied divine rate of the screenshot (SPEC §6).
pub const FIXTURE_DIVINE_RATE: f64 = 394.0;

struct Row {
    name: &'static str,
    tab: &'static str,
    category: &'static str,
    quantity: u64,
    unit_price_chaos: f64,
}

/// Rows visible in the screenshot (the golden table plus the readable extra rows).
const ROWS: &[Row] = &[
    Row {
        name: "Divine Orb",
        tab: "$$$",
        category: "Currency",
        quantity: 8,
        unit_price_chaos: 394.0,
    },
    Row {
        name: "Chaos Orb",
        tab: "$$$",
        category: "Currency",
        quantity: 617,
        unit_price_chaos: 1.0,
    },
    Row {
        name: "Thunderstorm - 20/0",
        tab: "GEM",
        category: "Skill Gems",
        quantity: 1,
        unit_price_chaos: 394.0,
    },
    Row {
        name: "Rogue's Marker",
        tab: "$$$",
        category: "Currency",
        quantity: 48_213,
        unit_price_chaos: 0.006,
    },
    Row {
        name: "Vivid Crystallised Life",
        tab: "$$$",
        category: "Currency",
        quantity: 1_356,
        unit_price_chaos: 0.2,
    },
    Row {
        name: "The Journalist",
        tab: "DIVINATION",
        category: "Divination Cards",
        quantity: 1,
        unit_price_chaos: 212.0,
    },
    Row {
        name: "Harvest Scarab of Doubling",
        tab: "FRAGS",
        category: "Scarabs",
        quantity: 1,
        unit_price_chaos: 137.0,
    },
    Row {
        name: "Scroll of Wisdom",
        tab: "$$$",
        category: "Currency",
        quantity: 433,
        unit_price_chaos: 0.2,
    },
    Row {
        name: "Prismatic Catalyst",
        tab: "$$$",
        category: "Currency",
        quantity: 1,
        unit_price_chaos: 84.0,
    },
    Row {
        name: "Chromatic Orb",
        tab: "$$$",
        category: "Currency",
        quantity: 16,
        unit_price_chaos: 4.3,
    },
    // Extra rows readable in the screenshot, kept to fill the table and exercise truncation.
    Row {
        name: "Wand Attacks deal 12% increased Damage",
        tab: "dump",
        category: "Skill Gems",
        quantity: 1,
        unit_price_chaos: 394.0,
    },
    Row {
        name: "Less Duration Support",
        tab: "GEM",
        category: "Skill Gems",
        quantity: 1,
        unit_price_chaos: 103.0,
    },
    Row {
        name: "The Coward's Trial",
        tab: "MAP",
        category: "Maps",
        quantity: 1,
        unit_price_chaos: 100.0,
    },
    Row {
        name: "Automation - 1/23",
        tab: "GEM",
        category: "Skill Gems",
        quantity: 1,
        unit_price_chaos: 77.0,
    },
    Row {
        name: "Scarab of Wisp",
        tab: "FRAGS",
        category: "Scarabs",
        quantity: 2,
        unit_price_chaos: 34.0,
    },
];

/// Tab order, names and approximate colours from the screenshot.
const TABS: &[(&str, &str)] = &[
    ("dump", "#6b7280"),
    ("$$$", "#c9a227"),
    ("FRAGS", "#7c3aed"),
    ("MAP", "#b45309"),
    ("DIVINATION", "#b91c1c"),
    ("GEM", "#15803d"),
    ("Uniq", "#2563eb"),
    ("DELI", "#0f766e"),
    ("ESS", "#7e22ce"),
];

#[derive(Debug, Clone, Copy, Default)]
pub struct Poe1FixtureProvider;

impl Poe1FixtureProvider {
    pub fn new() -> Self {
        Self
    }

    fn build() -> StashData {
        let items: Vec<StashItem> = ROWS
            .iter()
            .map(|row| StashItem {
                name: row.name.to_owned(),
                tab: row.tab.to_owned(),
                category: row.category.to_owned(),
                quantity: row.quantity,
                unit_price_chaos: row.unit_price_chaos,
                icon_url: None,
            })
            .collect();
        let tabs = TABS
            .iter()
            .enumerate()
            .map(|(position, (name, colour))| {
                let tab_items: Vec<&StashItem> =
                    items.iter().filter(|item| item.tab == *name).collect();
                StashTab {
                    id: name.to_ascii_lowercase(),
                    name: (*name).to_owned(),
                    colour: Some((*colour).to_owned()),
                    position: position as u32,
                    item_count: tab_items.len() as u64,
                    total_chaos: tab_items.iter().map(|item| item.total_chaos()).sum(),
                }
            })
            .collect();
        StashData {
            items,
            tabs,
            synced_at: 0, // filled per request
            read_at: 0,
        }
    }
}

impl StashProvider for Poe1FixtureProvider {
    fn name(&self) -> &'static str {
        "poe1"
    }

    fn load_stash(
        &self,
        request: &LoadRequest,
        clock: &dyn Clock,
    ) -> Result<StashData, ProviderError> {
        if request.game != Game::Poe1 {
            return Err(ProviderError::Unavailable {
                provider: "poe1 fixture",
                detail: "the checked-in fixture is Path of Exile 1; use --game poe1".to_owned(),
            });
        }
        let now = clock.now();
        let mut data = Self::build();
        data.synced_at = now.saturating_sub(120_000);
        data.read_at = now;
        Ok(data)
    }
}

impl PriceProvider for Poe1FixtureProvider {
    fn load_prices(&self, request: &LoadRequest) -> Result<PriceData, ProviderError> {
        if request.game != Game::Poe1 {
            return Err(ProviderError::Unavailable {
                provider: "poe1 fixture",
                detail: "the checked-in fixture is Path of Exile 1; use --game poe1".to_owned(),
            });
        }
        Ok(PriceData {
            chaos_per_divine: FIXTURE_DIVINE_RATE,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FakeClock;

    fn request(game: Game) -> LoadRequest {
        LoadRequest {
            game,
            league: None,
            seed: 1,
        }
    }

    #[test]
    fn fixture_has_the_golden_rate_and_rows() {
        let clock = FakeClock::new(1_800_000_000_000);
        let provider = Poe1FixtureProvider::new();
        assert_eq!(
            provider
                .load_prices(&request(Game::Poe1))
                .unwrap()
                .chaos_per_divine,
            394.0
        );
        let data = provider.load_stash(&request(Game::Poe1), &clock).unwrap();
        assert_eq!(data.items.len(), 15);
        assert_eq!(data.tabs.len(), 9);
        assert_eq!(data.read_at, clock.now());
        assert!(data.synced_at < data.read_at);
        assert!(data.tabs.iter().all(|tab| tab.colour.is_some()));
    }

    #[test]
    fn fixture_tab_totals_match_the_items() {
        let clock = FakeClock::new(1_800_000_000_000);
        let data = Poe1FixtureProvider::new()
            .load_stash(&request(Game::Poe1), &clock)
            .unwrap();
        for tab in &data.tabs {
            let expected: f64 = data
                .items
                .iter()
                .filter(|item| item.tab == tab.name)
                .map(|item| item.total_chaos())
                .sum();
            assert!((tab.total_chaos - expected).abs() < 1e-9, "{}", tab.name);
        }
    }

    #[test]
    fn fixture_refuses_poe2() {
        let clock = FakeClock::new(1_800_000_000_000);
        let provider = Poe1FixtureProvider::new();
        assert!(provider.load_stash(&request(Game::Poe2), &clock).is_err());
        assert!(provider.load_prices(&request(Game::Poe2)).is_err());
    }
}
