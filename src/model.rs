//! Core data types. No I/O, no formatting, no terminal knowledge.

use serde::{Deserialize, Serialize};

/// Milliseconds since the Unix epoch, UTC. All time in the app is this type.
pub type Timestamp = i64;

/// Which game the data belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Game {
    Poe1,
    Poe2,
}

impl Game {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Poe1 => "poe1",
            Self::Poe2 => "poe2",
        }
    }

    /// Parse the stable string form (`poe1`/`poe2`).
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "poe1" => Some(Self::Poe1),
            "poe2" => Some(Self::Poe2),
            _ => None,
        }
    }

    /// League used when the caller does not pass `--league`.
    ///
    /// Only a UI/database fallback: every live provider resolves the league from its API
    /// (`/account/leagues` for the official source, the stash page for Wealthy Exile). PoE1 uses
    /// the permanent `Standard` league so an ended challenge league (for example `Allflame`) is
    /// never picked by default.
    pub fn default_league(self) -> &'static str {
        match self {
            Self::Poe1 => "Standard",
            Self::Poe2 => "Forbidden Rites",
        }
    }
}

impl std::fmt::Display for Game {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Where the data comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// Seeded, deterministic, fully offline.
    Mock,
    /// A checked-in synthetic stash priced with real Path of Exile 1 economy data.
    Poe1,
    /// Live Wealthy Exile stash plus poe.ninja prices.
    Live,
    /// Live Path of Exile 1 stashes from GGG's official OAuth API plus poe.ninja prices.
    Ggg,
    /// Public Path of Exile 2 trade listings (temporary PoE 2 source).
    Public,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mock => "mock",
            Self::Poe1 => "poe1",
            Self::Live => "live",
            Self::Ggg => "ggg",
            Self::Public => "public",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "mock" => Some(Self::Mock),
            "poe1" => Some(Self::Poe1),
            "live" => Some(Self::Live),
            "ggg" => Some(Self::Ggg),
            "public" => Some(Self::Public),
            _ => None,
        }
    }

    /// The game this source is forced to, if any: public trade listings are PoE 2 only.
    pub fn forced_game(self) -> Option<Game> {
        match self {
            Self::Public => Some(Game::Poe2),
            _ => None,
        }
    }

    /// Resolve the effective game for a source. A PoE 2-only source overrides the requested game.
    pub fn resolve_game(self, requested: Game) -> Game {
        self.forced_game().unwrap_or(requested)
    }

    /// Route the temporary PoE 2 path through the public source while the official GGG PoE 2 stash
    /// realm is unavailable. Switching Public back to PoE 1 returns to the official GGG source.
    pub fn routed(self, game: Game) -> Self {
        match (self, game) {
            (Self::Ggg, Game::Poe2) => Self::Public,
            (Self::Public, Game::Poe1) => Self::Ggg,
            _ => self,
        }
    }
}

impl std::fmt::Display for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One stash tab, as far as the UI needs it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StashTab {
    /// Opaque provider id. For mock data this is a slug; live data may only have a numeric id.
    pub id: String,
    /// Display name (the user's tab name).
    pub name: String,
    /// Provider-supplied colour, e.g. `#aabbcc`. `None` means "no colour known".
    pub colour: Option<String>,
    /// Zero-based position in the stash.
    pub position: u32,
    /// Number of items attributed to this tab.
    pub item_count: u64,
    /// Total value of the tab in chaos-equivalent, as stored with the snapshot.
    #[serde(default)]
    pub total_chaos: f64,
    /// True when this tab was carried forward from the previous snapshot after a partial sync.
    #[serde(default)]
    pub stale: bool,
    /// Provider tab type (`CurrencyStash`, `MapStash`, …), shown as a hint in the tab tracker.
    /// `None` when the source does not report one (mock, fixtures, Wealthy Exile).
    #[serde(default)]
    pub kind: Option<String>,
}

/// One row of the stash.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StashItem {
    pub name: String,
    /// Display name of the tab this item was found in.
    pub tab: String,
    /// Economy category (`Currency`, `Fragments`, `Divination Cards`, …).
    pub category: String,
    pub quantity: u64,
    /// Unit price in chaos-equivalent, as supplied by the stash provider.
    pub unit_price_chaos: f64,
    /// Optional icon URL.
    pub icon_url: Option<String>,
}

impl StashItem {
    /// Total value in chaos-equivalent.
    pub fn total_chaos(&self) -> f64 {
        self.quantity as f64 * self.unit_price_chaos
    }
}

/// A stash as returned by a [`crate::providers::StashProvider`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StashData {
    pub items: Vec<StashItem>,
    pub tabs: Vec<StashTab>,
    /// When the provider says the stash was synced (or when it was read, if unknown).
    pub synced_at: Timestamp,
    /// When *we* read it.
    pub read_at: Timestamp,
    /// League reported by the provider for this stash, when it knows one.
    #[serde(default)]
    pub league: Option<String>,
}

/// Where poe.ninja keeps the price history for one priced line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "market", rename_all = "snake_case")]
pub enum PriceHistoryMarket {
    /// A currency/exchange line. `details_id` is the poe.ninja detail slug.
    Exchange {
        details_id: String,
        type_name: String,
    },
    /// A Path of Exile 1 stash-item line, addressed by its detail slug.
    Poe1Item {
        details_id: String,
        type_name: String,
    },
    /// A Path of Exile 2 stash-item line, addressed by its numeric id.
    Poe2Item { id: i64, type_name: String },
}

/// The small amount of metadata the price sync must retain for a later history request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PriceHistoryRef {
    pub market: PriceHistoryMarket,
    #[serde(default)]
    pub icon_url: Option<String>,
}

