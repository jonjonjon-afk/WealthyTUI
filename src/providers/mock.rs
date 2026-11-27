//! Seeded, deterministic mock stash. No network, no clock reads except through [`Clock`].
//!
//! Prices are generated as a fraction of one divine (`divine_value`), then multiplied by the
//! game's chaos-per-divine rate, so the same catalogue looks plausible in both games. Everything
//! here is **synthetic** and is labelled as such by the UI and the dump.

use crate::clock::Clock;
use crate::model::{Game, PriceData, StashData, StashItem, StashTab};

use super::{LoadRequest, PriceProvider, ProviderError, StashProvider};

/// One catalogue entry.
struct Entry {
    name: &'static str,
    tab: &'static str,
    category: &'static str,
    /// Unit price as a fraction of one divine orb.
    divine_value: f64,
    min_quantity: u64,
    max_quantity: u64,
    /// Chaos orb is always exactly one chaos, independent of the divine rate.
    one_chaos: bool,
    /// Divine orb is always exactly one divine (no drift); it defines the rate.
    is_divine: bool,
}

// Synthetic tab names. They deliberately do **not** reuse the screenshot's/real account's names.
const TAB_COLOURS: &[(&str, &str)] = &[
    ("Misc Stash", "#6b7280"),
    ("Currency Stash", "#c9a227"),
    ("Fragment Stash", "#7c3aed"),
    ("Map Stash", "#b45309"),
    ("Gem Stash", "#b91c1c"),
    ("Unique Stash", "#15803d"),
    ("Delirium Stash", "#2563eb"),
    ("Essence Stash", "#0f766e"),
];

