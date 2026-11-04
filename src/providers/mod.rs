//! Providers are traits so the UI never knows which source is active.
//!
//! Milestone 1 ships only [`MockProvider`]. The live providers arrive in Milestone 6; until then
//! [`for_source`] returns a typed, user-readable error instead of silently falling back to mock
//! data.

pub mod fixture;
pub mod mock;

pub use fixture::Poe1FixtureProvider;
pub use mock::MockProvider;

use crate::clock::Clock;
use crate::model::{Game, PriceData, StashData};

/// What a provider call needs besides the provider itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadRequest {
    pub game: Game,
    /// `None` means "use the provider's default league".
    pub league: Option<String>,
    pub seed: u64,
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
    #[error("Session expired — update {variable}")]
    SessionExpired { variable: &'static str },
    #[error("{provider} rate-limited us; retrying in {retry_after_secs}s")]
    RateLimited {
        provider: &'static str,
        retry_after_secs: u64,
    },
}

/// Gives stash items with tab, quantity, unit price, category and optional icon.
pub trait StashProvider: Send + Sync {
    fn name(&self) -> &'static str;
    fn load_stash(
        &self,
        request: &LoadRequest,
        clock: &dyn Clock,
    ) -> Result<StashData, ProviderError>;
}

/// Gives the chaos↔divine rate (and, later, fallback prices).
pub trait PriceProvider: Send + Sync {
    fn load_prices(&self, request: &LoadRequest) -> Result<PriceData, ProviderError>;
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
pub fn for_source(
    source: crate::model::Source,
    seed: u64,
    mock_divine_rate: Option<f64>,
    mock_items: usize,
) -> Result<ProviderSet, ProviderError> {
    match source {
        crate::model::Source::Mock => {
            let provider = MockProvider::with_options(seed, mock_divine_rate, mock_items);
            Ok(ProviderSet {
                stash: Box::new(provider.clone()),
                prices: Box::new(provider),
            })
        }
        crate::model::Source::Poe1 => {
            let provider = Poe1FixtureProvider::new();
            Ok(ProviderSet {
                stash: Box::new(provider),
                prices: Box::new(provider),
            })
        }
        crate::model::Source::Live => Err(ProviderError::NotImplemented {
            provider: "source live",
            milestone: "Milestone 6",
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Source;

    #[test]
    fn unimplemented_sources_fail_with_a_clear_message() {
        let error = for_source(Source::Live, 1, None, 28).unwrap_err();
        let message = error.to_string();
        assert!(message.contains("source live"), "{message}");
        assert!(message.contains("Milestone 6"), "{message}");
    }

    #[test]
    fn request_falls_back_to_the_game_default_league() {
        let request = LoadRequest {
            game: Game::Poe2,
            league: None,
            seed: 1,
        };
        assert_eq!(request.league(), "Forbidden Rites");
        let explicit = LoadRequest {
            game: Game::Poe2,
            league: Some("Standard".into()),
            seed: 1,
        };
        assert_eq!(explicit.league(), "Standard");
    }
}