/// Prices from a [`crate::providers::PriceProvider`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PriceData {
    /// Chaos per divine orb, in effect at this snapshot.
    pub chaos_per_divine: f64,
    /// Item name (normalised) -> chaos value, from poe.ninja.
    #[serde(default)]
    pub prices: std::collections::BTreeMap<String, f64>,
    /// Item name (normalised) -> where its poe.ninja price history lives.
    #[serde(default)]
    pub history: std::collections::BTreeMap<String, PriceHistoryRef>,
    /// Item name (normalised) -> economy category derived from the poe.ninja overview type.
    #[serde(default)]
    pub categories: std::collections::BTreeMap<String, String>,
}

impl PriceData {
    /// Normalised lookup for a stash row. Matches the direct name first and then the base name
    /// before a `" - "` suffix, exactly like `sync::apply_prices`.
    pub fn price_for(&self, name: &str) -> Option<f64> {
        self.prices.get(&normalise_name(name)).copied().or_else(|| {
            let base = name.split(" - ").next().unwrap_or(name);
            self.prices.get(&normalise_name(base)).copied()
        })
    }

    /// The history reference for a stash row, with the same base-name fallback.
    pub fn history_for(&self, name: &str) -> Option<&PriceHistoryRef> {
        self.history.get(&normalise_name(name)).or_else(|| {
            let base = name.split(" - ").next().unwrap_or(name);
            self.history.get(&normalise_name(base))
        })
    }

    /// The poe.ninja economy category for a stash row, with the same base-name fallback.
    pub fn category_for(&self, name: &str) -> Option<&str> {
        self.categories
            .get(&normalise_name(name))
            .map(String::as_str)
            .or_else(|| {
                let base = name.split(" - ").next().unwrap_or(name);
                self.categories
                    .get(&normalise_name(base))
                    .map(String::as_str)
            })
    }
}

/// Lowercase, accent-free-ish slug shared by prices and history metadata.
pub fn normalise_name(name: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for character in name.chars().flat_map(char::to_lowercase) {
        if character.is_alphanumeric() {
            out.push(character);
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
    }
    out.trim_matches('-').to_owned()
}

/// One snapshot reduced to what range calculations need.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapshotPoint {
    pub id: i64,
    pub taken_at: Timestamp,
    /// Sum of `quantity * unit_price_chaos` over the snapshot's items.
    pub total_chaos: f64,
    /// The divine rate that was in effect when this snapshot was taken.
    pub divine_rate_chaos: f64,
}

impl SnapshotPoint {
    /// This snapshot's wealth in divines, at its own rate (never recalculated later).
    pub fn total_divines(&self) -> Option<f64> {
        crate::money::to_divines(self.total_chaos, self.divine_rate_chaos)
    }
}

/// A stored snapshot. Written by the store in Milestone 2.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub id: Option<i64>,
    pub taken_at: Timestamp,
    pub game: Game,
    pub league: String,
    pub divine_rate_chaos: f64,
    pub items: Vec<StashItem>,
    pub tabs: Vec<StashTab>,
    /// True when some tabs are stale carried-forward data.
    #[serde(default)]
    pub partial: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_totals_are_quantity_times_unit_price() {
        let item = StashItem {
            name: "Chaos Orb".to_owned(),
            tab: "$$$".to_owned(),
            category: "Currency".to_owned(),
            quantity: 617,
            unit_price_chaos: 1.0,
            icon_url: None,
        };
        assert_eq!(item.total_chaos(), 617.0);
    }

    #[test]
    fn price_data_categories_use_the_normalised_name_and_base_fallback() {
        let mut categories = std::collections::BTreeMap::new();
        categories.insert("divine-orb".to_owned(), "Currency".to_owned());
        categories.insert("thunderstorm".to_owned(), "Skill Gems".to_owned());
        let prices = PriceData {
            chaos_per_divine: 10.0,
            prices: Default::default(),
            history: Default::default(),
            categories,
        };
        assert_eq!(prices.category_for("Divine Orb"), Some("Currency"));
        assert_eq!(
            prices.category_for("Thunderstorm - 20/0"),
            Some("Skill Gems")
        );
        assert_eq!(prices.category_for("Unknown Thing"), None);
    }

    #[test]
    fn games_and_sources_have_stable_strings() {
        assert_eq!(Game::Poe1.as_str(), "poe1");
        assert_eq!(Game::Poe2.as_str(), "poe2");
        assert_eq!(Source::Mock.as_str(), "mock");
        assert_eq!(Source::Live.as_str(), "live");
        assert_eq!(Source::Ggg.as_str(), "ggg");
        assert_eq!(Source::Public.as_str(), "public");
        assert_eq!(Source::parse("public"), Some(Source::Public));
        assert_eq!(Source::parse("nope"), None);
        assert_eq!(Game::Poe2.default_league(), "Forbidden Rites");
    }

    #[test]
    fn public_and_official_poe2_routes_follow_the_plan() {
        assert_eq!(Source::Public.forced_game(), Some(Game::Poe2));
        assert_eq!(Source::Public.resolve_game(Game::Poe1), Game::Poe2);
        assert_eq!(Source::Ggg.resolve_game(Game::Poe2), Game::Poe2);
        assert_eq!(Source::Ggg.routed(Game::Poe2), Source::Public);
        assert_eq!(Source::Public.routed(Game::Poe1), Source::Ggg);
        assert_eq!(Source::Public.routed(Game::Poe2), Source::Public);
        assert_eq!(Source::Ggg.routed(Game::Poe1), Source::Ggg);
        assert_eq!(Source::Mock.routed(Game::Poe2), Source::Mock);
        assert_eq!(Source::Poe1.routed(Game::Poe1), Source::Poe1);
    }
}