const CATALOGUE: &[Entry] = &[
    // $$$ — currency
    Entry {
        name: "Divine Orb",
        tab: "Currency Stash",
        category: "Currency",
        divine_value: 1.0,
        min_quantity: 4,
        max_quantity: 12,
        one_chaos: false,
        is_divine: true,
    },
    Entry {
        name: "Chaos Orb",
        tab: "Currency Stash",
        category: "Currency",
        divine_value: 0.0,
        min_quantity: 400,
        max_quantity: 900,
        one_chaos: true,
        is_divine: false,
    },
    Entry {
        name: "Exalted Orb",
        tab: "Currency Stash",
        category: "Currency",
        divine_value: 0.00145,
        min_quantity: 500,
        max_quantity: 2_000,
        one_chaos: false,
        is_divine: false,
    },
    Entry {
        name: "Orb of Annulment",
        tab: "Currency Stash",
        category: "Currency",
        divine_value: 0.12,
        min_quantity: 10,
        max_quantity: 60,
        one_chaos: false,
        is_divine: false,
    },
    Entry {
        name: "Regal Orb",
        tab: "Currency Stash",
        category: "Currency",
        divine_value: 0.004,
        min_quantity: 100,
        max_quantity: 400,
        one_chaos: false,
        is_divine: false,
    },
    Entry {
        name: "Artificer's Orb",
        tab: "Currency Stash",
        category: "Currency",
        divine_value: 0.02,
        min_quantity: 40,
        max_quantity: 140,
        one_chaos: false,
        is_divine: false,
    },
    // dump — mixed low value
    Entry {
        name: "Rogue's Marker",
        tab: "Misc Stash",
        category: "Currency",
        divine_value: 0.000_015_2,
        min_quantity: 20_000,
        max_quantity: 60_000,
        one_chaos: false,
        is_divine: false,
    },
    Entry {
        name: "Scroll of Wisdom",
        tab: "Misc Stash",
        category: "Currency",
        divine_value: 0.000_5,
        min_quantity: 200,
        max_quantity: 900,
        one_chaos: false,
        is_divine: false,
    },
    Entry {
        name: "Chromatic Orb",
        tab: "Misc Stash",
        category: "Currency",
        divine_value: 0.011,
        min_quantity: 8,
        max_quantity: 40,
        one_chaos: false,
        is_divine: false,
    },
    Entry {
        name: "Prismatic Catalyst",
        tab: "Misc Stash",
        category: "Currency",
        divine_value: 0.21,
        min_quantity: 1,
        max_quantity: 5,
        one_chaos: false,
        is_divine: false,
    },
    // FRAGS
    Entry {
        name: "Breach Splinter",
        tab: "Fragment Stash",
        category: "Fragments",
        divine_value: 0.003,
        min_quantity: 900,
        max_quantity: 4_000,
        one_chaos: false,
        is_divine: false,
    },
    Entry {
        name: "Simulacrum Splinter",
        tab: "Fragment Stash",
        category: "Fragments",
        divine_value: 0.02,
        min_quantity: 80,
        max_quantity: 300,
        one_chaos: false,
        is_divine: false,
    },
    Entry {
        name: "Expedition Logbook",
        tab: "Fragment Stash",
        category: "Fragments",
        divine_value: 0.15,
        min_quantity: 4,
        max_quantity: 20,
        one_chaos: false,
        is_divine: false,
    },
    // MAP
    Entry {
        name: "Precursor Tablet (Irradiated)",
        tab: "Map Stash",
        category: "Tablets",
        divine_value: 0.3,
        min_quantity: 2,
        max_quantity: 10,
        one_chaos: false,
        is_divine: false,
    },
    Entry {
        name: "Waystone (Tier 15)",
        tab: "Map Stash",
        category: "Maps",
        divine_value: 0.05,
        min_quantity: 20,
        max_quantity: 90,
        one_chaos: false,
        is_divine: false,
    },
    // GEM
    Entry {
        name: "Uncut Skill Gem (Level 19)",
        tab: "Gem Stash",
        category: "Skill Gems",
        divine_value: 0.6,
        min_quantity: 1,
        max_quantity: 6,
        one_chaos: false,
        is_divine: false,
    },
    Entry {
        name: "Uncut Support Gem (Level 18)",
        tab: "Gem Stash",
        category: "Skill Gems",
        divine_value: 0.09,
        min_quantity: 4,
        max_quantity: 20,
        one_chaos: false,
        is_divine: false,
    },
    Entry {
        name: "Thunderstorm - 20/0",
        tab: "Gem Stash",
        category: "Skill Gems",
        divine_value: 1.0,
        min_quantity: 1,
        max_quantity: 2,
        one_chaos: false,
        is_divine: false,
    },
    // Uniq
    Entry {
        name: "Widowhail",
        tab: "Unique Stash",
        category: "Unique Weapons",
        divine_value: 0.0015,
        min_quantity: 1,
        max_quantity: 5,
        one_chaos: false,
        is_divine: false,
    },
    Entry {
        name: "The Three Dragons",
        tab: "Unique Stash",
        category: "Unique Armours",
        divine_value: 0.02,
        min_quantity: 1,
        max_quantity: 3,
        one_chaos: false,
        is_divine: false,
    },
    Entry {
        name: "Morior Invictus",
        tab: "Unique Stash",
        category: "Unique Armours",
        divine_value: 0.5,
        min_quantity: 1,
        max_quantity: 2,
        one_chaos: false,
        is_divine: false,
    },
    // DELI
    Entry {
        name: "Liquid Emotion (Ire)",
        tab: "Delirium Stash",
        category: "Delirium Orbs",
        divine_value: 0.04,
        min_quantity: 20,
        max_quantity: 90,
        one_chaos: false,
        is_divine: false,
    },
    Entry {
        name: "Liquid Emotion (Guilt)",
        tab: "Delirium Stash",
        category: "Delirium Orbs",
        divine_value: 0.11,
        min_quantity: 8,
        max_quantity: 40,
        one_chaos: false,
        is_divine: false,
    },
    // ESS
    Entry {
        name: "Essence of the Body",
        tab: "Essence Stash",
        category: "Essences",
        divine_value: 0.03,
        min_quantity: 60,
        max_quantity: 200,
        one_chaos: false,
        is_divine: false,
    },
    Entry {
        name: "Greater Essence of Haste",
        tab: "Essence Stash",
        category: "Essences",
        divine_value: 0.2,
        min_quantity: 6,
        max_quantity: 30,
        one_chaos: false,
        is_divine: false,
    },
    Entry {
        name: "Perfect Essence of Flames",
        tab: "Essence Stash",
        category: "Essences",
        divine_value: 0.9,
        min_quantity: 1,
        max_quantity: 6,
        one_chaos: false,
        is_divine: false,
    },
    // Cards
    Entry {
        name: "The Journalist",
        tab: "Misc Stash",
        category: "Divination Cards",
        divine_value: 0.54,
        min_quantity: 1,
        max_quantity: 3,
        one_chaos: false,
        is_divine: false,
    },
    Entry {
        name: "Harvest Scarab of Doubling",
        tab: "Fragment Stash",
        category: "Scarabs",
        divine_value: 0.35,
        min_quantity: 1,
        max_quantity: 4,
        one_chaos: false,
        is_divine: false,
    },
];

