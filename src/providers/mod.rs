//! Providers are traits so the UI never knows which source is active.
//!
//! Milestone 1 ships only [`MockProvider`]. The live providers arrive in Milestone 6; until then
//! [`for_source`] returns a typed, user-readable error instead of silently falling back to mock
//! data.

pub mod fixture;
pub mod ggg;
pub mod mock;
pub mod poeninja;
pub mod public;
pub mod ratelimit;
pub mod tablets;

pub use fixture::Poe1FixtureProvider;
pub use ggg::{GggConfig, GggProvider};
pub use mock::MockProvider;
pub use public::{PublicClient, PublicConfig, PublicListingSource, PublicProvider, PublicSettings};
pub use tablets::{LiveRegexSource, RegexLoad, RegexSource, SyntheticRegexSource};

use crate::clock::Clock;
use crate::model::{Game, PriceData, StashData, StashItem, StashTab};

/// Build tabs from a tab name/colour table and the items already assigned to those names.
/// `kind_for` maps a tab name to the provider's stash type, or `None` when the source does not
/// report one.
pub(crate) fn build_tabs(
    items: &[StashItem],
    table: &[(&str, &str)],
    kind_for: impl Fn(&str) -> Option<String>,
) -> Vec<StashTab> {
    table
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
                kind: kind_for(name),
            }
        })
        .collect()
}

/// What a provider call needs besides the provider itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadRequest {
    pub game: Game,
    /// `None` means "use the provider's default league".
    pub league: Option<String>,
    pub seed: u64,
    /// Stash tab ids to read. `None` reads every tab; `Some(list)` reads only those, in that
    /// order. An empty list is a deliberate "track nothing": no tab is read.
    pub tabs: Option<Vec<String>>,
}

impl LoadRequest {
    /// The tab filter that applies. `Some(&[])` means "no tabs"; `None` means "all tabs".
    pub fn tab_filter(&self) -> Option<&[String]> {
        self.tabs.as_deref()
    }

    /// The same request, limited to one tab list read: used for `wealthytui tabs` and for the
    /// tracker's own refresh, which must not read any tab's items.
    pub fn tab_list_only(&self) -> bool {
        self.tabs.as_deref() == Some(&[])
    }
}

impl LoadRequest {
    /// The league to use, falling back to the game's default.
    pub fn league(&self) -> &str {
        self.league
            .as_deref()
            .unwrap_or_else(|| self.game.default_league())
    }
}