/// Chaos per divine used by the mock source. Fixed so tests and demos are reproducible.
pub fn mock_rate(game: Game) -> f64 {
    match game {
        Game::Poe1 => 394.2,
        Game::Poe2 => 9.61,
    }
}

pub const DEFAULT_MOCK_ITEMS: usize = 28;

/// Deterministic mock provider.
#[derive(Debug, Clone)]
pub struct MockProvider {
    seed: u64,
    /// `--mock-divine-rate` override, in chaos per divine.
    divine_rate: Option<f64>,
    /// `--mock-items`; the catalogue repeats with `#N` suffixes above 28.
    item_count: usize,
}

impl MockProvider {
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            divine_rate: None,
            item_count: DEFAULT_MOCK_ITEMS,
        }
    }

    /// Same as [`MockProvider::new`], optionally overriding the chaos-per-divine rate.
    pub fn with_rate(seed: u64, divine_rate: Option<f64>) -> Self {
        Self {
            seed,
            divine_rate,
            item_count: DEFAULT_MOCK_ITEMS,
        }
    }

    pub fn with_options(seed: u64, divine_rate: Option<f64>, item_count: usize) -> Self {
        Self {
            seed,
            divine_rate,
            item_count: item_count.max(1),
        }
    }

    fn rate(&self, game: Game) -> f64 {
        self.divine_rate.unwrap_or_else(|| mock_rate(game))
    }

    fn build_items(&self, request: &LoadRequest, clock: &dyn Clock) -> Vec<StashItem> {
        let rate = self.rate(request.game);
        let hour = clock.now().div_euclid(3_600_000) as u64;
        (0..self.item_count)
            .map(|index| {
                let entry = &CATALOGUE[index % CATALOGUE.len()];
                let copy = index / CATALOGUE.len();
                let name = if copy == 0 {
                    entry.name.to_owned()
                } else {
                    format!("{} #{}", entry.name, copy + 1)
                };
                let quantity = quantity_for(self.seed, index as u64, entry);
                let unit_price_chaos = if entry.one_chaos {
                    1.0
                } else if entry.is_divine {
                    rate
                } else {
                    entry.divine_value * rate * drift(self.seed, index as u64, hour)
                };
                StashItem {
                    name,
                    tab: entry.tab.to_owned(),
                    category: entry.category.to_owned(),
                    quantity,
                    unit_price_chaos,
                    icon_url: None,
                }
            })
            .collect()
    }

    fn build_tabs(items: &[StashItem]) -> Vec<StashTab> {
        TAB_COLOURS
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
                    stale: false,
                    kind: Some(kind_for(name)),
                }
            })
            .collect()
    }
}

impl StashProvider for MockProvider {
    fn name(&self) -> &'static str {
        "mock"
    }

    fn load_stash(
        &self,
        request: &LoadRequest,
        clock: &dyn Clock,
    ) -> Result<StashData, ProviderError> {
        let items = self.build_items(request, clock);
        if items.is_empty() {
            return Err(ProviderError::Empty { provider: "mock" });
        }
        let now = clock.now();
        Ok(StashData {
            tabs: Self::build_tabs(&items),
            items,
            // Pretend Wealthy Exile last synced 90 seconds ago.
            synced_at: now.saturating_sub(90_000),
            read_at: now,
            league: None,
        })
    }
}

impl PriceProvider for MockProvider {
    fn load_prices(&self, request: &LoadRequest) -> Result<PriceData, ProviderError> {
        Ok(PriceData {
            chaos_per_divine: self.rate(request.game),
            prices: Default::default(),
            history: Default::default(),
        })
    }
}

fn quantity_for(seed: u64, index: u64, entry: &Entry) -> u64 {
    let mut rng = SplitMix64::new(mix(seed, index, 0x51ed_2701));
    let span = entry.max_quantity - entry.min_quantity + 1;
    entry.min_quantity + (rng.unit() * span as f64) as u64
}

fn drift(seed: u64, index: u64, hour: u64) -> f64 {
    let mut rng = SplitMix64::new(mix(seed ^ hour, index, 0xc2b2_ae35));
    1.0 + (rng.unit() * 2.0 - 1.0) * 0.04
}