/// Typed provider failure. The UI turns these into one readable line (Milestone 5).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProviderError {
    #[error("{provider} is not available yet (arrives in {milestone})")]
    NotImplemented {
        provider: &'static str,
        milestone: &'static str,
    },
    #[error("{provider} is unavailable: {detail}")]
    Unavailable {
        provider: &'static str,
        detail: String,
    },
    #[error("{provider} returned data we could not read: {detail}")]
    Malformed {
        provider: &'static str,
        detail: String,
    },
    #[error("{provider} returned an empty stash")]
    Empty { provider: &'static str },
    #[error("{provider} has no price history for this item")]
    NoHistory { provider: &'static str },
    #[error("{provider}: no stash tabs are tracked yet")]
    NoTrackedTabs { provider: &'static str },
    #[error("Session expired — update {variable}")]
    SessionExpired { variable: &'static str },
    #[error("{provider} timed out")]
    Timeout { provider: &'static str },
    #[error("{provider} returned HTTP {status}")]
    Server { provider: &'static str, status: u16 },
    /// Authenticated, but the token does not grant the requested resource (HTTP 403).
    #[error("{provider} refused the request: {detail}")]
    Forbidden {
        provider: &'static str,
        detail: String,
    },
    #[error("{provider} rate-limited us; retrying in {retry_after_secs}s")]
    RateLimited {
        provider: &'static str,
        retry_after_secs: u64,
    },
    #[error("{provider} request was cancelled")]
    Cancelled { provider: &'static str },
}

/// Gives stash items with tab, quantity, unit price, category and optional icon.
pub trait StashProvider: Send + Sync {
    fn name(&self) -> &'static str;
    fn load_stash(
        &self,
        request: &LoadRequest,
        clock: &dyn Clock,
    ) -> Result<StashData, ProviderError>;

    /// Optional one-line warning (e.g. read-only after a missing sync action).
    fn warning(&self) -> Option<String> {
        None
    }
}

/// Gives the chaos↔divine rate (and, later, fallback prices).
pub trait PriceProvider: Send + Sync {
    fn load_prices(&self, request: &LoadRequest) -> Result<PriceData, ProviderError>;
}

/// Loads one item's market price history. This is deliberately separate from stash syncing: a
/// history failure must never prevent a sync or write an empty snapshot.
pub trait PriceHistoryProvider: Send + Sync {
    fn name(&self) -> &'static str;
    fn load_history(
        &self,
        request: &crate::history::HistoryRequest,
    ) -> Result<crate::history::PriceHistory, ProviderError>;
}

/// Deterministic offline history for `--source mock` and `--source poe1`.
pub struct SyntheticHistoryProvider;

impl PriceHistoryProvider for SyntheticHistoryProvider {
    fn name(&self) -> &'static str {
        "synthetic"
    }

    fn load_history(
        &self,
        request: &crate::history::HistoryRequest,
    ) -> Result<crate::history::PriceHistory, ProviderError> {
        Ok(crate::history::synthetic_history(request))
    }
}

/// Resolve the effective source and game for startup.
///
/// The temporary PoE 2 path routes `(Ggg, Poe2)` to `Public`, and switching `Public` back to
/// PoE 1 routes to `Ggg`. `Public` is PoE 2 only: an explicit PoE 1 request with it is a typed
/// unavailable error.
pub fn resolve_source(
    source: crate::model::Source,
    requested_game: Option<Game>,
) -> Result<(crate::model::Source, Game), ProviderError> {
    let requested = requested_game.unwrap_or(Game::Poe1);
    if source == crate::model::Source::Public
        && requested_game.is_some_and(|game| source.resolve_game(game) != game)
    {
        return Err(ProviderError::Unavailable {
            provider: public::PROVIDER_NAME,
            detail: "Path of Exile 2 only: --source public cannot be used with --game poe1; use --source ggg for Path of Exile 1".to_owned(),
        });
    }
    let game = source.resolve_game(requested);
    Ok((source.routed(game), game))
}

/// Build the history provider for a source. Live poe.ninja history is used by the official and
/// public sources; the mock and fixture sources stay offline and deterministic.
pub fn history_for_source(
    source: crate::model::Source,
    game: Game,
) -> Box<dyn PriceHistoryProvider> {
    match source.routed(game) {
        crate::model::Source::Ggg | crate::model::Source::Public => {
            Box::new(poeninja::PoeNinjaProvider::new(game, None))
        }
        crate::model::Source::Mock | crate::model::Source::Poe1 | crate::model::Source::Live => {
            Box::new(SyntheticHistoryProvider)
        }
    }
}

/// The pair selected at runtime by `--source`.
pub struct ProviderSet {
    pub stash: Box<dyn StashProvider>,
    pub prices: Box<dyn PriceProvider>,
}

impl std::fmt::Debug for ProviderSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderSet")
            .field("stash", &self.stash.name())
            .finish()
    }
}

/// Build the provider pair for a runtime source selection.
///
/// Only `mock` is implemented in Milestone 1/2. `poe1` and `live` fail loudly rather than quietly
/// pretending to have data.
// The arguments mirror the CLI/sync config one-for-one; a builder would add indirection without
// hiding anything at the three call sites.
#[allow(clippy::too_many_arguments)]
pub fn for_source(
    source: crate::model::Source,
    seed: u64,
    mock_divine_rate: Option<f64>,
    mock_items: usize,
    game: Game,
    // Only the archived Wealthy Exile source used these; kept so callers stay unchanged. The
    // threshold now filters items in `sync::apply_threshold`, not inside a stash provider.
    _allow_sync_post: bool,
    _price_threshold: Option<f64>,
    cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    ggg: GggConfig,
    public: public::PublicConfig,
) -> Result<ProviderSet, ProviderError> {
    match source.routed(game) {
        crate::model::Source::Mock => {
            let provider = MockProvider::with_options(seed, mock_divine_rate, mock_items);
            Ok(ProviderSet {
                stash: Box::new(provider.clone()),
                prices: Box::new(provider),
            })
        }
        // `Source::Live` (Wealthy Exile) is archived; it cannot be selected any more.
        crate::model::Source::Live => Err(ProviderError::Unavailable {
            provider: "wealthy-exile",
            detail: "the Wealthy Exile source is archived; use --source ggg".to_owned(),
        }),
        crate::model::Source::Poe1 => {
            let fixture = Poe1FixtureProvider::new();
            let prices = poeninja::PoeNinjaProvider::new(Game::Poe1, None);
            Ok(ProviderSet {
                stash: Box::new(fixture),
                prices: Box::new(prices),
            })
        }
        crate::model::Source::Ggg => {
            let config = ggg.with_cancel(cancel);
            let provider = ggg::GggProvider::new(config)?;
            Ok(ProviderSet {
                stash: Box::new(provider),
                prices: Box::new(poeninja::PoeNinjaProvider::new(game, None)),
            })
        }
        crate::model::Source::Public => {
            let config = public.with_cancel(cancel);
            let provider = public::PublicProvider::new(config)?;
            Ok(ProviderSet {
                stash: Box::new(provider),
                prices: Box::new(poeninja::PoeNinjaProvider::new(Game::Poe2, None)),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Source;

    #[test]
    fn the_live_sources_can_be_constructed() {
        for source in [Source::Mock, Source::Poe1, Source::Ggg] {
            assert!(
                for_source(
                    source,
                    1,
                    None,
                    28,
                    Game::Poe1,
                    false,
                    None,
                    None,
                    GggConfig::default(),
                    public::PublicConfig::default(),
                )
                .is_ok(),
                "{source:?}"
            );
        }
        assert!(
            for_source(
                Source::Public,
                1,
                None,
                28,
                Game::Poe2,
                false,
                None,
                None,
                GggConfig::default(),
                public::PublicConfig::default(),
            )
            .is_ok()
        );
    }

    #[test]
    fn source_routing_handles_public_and_ggg_and_rejects_public_poe1() {
        assert_eq!(
            resolve_source(Source::Ggg, Some(Game::Poe2)).unwrap(),
            (Source::Public, Game::Poe2)
        );
        assert_eq!(
            resolve_source(Source::Public, None).unwrap(),
            (Source::Public, Game::Poe2)
        );
        assert_eq!(
            resolve_source(Source::Public, Some(Game::Poe2)).unwrap(),
            (Source::Public, Game::Poe2)
        );
        assert_eq!(
            Source::Public.routed(Game::Poe1),
            Source::Ggg,
            "the game toggle returns Public to GGG on PoE 1"
        );
        let error = resolve_source(Source::Public, Some(Game::Poe1)).unwrap_err();
        assert!(
            matches!(error, ProviderError::Unavailable { .. }),
            "{error:?}"
        );
        assert_eq!(
            resolve_source(Source::Mock, Some(Game::Poe2)).unwrap(),
            (Source::Mock, Game::Poe2)
        );
        assert_eq!(
            resolve_source(Source::Poe1, Some(Game::Poe1)).unwrap(),
            (Source::Poe1, Game::Poe1)
        );
        // Ggg + PoE 2 routes to Public at the provider builder too.
        let set = for_source(
            Source::Ggg,
            1,
            None,
            28,
            Game::Poe2,
            false,
            None,
            None,
            GggConfig::default(),
            public::PublicConfig::default(),
        )
        .unwrap();
        assert_eq!(set.stash.name(), "public");
    }

    #[test]
    fn history_provider_matches_the_source() {
        assert_eq!(
            history_for_source(Source::Mock, Game::Poe2).name(),
            "synthetic"
        );
        assert_eq!(
            history_for_source(Source::Poe1, Game::Poe1).name(),
            "synthetic"
        );
        assert_eq!(
            history_for_source(Source::Ggg, Game::Poe1).name(),
            "poe.ninja"
        );
        assert_eq!(
            history_for_source(Source::Public, Game::Poe2).name(),
            "poe.ninja"
        );
        assert_eq!(
            history_for_source(Source::Ggg, Game::Poe2).name(),
            "poe.ninja",
            "routed PoE 2 uses live poe.ninja history"
        );
        let request = crate::history::HistoryRequest {
            game: Game::Poe1,
            league: "Standard".to_owned(),
            item_name: "Chaos Orb".to_owned(),
            category: "Currency".to_owned(),
            unit_price_chaos: 1.0,
            chaos_per_divine: 394.0,
            now: 1_800_000_000_000,
            reference: None,
        };
        let history = SyntheticHistoryProvider.load_history(&request).unwrap();
        assert_eq!(history.points.len(), crate::history::SYNTHETIC_DAYS);
    }

    #[test]
    fn the_archived_wealthy_exile_source_says_so() {
        let error = for_source(
            Source::Live,
            1,
            None,
            28,
            Game::Poe1,
            false,
            None,
            None,
            GggConfig::default(),
            public::PublicConfig::default(),
        )
        .unwrap_err();
        assert!(error.to_string().contains("archived"), "{error}");
    }

    #[test]
    fn the_shared_tab_builder_counts_items_and_assigns_kinds() {
        let items = vec![
            StashItem {
                name: "Chaos Orb".to_owned(),
                tab: "Currency Stash".to_owned(),
                category: "Currency".to_owned(),
                quantity: 10,
                unit_price_chaos: 1.0,
                icon_url: None,
            },
            StashItem {
                name: "Strand Map".to_owned(),
                tab: "Map Stash".to_owned(),
                category: "Maps".to_owned(),
                quantity: 2,
                unit_price_chaos: 5.0,
                icon_url: None,
            },
        ];
        let tabs = build_tabs(
            &items,
            &[("Currency Stash", "#c9a227"), ("Map Stash", "#b45309")],
            |name| (name == "Map Stash").then(|| "MapStash".to_owned()),
        );
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs[0].id, "currency stash");
        assert_eq!(tabs[0].item_count, 1);
        assert_eq!(tabs[0].total_chaos, 10.0);
        assert_eq!(tabs[0].kind, None);
        assert_eq!(tabs[1].item_count, 1);
        assert_eq!(tabs[1].total_chaos, 10.0);
        assert_eq!(tabs[1].kind.as_deref(), Some("MapStash"));
    }

    #[test]
    fn request_falls_back_to_the_game_default_league() {
        let request = LoadRequest {
            game: Game::Poe2,
            league: None,
            seed: 1,
            tabs: None,
        };
        assert_eq!(request.league(), "Forbidden Rites");
        let explicit = LoadRequest {
            game: Game::Poe2,
            league: Some("Standard".into()),
            seed: 1,
            tabs: None,
        };
        assert_eq!(explicit.league(), "Standard");
    }
}