fn mix(seed: u64, index: u64, salt: u64) -> u64 {
    let mut value = seed ^ salt;
    value = value.wrapping_add(index.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    value ^= value >> 33;
    value = value.wrapping_mul(0xff51_afd7_ed55_8ccd);
    value ^= value >> 33;
    value
}

/// SplitMix64: tiny, deterministic, no dependency.
struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(state: u64) -> Self {
        Self { state }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `[0, 1)`.
    fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// A synthetic tab type for the mock, so the tab tracker shows the same kind hints as live data.
fn kind_for(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    for (needle, kind) in [
        ("currency", "CurrencyStash"),
        ("fragment", "FragmentStash"),
        ("map", "MapStash"),
        ("gem", "GemStash"),
        ("essence", "EssenceStash"),
        ("unique", "PremiumStash"),
        ("delirium", "DeliriumStash"),
    ] {
        if lower.contains(needle) {
            return kind.to_owned();
        }
    }
    "NormalStash".to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FakeClock;

    fn request(game: Game) -> LoadRequest {
        LoadRequest {
            game,
            league: None,
            seed: 1337,
            tabs: None,
        }
    }

    #[test]
    fn loading_is_deterministic_for_the_same_clock_and_seed() {
        let clock = FakeClock::new(1_700_000_000_000);
        let provider = MockProvider::new(1337);
        let first = provider.load_stash(&request(Game::Poe2), &clock).unwrap();
        let second = provider.load_stash(&request(Game::Poe2), &clock).unwrap();
        assert_eq!(first, second);
    }

    #[test]
    fn different_seeds_produce_different_quantities() {
        let clock = FakeClock::new(1_700_000_000_000);
        let a = MockProvider::new(1)
            .load_stash(&request(Game::Poe2), &clock)
            .unwrap();
        let b = MockProvider::new(2)
            .load_stash(&request(Game::Poe2), &clock)
            .unwrap();
        assert_ne!(a.items, b.items);
    }

    #[test]
    fn every_tab_matches_at_least_one_item_and_every_item_has_a_tab() {
        let clock = FakeClock::new(1_700_000_000_000);
        let data = MockProvider::new(1337)
            .load_stash(&request(Game::Poe1), &clock)
            .unwrap();
        for tab in &data.tabs {
            assert!(
                data.items.iter().any(|item| item.tab == tab.name),
                "tab {} has no items",
                tab.name
            );
            assert!(tab.colour.is_some());
        }
        for item in &data.items {
            assert!(
                data.tabs.iter().any(|tab| tab.name == item.tab),
                "item {} has an unknown tab {}",
                item.name,
                item.tab
            );
        }
    }

    #[test]
    fn quantities_and_prices_are_positive() {
        let clock = FakeClock::new(1_700_000_000_000);
        let data = MockProvider::new(1337)
            .load_stash(&request(Game::Poe2), &clock)
            .unwrap();
        for item in &data.items {
            assert!(item.quantity > 0, "{} has no quantity", item.name);
            assert!(item.unit_price_chaos > 0.0, "{} has no price", item.name);
        }
    }

    #[test]
    fn chaos_is_always_one_chaos_and_divine_matches_the_rate() {
        let clock = FakeClock::new(1_700_000_000_000);
        let data = MockProvider::new(9)
            .load_stash(&request(Game::Poe2), &clock)
            .unwrap();
        let chaos = data
            .items
            .iter()
            .find(|item| item.name == "Chaos Orb")
            .unwrap();
        assert_eq!(chaos.unit_price_chaos, 1.0);
        let divine = data
            .items
            .iter()
            .find(|item| item.name == "Divine Orb")
            .unwrap();
        assert!((divine.unit_price_chaos - mock_rate(Game::Poe2)).abs() < 1e-9);
    }

    #[test]
    fn prices_drift_between_hours() {
        let clock = FakeClock::new(1_700_000_000_000);
        let provider = MockProvider::new(1337);
        let first = provider.load_stash(&request(Game::Poe2), &clock).unwrap();
        clock.advance(3_600_000);
        let second = provider.load_stash(&request(Game::Poe2), &clock).unwrap();
        assert_ne!(first.items, second.items);
    }

    #[test]
    fn a_rate_override_is_used_for_both_games() {
        let provider = MockProvider::with_rate(1337, Some(394.0));
        let clock = FakeClock::new(1_700_000_000_000);
        for game in [Game::Poe1, Game::Poe2] {
            assert_eq!(
                provider
                    .load_prices(&request(game))
                    .unwrap()
                    .chaos_per_divine,
                394.0
            );
            let data = provider.load_stash(&request(game), &clock).unwrap();
            let divine = data
                .items
                .iter()
                .find(|item| item.name == "Divine Orb")
                .unwrap();
            assert_eq!(divine.unit_price_chaos, 394.0);
        }
    }

    #[test]
    fn item_count_override_repeats_the_catalogue_with_unique_names() {
        let clock = FakeClock::new(1_800_000_000_000);
        let data = MockProvider::with_options(1337, Some(394.0), 5_000)
            .load_stash(&request(Game::Poe2), &clock)
            .unwrap();
        assert_eq!(data.items.len(), 5_000);
        let names: std::collections::BTreeSet<&str> =
            data.items.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names.len(), 5_000, "names must stay unique");
        assert!(data.tabs.iter().all(|tab| tab.item_count > 0));
    }

    #[test]
    fn tab_names_are_synthetic_not_real_account_names() {
        let clock = FakeClock::new(1_800_000_000_000);
        let data = MockProvider::new(1337)
            .load_stash(&request(Game::Poe2), &clock)
            .unwrap();
        let names: Vec<&str> = data.tabs.iter().map(|tab| tab.name.as_str()).collect();
        for forbidden in ["dump", "$$$", "FRAGS", "MAP", "GEM", "Uniq", "DELI", "ESS"] {
            assert!(!names.contains(&forbidden), "mock tab reused {forbidden}");
        }
        assert!(names.contains(&"Currency Stash"));
        assert!(names.contains(&"Gem Stash"));
    }

    #[test]
    fn price_provider_reports_the_game_rate() {
        let provider = MockProvider::new(1);
        assert_eq!(
            provider
                .load_prices(&request(Game::Poe1))
                .unwrap()
                .chaos_per_divine,
            mock_rate(Game::Poe1)
        );
        assert_eq!(StashProvider::name(&provider), "mock");
    }
}
