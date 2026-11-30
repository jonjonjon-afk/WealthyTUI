//! Official Path of Exile stash reader (GGG OAuth).
//!
//! Endpoints (verified against <https://www.pathofexile.com/developer/docs/reference#stashes>):
//! - `GET /account/leagues[/<realm>]` with `account:leagues`
//! - `GET /stash[/<realm>]/<league>` for the tab list
//! - `GET /stash[/<realm>]/<league>/<stash_id>[/<substash_id>]` for a tab's items
//!
//! PoE1 PC is the implicit realm and sends no segment. Path of Exile 2 uses the `poe2` realm, the
//! same name the docs use for `/account/leagues/<realm>` and for each PoE2 item's `realm` field.
//! As of 2026-11-28 the live API answers `/account/leagues/poe2` and `/stash/poe2/<league>` with
//! HTTP 404, so the PoE2 path is wired and tested but cannot be verified live until GGG exposes it.
//!
//! The official item model has no poe.ninja category or unit price. Categories are derived from the
//! stash tab type and `frameType`; prices are applied later by the ordinary poe.ninja step. Unknown
//! items therefore keep a zero fallback price instead of pretending to know one.

use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::blocking::{Client, Response};
use reqwest::header::{ACCEPT, AUTHORIZATION, RETRY_AFTER, USER_AGENT};
use reqwest::redirect::Policy;
use serde::Deserialize;

use crate::clock::Clock;
use crate::errors::{CONNECT_TIMEOUT, TOTAL_TIMEOUT};
use crate::model::{Game, StashData, StashItem, StashTab, Timestamp};
use crate::oauth::{self, OAuthConfig, OAuthError, StoredTokens};

use super::ratelimit::{self, RateLimiter, RateRule};
use super::{LoadRequest, ProviderError, StashProvider};

pub const PROVIDER_NAME: &str = "pathofexile";
pub const DEFAULT_BASE_URL: &str = "https://api.pathofexile.com";
pub const MAX_BODY_BYTES: u64 = 16 * 1024 * 1024;
/// A small pause between per-tab reads. Rate-limit headers are still the authority.
pub const TAB_READ_DELAY: Duration = Duration::from_millis(100);

/// Realm segment for Path of Exile 2 in the official API. PoE1 PC is the implicit default and sends
/// no segment. The stash realm is not documented yet, but the same `poe2` name is used by
/// `/account/leagues/<realm>` and by every PoE2 item's `realm` field.
pub const POE2_REALM: &str = "poe2";

/// The realm path segment for a game, or `None` for the implicit PoE1 PC realm.
fn realm_of(game: Game) -> Option<&'static str> {
    match game {
        Game::Poe1 => None,
        Game::Poe2 => Some(POE2_REALM),
    }
}

#[derive(Debug, Clone)]
pub struct GggConfig {
    pub base_url: String,
    pub token_path: std::path::PathBuf,
    pub timeout: Duration,
    pub oauth: OAuthConfig,
    pub cancel: Option<Arc<AtomicBool>>,
}

impl GggConfig {
    /// Real defaults. The token path is the platform config file for `wealthytui`.
    pub fn new(oauth: OAuthConfig) -> Result<Self, ProviderError> {
        let token_path = oauth::default_token_path().ok_or_else(|| ProviderError::Unavailable {
            provider: PROVIDER_NAME,
            detail: "could not determine the config directory for the OAuth token".to_owned(),
        })?;
        Ok(Self {
            base_url: DEFAULT_BASE_URL.to_owned(),
            token_path,
            timeout: TOTAL_TIMEOUT,
            oauth,
            cancel: None,
        })
    }

    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    pub fn with_token_path(mut self, token_path: impl Into<std::path::PathBuf>) -> Self {
        self.token_path = token_path.into();
        self
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn with_cancel(mut self, cancel: Option<Arc<AtomicBool>>) -> Self {
        self.cancel = cancel;
        self
    }
}

impl Default for GggConfig {
    fn default() -> Self {
        Self {
            base_url: DEFAULT_BASE_URL.to_owned(),
            token_path: oauth::default_token_path()
                .unwrap_or_else(|| std::path::PathBuf::from("ggg-oauth.json")),
            timeout: TOTAL_TIMEOUT,
            oauth: OAuthConfig::default(),
            cancel: None,
        }
    }
}

/// Every readable tab of one league, in stash order, with the provider colour and type hint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabList {
    pub league: String,
    pub tabs: Vec<crate::tabs::AvailableTab>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckResult {
    pub username: Option<String>,
    pub league: String,
    pub tabs: usize,
    pub scope: String,
    /// The latest `X-Rate-Limit-*` policy state, for the first live check.
    pub rate_limits: Vec<RateRule>,
}

pub struct GggProvider {
    config: GggConfig,
    client: Client,
    /// Sliding-window limiter built from the server's `X-Rate-Limit-*` headers.
    limiter: Mutex<RateLimiter>,
    /// The latest policy the server reported, for `auth oauth check`.
    last_rules: Mutex<Vec<RateRule>>,
    /// One-line warning shown in the status bar (for example skipped tracked tabs).
    warning: Mutex<Option<String>>,
}

impl GggProvider {
    pub fn new(config: GggConfig) -> Result<Self, ProviderError> {
        let client = Client::builder()
            .timeout(config.timeout)
            .connect_timeout(CONNECT_TIMEOUT)
            .redirect(Policy::none())
            .build()
            .map_err(|error| ProviderError::Unavailable {
                provider: PROVIDER_NAME,
                detail: error.to_string(),
            })?;
        Ok(Self {
            config,
            client,
            limiter: Mutex::new(RateLimiter::default()),
            last_rules: Mutex::new(Vec::new()),
            warning: Mutex::new(None),
        })
    }

    fn set_warning(&self, warning: Option<String>) {
        if let Ok(mut slot) = self.warning.lock() {
            *slot = warning;
        }
    }

    fn cancelled(&self) -> bool {
        self.config
            .cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::SeqCst))
    }

    fn tokens(&self, now: Timestamp) -> Result<StoredTokens, ProviderError> {
        oauth::ensure_access_token(&self.config.oauth, &self.config.token_path, now).map_err(
            |error| match error {
                OAuthError::Missing | OAuthError::Expired => ProviderError::SessionExpired {
                    variable: "GGG_OAUTH",
                },
                OAuthError::InsecurePermissions { path } => ProviderError::Unavailable {
                    provider: PROVIDER_NAME,
                    detail: format!("the OAuth token file {} is not private", path.display()),
                },
                other => ProviderError::Unavailable {
                    provider: PROVIDER_NAME,
                    detail: other.to_string(),
                },
            },
        )
    }

    fn get_json<T: for<'de> Deserialize<'de>>(
        &self,
        tokens: &StoredTokens,
        url: &str,
        game: Game,
    ) -> Result<T, ProviderError> {
        self.wait_for_rate_limit()?;
        let response = self
            .client
            .get(url)
            .header(AUTHORIZATION, format!("Bearer {}", tokens.access_token))
            .header(USER_AGENT, tokens.user_agent())
            .header(ACCEPT, "application/json")
            .send()
            .map_err(request_error)?;
        let status = response.status().as_u16();
        let rules = ratelimit::parse_rate_limits(response.headers());
        let mut limiter = self
            .limiter
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let now = Instant::now();
        // Observe first so the request we just sent is counted in the right window.
        limiter.observe(&rules, now);
        limiter.record(now);
        if let Some(retry_after) = retry_after(&response) {
            limiter.penalise(Duration::from_secs(retry_after), now);
        } else if status == 429 {
            let state_wait = limiter.wait(now);
            if !state_wait.is_zero() {
                limiter.penalise(state_wait, now);
            }
        }
        drop(limiter);
        if !rules.is_empty() {
            let mut stored = self
                .last_rules
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *stored = rules;
        }
        if status == 429 {
            // `Retry-After` when the server sends it (it does for the live `account` policy);
            // otherwise the wait derived from the reported state, which is always >= 1 s.
            let wait = retry_after(&response)
                .filter(|wait| *wait > 0)
                .unwrap_or_else(|| {
                    let now = Instant::now();
                    let mut limiter = self
                        .limiter
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    limiter.prune(now);
                    limiter.wait(now).as_secs().max(1)
                });
            return Err(ProviderError::RateLimited {
                provider: PROVIDER_NAME,
                retry_after_secs: wait,
            });
        }
        if let Some(error) = classify_status(PROVIDER_NAME, status, None) {
            return Err(error);
        }
        let body = read_body(response)?;
        if !(200..300).contains(&status) {
            let message = api_error_message(&body);
            // 404 is what the live API answers for the not-yet-enabled PoE2 realm. Point at the
            // game so the status bar does not blame the network for a documented absence.
            if status == 404 {
                return Err(ProviderError::Unavailable {
                    provider: PROVIDER_NAME,
                    detail: if game == Game::Poe2 {
                        format!(
                            "Path of Exile 2 is not available on the official API yet \
                             (HTTP 404: {message})"
                        )
                    } else {
                        format!("{message} (HTTP 404)")
                    },
                });
            }
            return Err(ProviderError::Malformed {
                provider: PROVIDER_NAME,
                detail: format!("{message} (HTTP {status})"),
            });
        }
        serde_json::from_slice(&body).map_err(|error| ProviderError::Malformed {
            provider: PROVIDER_NAME,
            detail: format!("{} returned unreadable JSON: {error}", self.config.base_url),
        })
    }

    pub fn tab_list(
        &self,
        game: Game,
        league: Option<&str>,
        now: Timestamp,
    ) -> Result<TabList, ProviderError> {
        let tokens = self.tokens(now)?;
        let league = match league {
            Some(league) => league.to_owned(),
            None => self.account_league(&tokens, game)?,
        };
        let summaries = self.stash_list(&tokens, game, &league)?;
        Ok(TabList {
            league,
            tabs: flatten(&summaries)
                .into_iter()
                .map(|leaf| crate::tabs::AvailableTab {
                    id: leaf.id,
                    name: leaf.name,
                    kind: leaf.stash_type,
                    colour: leaf.colour,
                })
                .collect(),
        })
    }

    /// Validate the saved token with exactly two requests: `/account/leagues` and `/stash/<league>`.
    /// Pass `league` to test a specific league (for example `Standard`) instead of the current one.
    pub fn check(
        &self,
        game: Game,
        now: Timestamp,
        league: Option<&str>,
    ) -> Result<CheckResult, ProviderError> {
        let tokens = self.tokens(now)?;
        let account_league = self.account_league(&tokens, game)?;
        let league = league.unwrap_or(&account_league).to_owned();
        let stashes = self.stash_list(&tokens, game, &league)?;
        let rate_limits = self
            .last_rules
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        Ok(CheckResult {
            username: tokens.username,
            league,
            tabs: stashes.len(),
            scope: tokens.scope,
            rate_limits,
        })
    }

    /// Sleep until the sliding windows allow another request. Cancellation stays prompt.
    fn wait_for_rate_limit(&self) -> Result<(), ProviderError> {
        let wait = {
            let mut limiter = self
                .limiter
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let now = Instant::now();
            limiter.prune(now);
            limiter.wait(now)
        };
        let mut remaining = wait;
        while !remaining.is_zero() {
            if self.cancelled() {
                return Err(ProviderError::Cancelled {
                    provider: PROVIDER_NAME,
                });
            }
            let step = remaining.min(Duration::from_millis(100));
            std::thread::sleep(step);
            remaining -= step;
        }
        Ok(())
    }

    /// The account's leagues for one game, with the one marked current first reported.
    pub fn leagues(
        &self,
        game: Game,
        now: Timestamp,
    ) -> Result<(Vec<LeagueOption>, String), ProviderError> {
        let tokens = self.tokens(now)?;
        let leagues = self.account_leagues(&tokens, game)?;
        let current = pick_current(game, &leagues)?;
        Ok((
            leagues
                .into_iter()
                .map(|league| LeagueOption {
                    id: league.id,
                    name: league
                        .name
                        .filter(|name| !name.is_empty())
                        .unwrap_or_default(),
                    current: league
                        .category
                        .as_ref()
                        .and_then(|category| category.current)
                        .unwrap_or(false),
                })
                .collect(),
            current,
        ))
    }

    fn account_leagues(
        &self,
        tokens: &StoredTokens,
        game: Game,
    ) -> Result<Vec<League>, ProviderError> {
        let base = self.config.base_url.trim_end_matches('/');
        let url = match realm_of(game) {
            Some(realm) => format!("{base}/account/leagues/{realm}"),
            None => format!("{base}/account/leagues"),
        };
        let response: LeagueList = self.get_json(tokens, &url, game)?;
        Ok(response.leagues)
    }

    fn account_league(&self, tokens: &StoredTokens, game: Game) -> Result<String, ProviderError> {
        let leagues = self.account_leagues(tokens, game)?;
        if leagues.is_empty() {
            return Err(ProviderError::Malformed {
                provider: PROVIDER_NAME,
                detail: "the account has no leagues for this game".to_owned(),
            });
        }
        pick_current(game, &leagues)
    }

    /// `.../stash/<league>` for PoE1, `.../stash/poe2/<league>` for PoE2.
    fn stash_base(&self, game: Game, league: &str) -> String {
        let base = self.config.base_url.trim_end_matches('/');
        let league = oauth::percent_encode(league);
        match realm_of(game) {
            Some(realm) => format!("{base}/stash/{realm}/{league}"),
            None => format!("{base}/stash/{league}"),
        }
    }

    fn stash_list(
        &self,
        tokens: &StoredTokens,
        game: Game,
        league: &str,
    ) -> Result<Vec<StashSummary>, ProviderError> {
        let url = self.stash_base(game, league);
        let response: StashList =
            self.get_json(tokens, &url, game)
                .map_err(|error| match error {
                    ProviderError::Forbidden { .. } => ProviderError::Forbidden {
                        provider: PROVIDER_NAME,
                        detail: "the token was not granted account:stashes (HTTP 403)".to_owned(),
                    },
                    other => other,
                })?;
        Ok(response.stashes)
    }

    fn stash_items(
        &self,
        tokens: &StoredTokens,
        game: Game,
        league: &str,
        leaf: &Leaf,
    ) -> Result<Vec<ItemJson>, ProviderError> {
        let base = self.stash_base(game, league);
        let url = match &leaf.parent {
            Some(parent) => format!(
                "{base}/{}/{}",
                oauth::percent_encode(parent),
                oauth::percent_encode(&leaf.id)
            ),
            None => format!("{base}/{}", oauth::percent_encode(&leaf.id)),
        };
        let response: StashDetail = self.get_json(tokens, &url, game)?;
        let Some(stash) = response.stash else {
            return Ok(Vec::new());
        };
        let mut items = stash.items;
        if items.is_empty() && !stash.children.is_empty() {
            // A sub-tab read wraps the requested child inside its parent. Use the matching child
            // (or the only child) rather than silently returning the parent's empty item list.
            let child = stash
                .children
                .iter()
                .find(|child| child.id == leaf.id)
                .or_else(|| stash.children.first());
            if let Some(child) = child {
                items = child.items.clone().unwrap_or_default();
            }
        }
        Ok(items)
    }
}

impl StashProvider for GggProvider {
    fn name(&self) -> &'static str {
        PROVIDER_NAME
    }

    fn warning(&self) -> Option<String> {
        self.warning
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn load_stash(
        &self,
        request: &LoadRequest,
        clock: &dyn Clock,
    ) -> Result<StashData, ProviderError> {
        self.set_warning(None);
        let now = clock.now();
        let tokens = self.tokens(now)?;
        let league = match request.league.clone() {
            Some(league) => league,
            None => self
                .account_league(&tokens, request.game)
                .map_err(|error| match error {
                    ProviderError::Forbidden { .. } => ProviderError::Forbidden {
                        provider: PROVIDER_NAME,
                        detail: "the token was not granted account:leagues; pass --league <name> or log in again"
                            .to_owned(),
                    },
                    other => other,
                })?,
        };
        let summaries = self.stash_list(&tokens, request.game, &league)?;
        let leaves = flatten(&summaries);
        if leaves.is_empty() {
            return Err(ProviderError::Empty {
                provider: PROVIDER_NAME,
            });
        }

        let selection = request.tab_filter();
        // `Some([])` from the tab tracker: the caller only wants the tab list (the tracker and
        // `wealthytui tabs` read it directly; this keeps a sync from reading every tab).
        let leaves: Vec<Leaf> = match selection {
            Some(wanted) => {
                let missing: Vec<&str> = wanted
                    .iter()
                    .map(String::as_str)
                    .filter(|id| !leaves.iter().any(|leaf| leaf.id == *id))
                    .collect();
                if wanted.is_empty() {
                    // The user is tracking nothing yet: read no tab and say so, rather than
                    // silently reading the whole (expensive) league.
                    return Err(ProviderError::NoTrackedTabs {
                        provider: PROVIDER_NAME,
                    });
                }
                if missing.len() == wanted.len() {
                    return Err(ProviderError::Malformed {
                        provider: PROVIDER_NAME,
                        detail: format!(
                            "none of the tracked tabs exist in {league}; open the tab tracker to choose again"
                        ),
                    });
                }
                let mut selected: Vec<Leaf> = leaves
                    .into_iter()
                    .filter(|leaf| wanted.iter().any(|id| id == &leaf.id))
                    .collect();
                selected.sort_by_key(|leaf| {
                    wanted
                        .iter()
                        .position(|id| id == &leaf.id)
                        .unwrap_or(usize::MAX)
                });
                if !missing.is_empty() {
                    self.set_warning(Some(format!(
                        "{} tracked tab(s) no longer exist and were skipped",
                        missing.len()
                    )));
                }
                selected
            }
            None => leaves,
        };

        let mut tabs = Vec::with_capacity(leaves.len());
        let mut items = Vec::new();
        for leaf in leaves {
            if self.cancelled() {
                return Err(ProviderError::Cancelled {
                    provider: PROVIDER_NAME,
                });
            }
            // The list endpoint may include an empty `items: []` placeholder. Only trust a
            // non-empty list; otherwise read the tab explicitly so a real tab is never skipped.
            let raw_items = match leaf.items.clone() {
                Some(items) if !items.is_empty() => items,
                _ => self.stash_items(&tokens, request.game, &league, &leaf)?,
            };
            let mut tab_items: Vec<StashItem> = raw_items
                .into_iter()
                .filter_map(|item| item_from_json(item, &leaf))
                .collect();
            tabs.push(StashTab {
                id: leaf.id.clone(),
                name: leaf.name.clone(),
                colour: leaf.colour.clone(),
                position: leaf.position,
                item_count: tab_items.len() as u64,
                total_chaos: 0.0,
                stale: false,
                kind: Some(leaf.stash_type.clone()),
            });
            items.append(&mut tab_items);
            if !TAB_READ_DELAY.is_zero() {
                std::thread::sleep(TAB_READ_DELAY);
            }
        }

        Ok(StashData {
            items,
            tabs,
            synced_at: now,
            read_at: now,
            league: Some(league),
        })
    }
}

fn request_error(error: reqwest::Error) -> ProviderError {
    if error.is_timeout() {
        ProviderError::Timeout {
            provider: PROVIDER_NAME,
        }
    } else {
        ProviderError::Unavailable {
            provider: PROVIDER_NAME,
            detail: error.to_string(),
        }
    }
}

fn classify_status(
    provider: &'static str,
    status: u16,
    retry_after: Option<u64>,
) -> Option<ProviderError> {
    match status {
        401 => Some(ProviderError::SessionExpired {
            variable: "GGG_OAUTH",
        }),
        403 => Some(ProviderError::Forbidden {
            provider,
            detail: "the token was not granted the requested scope (HTTP 403)".to_owned(),
        }),
        429 => Some(ProviderError::RateLimited {
            provider,
            retry_after_secs: retry_after.unwrap_or(0),
        }),
        // The official API constant is clearer than a provider-specific field, and the
        // sync maps it to `SyncError::ApiServer` for the user-facing text.
        500..=599 => Some(ProviderError::Server {
            provider: "pathofexile",
            status,
        }),
        _ => None,
    }
}

fn retry_after(response: &Response) -> Option<u64> {
    response
        .headers()
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
}

fn read_body(response: Response) -> Result<Vec<u8>, ProviderError> {
    let mut body = Vec::new();
    response
        .take(MAX_BODY_BYTES + 1)
        .read_to_end(&mut body)
        .map_err(|error| ProviderError::Unavailable {
            provider: PROVIDER_NAME,
            detail: error.to_string(),
        })?;
    if body.len() as u64 > MAX_BODY_BYTES {
        return Err(ProviderError::Malformed {
            provider: PROVIDER_NAME,
            detail: "the response is too large".to_owned(),
        });
    }
    Ok(body)
}

#[derive(Debug, Deserialize)]
struct ApiError {
    #[serde(default)]
    error: ApiErrorBody,
}

#[derive(Debug, Default, Deserialize)]
struct ApiErrorBody {
    #[serde(default)]
    message: String,
}

/// The documented `{"error":{"message":…}}` text, reduced to one safe line.
fn api_error_message(body: &[u8]) -> String {
    serde_json::from_slice::<ApiError>(body)
        .ok()
        .map(|error| error.error.message)
        .filter(|message| !message.trim().is_empty())
        .map(|message| {
            message
                .chars()
                .map(|character| {
                    if character.is_control() {
                        ' '
                    } else {
                        character
                    }
                })
                .take(200)
                .collect::<String>()
                .trim()
                .to_owned()
        })
        .unwrap_or_else(|| "the API returned an error without a message".to_owned())
}

/// The current league: the one the API marks current, else the first reported.
fn pick_current(game: Game, leagues: &[League]) -> Result<String, ProviderError> {
    leagues
        .iter()
        .find(|league| {
            league
                .category
                .as_ref()
                .and_then(|category| category.current)
                .unwrap_or(false)
        })
        .or_else(|| leagues.first())
        .map(|league| league.id.clone())
        .ok_or_else(|| ProviderError::Malformed {
            provider: PROVIDER_NAME,
            detail: format!("the account has no {} leagues", game.as_str()),
        })
}

#[derive(Debug, Deserialize)]
struct LeagueList {
    #[serde(default)]
    leagues: Vec<League>,
}

#[derive(Debug, Deserialize)]
struct League {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    category: Option<LeagueCategory>,
}

/// One league the account can read stashes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeagueOption {
    pub id: String,
    pub name: String,
    pub current: bool,
}

#[derive(Debug, Deserialize)]
struct LeagueCategory {
    #[serde(default)]
    current: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct StashList {
    #[serde(default)]
    stashes: Vec<StashSummary>,
}

#[derive(Debug, Clone, Deserialize)]
struct StashSummary {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default, rename = "type")]
    stash_type: String,
    #[serde(default)]
    metadata: Option<Metadata>,
    #[serde(default)]
    children: Vec<StashSummary>,
    #[serde(default)]
    items: Option<Vec<ItemJson>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct Metadata {
    #[serde(default)]
    colour: Option<String>,
    #[serde(default)]
    folder: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct StashDetail {
    /// `null` when the tab or sub-tab cannot be resolved (for example an empty remove-only tab).
    /// It is not an error: the tab simply contributes no items.
    #[serde(default)]
    stash: Option<StashDetailBody>,
}

#[derive(Debug, Deserialize)]
struct StashDetailBody {
    #[serde(default)]
    items: Vec<ItemJson>,
    #[serde(default)]
    children: Vec<StashSummary>,
}

#[derive(Debug, Clone, Deserialize)]
struct ItemJson {
    #[serde(default)]
    name: String,
    #[serde(default, rename = "typeLine")]
    type_line: String,
    #[serde(default, rename = "baseType")]
    base_type: String,
    #[serde(default, rename = "stackSize")]
    stack_size: Option<u64>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default, rename = "frameType")]
    frame_type: Option<u32>,
    #[serde(default, rename = "frameTypeId")]
    frame_type_id: Option<String>,
}

#[derive(Debug, Clone)]
struct Leaf {
    id: String,
    parent: Option<String>,
    name: String,
    stash_type: String,
    colour: Option<String>,
    position: u32,
    items: Option<Vec<ItemJson>>,
}

fn flatten(summaries: &[StashSummary]) -> Vec<Leaf> {
    fn walk(
        summaries: &[StashSummary],
        parent: Option<&str>,
        next_position: &mut u32,
        out: &mut Vec<Leaf>,
    ) {
        for summary in summaries {
            if !summary.children.is_empty() {
                walk(
                    &summary.children,
                    Some(summary.id.as_str()),
                    next_position,
                    out,
                );
                continue;
            }
            let is_folder = summary
                .metadata
                .as_ref()
                .and_then(|metadata| metadata.folder)
                .unwrap_or(false)
                || summary.stash_type.eq_ignore_ascii_case("Folder");
            if is_folder {
                continue;
            }
            let position = *next_position;
            *next_position += 1;
            out.push(Leaf {
                id: summary.id.clone(),
                parent: parent.map(str::to_owned),
                name: if summary.name.is_empty() {
                    format!("Tab {position}")
                } else {
                    summary.name.clone()
                },
                stash_type: summary.stash_type.clone(),
                colour: summary
                    .metadata
                    .as_ref()
                    .and_then(|metadata| metadata.colour.as_deref())
                    .map(normalize_colour),
                position,
                items: summary.items.clone(),
            });
        }
    }
    let mut out = Vec::new();
    let mut position = 0;
    walk(summaries, None, &mut position, &mut out);
    out
}

fn normalize_colour(value: &str) -> String {
    let value = value.trim();
    if value.starts_with('#') {
        value.to_owned()
    } else {
        format!("#{value}")
    }
}

fn item_from_json(item: ItemJson, tab: &Leaf) -> Option<StashItem> {
    let name = [
        item.name.as_str(),
        item.type_line.as_str(),
        item.base_type.as_str(),
    ]
    .into_iter()
    .find(|value| !value.trim().is_empty())?
    .trim()
    .to_owned();
    let quantity = item.stack_size.unwrap_or(1).max(1);
    Some(StashItem {
        name,
        tab: tab.name.clone(),
        category: category_for(tab, &item),
        quantity,
        unit_price_chaos: 0.0,
        icon_url: item.icon,
    })
}

fn category_for(tab: &Leaf, item: &ItemJson) -> String {
    let tab_type = tab.stash_type.to_ascii_lowercase();
    let frame_id = item
        .frame_type_id
        .as_deref()
        .unwrap_or("")
        .to_ascii_lowercase();
    // A special tab can contain items of another kind (a unique bow in a currency tab is the real
    // example). The item's frame wins unless the tab itself is the better signal (map/unique
    // tabs), so a unique map stays under Maps.
    if frame_id.contains("unique") && !tab_type.contains("map") && !tab_type.contains("unique") {
        return "Unique Items".to_owned();
    }
    if frame_id.contains("gem") && !tab_type.contains("gem") {
        return "Skill Gems".to_owned();
    }
    if frame_id.contains("divination") && !tab_type.contains("divination") {
        return "Divination Cards".to_owned();
    }
    let from_tab = if tab_type.contains("currency") {
        Some("Currency")
    } else if tab_type.contains("fragment") {
        Some("Fragments")
    } else if tab_type.contains("divination") {
        Some("Divination Cards")
    } else if tab_type.contains("essence") {
        Some("Essences")
    } else if tab_type.contains("map") || tab_type.contains("blight") {
        Some("Maps")
    } else if tab_type.contains("gem") {
        Some("Skill Gems")
    } else if tab_type.contains("scarab") {
        Some("Scarabs")
    } else if tab_type.contains("delirium") {
        Some("Delirium Orbs")
    } else if tab_type.contains("unique") {
        Some("Unique Items")
    } else {
        None
    };
    if let Some(category) = from_tab {
        return category.to_owned();
    }
    let from_frame = match item.frame_type {
        Some(5) => Some("Currency"),
        Some(6) => Some("Divination Cards"),
        Some(4) => Some("Skill Gems"),
        Some(3) => Some("Unique Items"),
        _ if frame_id.contains("currency") => Some("Currency"),
        _ if frame_id.contains("divination") => Some("Divination Cards"),
        _ if frame_id.contains("gem") => Some("Skill Gems"),
        _ if frame_id.contains("unique") => Some("Unique Items"),
        _ => None,
    };
    from_frame.unwrap_or("Items").to_owned()
}

#[cfg(test)]
mod tests {
    //! Synthetic wiremock bodies derived from the documented `StashTab`/`Item` shape. They are
    //! labelled synthetic on purpose: replace them with a redacted real capture after the first
    //! live `auth oauth check`.

    use super::*;
    use crate::FakeClock;
    use tempfile::TempDir;
    use wiremock::matchers::{body_string_contains, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const NOW: Timestamp = 1_800_000_000_000;

    fn tokens() -> StoredTokens {
        StoredTokens {
            access_token: "access-token-for-tests".to_owned(),
            refresh_token: None,
            expires_at: NOW + 3_600_000,
            scope: "account:stashes account:leagues".to_owned(),
            username: Some("Tester".to_owned()),
            client_id: "test-client".to_owned(),
            contact: "tester@example.invalid".to_owned(),
            token_type: Some("bearer".to_owned()),
        }
    }

    fn config(uri: &str, token_path: std::path::PathBuf) -> GggConfig {
        let mut oauth = OAuthConfig::new("tester@example.invalid");
        oauth.client_id = "test-client".to_owned();
        oauth.token_url = format!("{uri}/oauth/token");
        oauth.redirect_uri = "http://localhost:0".to_owned();
        GggConfig {
            base_url: uri.to_owned(),
            token_path,
            timeout: Duration::from_secs(2),
            oauth,
            cancel: None,
        }
    }

    fn request() -> LoadRequest {
        LoadRequest {
            game: Game::Poe1,
            league: None,
            seed: 1,
            tabs: None,
        }
    }

    struct Server {
        runtime: tokio::runtime::Runtime,
        server: MockServer,
        uri: String,
    }

    impl Server {
        fn start() -> Self {
            let runtime = tokio::runtime::Runtime::new().unwrap();
            let server = runtime.block_on(MockServer::start());
            let uri = server.uri();
            Self {
                runtime,
                server,
                uri,
            }
        }

        fn mount_json(&self, method_name: &str, path_value: &str, body: &str) {
            let server = &self.server;
            self.runtime.block_on(async {
                Mock::given(method(method_name))
                    .and(path(path_value))
                    .respond_with(ResponseTemplate::new(200).set_body_string(body.to_owned()))
                    .mount(server)
                    .await;
            });
        }

        fn mount_status(&self, status: u16, path_value: &str, body: &'static str) {
            let server = &self.server;
            self.runtime.block_on(async {
                Mock::given(method("GET"))
                    .and(path(path_value))
                    .respond_with(ResponseTemplate::new(status).set_body_string(body))
                    .mount(server)
                    .await;
            });
        }

        fn mount_stash_status(
            &self,
            status: u16,
            body: &'static str,
            retry_after: Option<&'static str>,
        ) {
            let server = &self.server;
            self.runtime.block_on(async {
                let mut response = ResponseTemplate::new(status).set_body_string(body);
                if let Some(retry_after) = retry_after {
                    response = response.insert_header("retry-after", retry_after);
                }
                Mock::given(method("GET"))
                    .and(path("/stash/Standard"))
                    .respond_with(response)
                    .mount(server)
                    .await;
            });
        }
    }

    fn sample_body() -> &'static str {
        r#"{
          "stashes": [
            {"id":"aaa111","name":"Currency","type":"CurrencyStash","metadata":{"colour":"ff0000"}},
            {"id":"bbb222","name":"Gems","type":"NormalStash","metadata":{"colour":"00ff00"}},
            {"id":"folder1","name":"Folder","type":"Folder","metadata":{"folder":true},
             "children":[{"id":"child1","name":"Maps","type":"MapStash","metadata":{"colour":"0000ff"}}]}
          ]
        }"#
    }

    #[test]
    fn reads_leagues_then_each_tab_and_a_subtab() {
        let dir = TempDir::new().unwrap();
        let server = Server::start();
        server.mount_json(
            "GET",
            "/account/leagues",
            r#"{"leagues":[{"id":"Private","name":"Private"},{"id":"Standard","name":"Standard","category":{"current":true}}]}"#,
        );
        server.mount_json("GET", "/stash/Standard", sample_body());
        server.mount_json(
            "GET",
            "/stash/Standard/aaa111",
            r#"{"stash":{"id":"aaa111","items":[
                {"name":"","typeLine":"Chaos Orb","frameType":5,"stackSize":40,"icon":"https://web.poecdn.com/chaos.png"},
                {"name":"Divine Orb","typeLine":"Divine Orb","frameType":5,"stackSize":2},
                {"name":"Voltaxic Rift","typeLine":"Spine Bow","frameType":3,"frameTypeId":"Unique"}
            ]}}"#,
        );
        server.mount_json(
            "GET",
            "/stash/Standard/bbb222",
            r#"{"stash":{"id":"bbb222","items":[
                {"name":"Thunderstorm","typeLine":"Thunderstorm","frameType":4,"icon":"https://web.poecdn.com/gem.png"}
            ]}}"#,
        );
        server.mount_json(
            "GET",
            "/stash/Standard/folder1/child1",
            r#"{"stash":{"id":"folder1","type":"Folder","children":[
                {"id":"child1","name":"Maps","type":"MapStash","items":[
                    {"name":"Strand Map","typeLine":"Strand Map","frameType":0},
                    {"name":"The Beachhead","typeLine":"Strand Map","frameType":3,"frameTypeId":"Unique"}
                ]}
            ]}}"#,
        );
        let path = dir.path().join("ggg-oauth.json");
        oauth::save_tokens(&path, &tokens()).unwrap();
        let provider = GggProvider::new(config(&server.uri, path)).unwrap();
        let data = provider
            .load_stash(&request(), &FakeClock::new(NOW))
            .expect("the stash is readable");

        assert_eq!(data.league.as_deref(), Some("Standard"));
        assert_eq!(data.tabs.len(), 3);
        assert_eq!(data.tabs[0].name, "Currency");
        assert_eq!(data.tabs[0].colour.as_deref(), Some("#ff0000"));
        assert_eq!(data.tabs[0].item_count, 3);
        assert_eq!(data.tabs[2].name, "Maps", "the folder child is a tab");
        assert!(data.items.iter().any(|item| item.name == "Chaos Orb"
            && item.quantity == 40
            && item.category == "Currency"));
        assert!(
            data.items
                .iter()
                .any(|item| item.name == "Voltaxic Rift" && item.category == "Unique Items")
        );
        assert!(
            data.items
                .iter()
                .any(|item| item.name == "Thunderstorm" && item.category == "Skill Gems")
        );
        assert!(
            data.items
                .iter()
                .any(|item| item.name == "Strand Map" && item.category == "Maps")
        );
        assert!(
            data.items
                .iter()
                .any(|item| item.name == "The Beachhead" && item.category == "Maps")
        );
        assert!(data.items.iter().all(|item| item.unit_price_chaos == 0.0));
    }

    #[test]
    fn an_explicit_league_skips_the_account_leagues_request() {
        let dir = TempDir::new().unwrap();
        let server = Server::start();
        server.mount_json(
            "GET",
            "/stash/Standard",
            r#"{"stashes":[{"id":"aaa111","name":"Currency","type":"CurrencyStash"}]}"#,
        );
        server.mount_json(
            "GET",
            "/stash/Standard/aaa111",
            r#"{"stash":{"items":[{"typeLine":"Chaos Orb","frameType":5,"stackSize":1}]}}"#,
        );
        let path = dir.path().join("ggg-oauth.json");
        oauth::save_tokens(&path, &tokens()).unwrap();
        let provider = GggProvider::new(config(&server.uri, path)).unwrap();
        let mut request = request();
        request.league = Some("Standard".to_owned());
        let data = provider.load_stash(&request, &FakeClock::new(NOW)).unwrap();
        assert_eq!(data.league.as_deref(), Some("Standard"));
        assert_eq!(data.items[0].name, "Chaos Orb");
    }

    #[test]
    fn poe2_stash_reads_use_the_poe2_realm() {
        let dir = TempDir::new().unwrap();
        let server = Server::start();
        server.mount_json(
            "GET",
            "/stash/poe2/Standard",
            r#"{"stashes":[{"id":"aaa111","name":"Currency","type":"CurrencyStash"}]}"#,
        );
        server.mount_json(
            "GET",
            "/stash/poe2/Standard/aaa111",
            r#"{"stash":{"items":[{"typeLine":"Exalted Orb","frameType":5,"stackSize":3,"realm":"poe2"}]}}"#,
        );
        let path = dir.path().join("ggg-oauth.json");
        oauth::save_tokens(&path, &tokens()).unwrap();
        let provider = GggProvider::new(config(&server.uri, path)).unwrap();
        let mut request = request();
        request.game = Game::Poe2;
        request.league = Some("Standard".to_owned());
        let data = provider.load_stash(&request, &FakeClock::new(NOW)).unwrap();
        assert_eq!(data.league.as_deref(), Some("Standard"));
        assert_eq!(data.items[0].name, "Exalted Orb");
        assert_eq!(data.items[0].quantity, 3);
        assert_eq!(data.items[0].category, "Currency");
    }

    #[test]
    fn poe2_league_discovery_uses_the_realm_segment() {
        let dir = TempDir::new().unwrap();
        let server = Server::start();
        server.mount_json(
            "GET",
            "/account/leagues/poe2",
            r#"{"leagues":[{"id":"Standard","name":"Standard","realm":"poe2","category":{"current":false}},{"id":"Forbidden Rites","name":"Forbidden Rites","realm":"poe2","category":{"current":true}}]}"#,
        );
        let path = dir.path().join("ggg-oauth.json");
        oauth::save_tokens(&path, &tokens()).unwrap();
        let provider = GggProvider::new(config(&server.uri, path)).unwrap();
        let (leagues, current) = provider.leagues(Game::Poe2, NOW).unwrap();
        assert_eq!(current, "Forbidden Rites");
        assert_eq!(leagues.len(), 2);
        assert!(leagues.iter().any(|league| league.current));
    }

    #[test]
    fn the_readiness_check_can_target_the_poe2_realm() {
        let dir = TempDir::new().unwrap();
        let server = Server::start();
        server.mount_json(
            "GET",
            "/account/leagues/poe2",
            r#"{"leagues":[{"id":"Standard","name":"Standard","realm":"poe2","category":{"current":true}}]}"#,
        );
        server.mount_json(
            "GET",
            "/stash/poe2/Standard",
            r#"{"stashes":[{"id":"aaa111","name":"Currency","type":"CurrencyStash"}]}"#,
        );
        let path = dir.path().join("ggg-oauth.json");
        oauth::save_tokens(&path, &tokens()).unwrap();
        let provider = GggProvider::new(config(&server.uri, path)).unwrap();
        let check = provider.check(Game::Poe2, NOW, None).unwrap();
        assert_eq!(check.league, "Standard");
        assert_eq!(check.tabs, 1);
        assert_eq!(check.username.as_deref(), Some("Tester"));
    }

    #[test]
    fn an_unreleased_poe2_realm_is_reported_with_its_http_404() {
        let dir = TempDir::new().unwrap();
        let server = Server::start();
        server.mount_status(
            404,
            "/stash/poe2/Standard",
            r#"{"error":{"code":1,"message":"Resource not found"}}"#,
        );
        let path = dir.path().join("ggg-oauth.json");
        oauth::save_tokens(&path, &tokens()).unwrap();
        let provider = GggProvider::new(config(&server.uri, path)).unwrap();
        let mut request = request();
        request.game = Game::Poe2;
        request.league = Some("Standard".to_owned());
        let error = provider
            .load_stash(&request, &FakeClock::new(NOW))
            .unwrap_err();
        let text = error.to_string();
        assert!(text.contains("Path of Exile 2"), "{text}");
        assert!(text.contains("HTTP 404"), "{text}");
        assert!(text.contains("Resource not found"), "{text}");
    }

    #[test]
    fn a_rejected_league_reports_the_api_message() {
        let dir = TempDir::new().unwrap();
        let server = Server::start();
        server.mount_status(
            400,
            "/stash/Standard",
            r#"{"error":{"code":2,"message":"Invalid query; League not found"}}"#,
        );
        let path = dir.path().join("ggg-oauth.json");
        oauth::save_tokens(&path, &tokens()).unwrap();
        let provider = GggProvider::new(config(&server.uri, path)).unwrap();
        let mut request = request();
        request.league = Some("Standard".to_owned());
        let error = provider
            .load_stash(&request, &FakeClock::new(NOW))
            .unwrap_err();
        let text = error.to_string();
        assert!(text.contains("League not found"), "{text}");
        assert!(text.contains("HTTP 400"), "{text}");
    }

    fn error_for(
        status: u16,
        body: &'static str,
        retry_after: Option<&'static str>,
    ) -> ProviderError {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("ggg-oauth.json");
        oauth::save_tokens(&path, &tokens()).unwrap();
        let server = Server::start();
        server.mount_json(
            "GET",
            "/account/leagues",
            r#"{"leagues":[{"id":"Standard","name":"Standard","category":{"current":true}}]}"#,
        );
        server.mount_stash_status(status, body, retry_after);
        let provider = GggProvider::new(config(&server.uri, path)).unwrap();
        provider
            .load_stash(&request(), &FakeClock::new(NOW))
            .unwrap_err()
    }

    #[test]
    fn http_failures_are_typed() {
        assert!(matches!(
            error_for(401, "", None),
            ProviderError::SessionExpired { .. }
        ));
        assert!(matches!(
            error_for(403, "", None),
            ProviderError::Forbidden { .. }
        ));
        assert!(matches!(
            error_for(429, "", Some("17")),
            ProviderError::RateLimited {
                retry_after_secs: 17,
                ..
            }
        ));
        assert!(matches!(
            error_for(500, "", None),
            ProviderError::Server {
                provider: "pathofexile",
                status: 500
            }
        ));
        assert!(matches!(
            error_for(200, "not json", None),
            ProviderError::Malformed { .. }
        ));
        assert!(matches!(
            error_for(200, r#"{"stashes":[]}"#, None),
            ProviderError::Empty { .. }
        ));
    }

    #[test]
    fn a_null_stash_contributes_no_items_instead_of_failing() {
        // Seen live: `{"stash":null}` for a tab that cannot be resolved.
        let dir = TempDir::new().unwrap();
        let server = Server::start();
        server.mount_json(
            "GET",
            "/stash/Standard",
            r#"{"stashes":[{"id":"aaa111","name":"Currency","type":"CurrencyStash"},
                           {"id":"bbb222","name":"Old","type":"NormalStash"}]}"#,
        );
        server.mount_json(
            "GET",
            "/stash/Standard/aaa111",
            r#"{"stash":{"items":[{"typeLine":"Chaos Orb","frameType":5,"stackSize":3}]}}"#,
        );
        server.mount_json("GET", "/stash/Standard/bbb222", r#"{"stash":null}"#);
        let path = dir.path().join("ggg-oauth.json");
        oauth::save_tokens(&path, &tokens()).unwrap();
        let provider = GggProvider::new(config(&server.uri, path)).unwrap();
        let mut request = request();
        request.league = Some("Standard".to_owned());
        let data = provider.load_stash(&request, &FakeClock::new(NOW)).unwrap();
        assert_eq!(data.items.len(), 1);
        assert_eq!(data.tabs.len(), 2);
        assert_eq!(data.tabs[1].item_count, 0);
    }

    #[test]
    fn a_missing_token_is_auth_expired_without_a_request() {
        let dir = TempDir::new().unwrap();
        let provider =
            GggProvider::new(config("http://127.0.0.1:9", dir.path().join("absent.json"))).unwrap();
        assert!(matches!(
            provider.load_stash(&request(), &FakeClock::new(NOW)),
            Err(ProviderError::SessionExpired { .. })
        ));
    }

    #[test]
    fn an_expired_token_is_refreshed_and_saved() {
        let dir = TempDir::new().unwrap();
        let token_path = dir.path().join("ggg-oauth.json");
        let mut old = tokens();
        old.expires_at = NOW - 1;
        old.refresh_token = Some("old-refresh".to_owned());
        oauth::save_tokens(&token_path, &old).unwrap();

        let server = Server::start();
        server.runtime.block_on(async {
            Mock::given(method("POST"))
                .and(path("/oauth/token"))
                .and(body_string_contains("grant_type=refresh_token"))
                .and(body_string_contains("refresh_token=old-refresh"))
                .respond_with(ResponseTemplate::new(200).set_body_string(
                    r#"{"access_token":"new-access","refresh_token":"new-refresh","expires_in":36000,"scope":"account:stashes account:leagues","username":"Tester","token_type":"bearer"}"#,
                ))
                .mount(&server.server)
                .await;
        });
        server.mount_json(
            "GET",
            "/stash/Standard",
            r#"{"stashes":[{"id":"aaa111","name":"Currency","type":"CurrencyStash"}]}"#,
        );
        server.mount_json(
            "GET",
            "/stash/Standard/aaa111",
            r#"{"stash":{"items":[{"typeLine":"Chaos Orb","frameType":5,"stackSize":1}]}}"#,
        );
        let provider = GggProvider::new(config(&server.uri, token_path.clone())).unwrap();
        let mut request = request();
        request.league = Some("Standard".to_owned());
        let data = provider.load_stash(&request, &FakeClock::new(NOW)).unwrap();
        assert_eq!(data.items.len(), 1);
        let refreshed = oauth::load_tokens(&token_path).unwrap().unwrap();
        assert_eq!(refreshed.access_token, "new-access");
        assert_eq!(refreshed.refresh_token.as_deref(), Some("new-refresh"));
        assert_eq!(refreshed.expires_at, NOW + 36_000_000);
        assert_eq!(refreshed.contact, "tester@example.invalid");
    }

    #[test]
    fn an_invalid_refresh_token_is_auth_expired() {
        let dir = TempDir::new().unwrap();
        let token_path = dir.path().join("ggg-oauth.json");
        let mut old = tokens();
        old.expires_at = NOW - 1;
        old.refresh_token = Some("expired-refresh".to_owned());
        oauth::save_tokens(&token_path, &old).unwrap();
        let server = Server::start();
        server.runtime.block_on(async {
            Mock::given(method("POST"))
                .and(path("/oauth/token"))
                .respond_with(ResponseTemplate::new(400).set_body_string(
                    r#"{"error":"invalid_grant","error_description":"The refresh token has expired."}"#,
                ))
                .mount(&server.server)
                .await;
        });
        let provider = GggProvider::new(config(&server.uri, token_path)).unwrap();
        assert!(matches!(
            provider.load_stash(&request(), &FakeClock::new(NOW)),
            Err(ProviderError::SessionExpired { .. })
        ));
    }

    #[test]
    fn a_missing_account_leagues_scope_is_a_clear_forbidden_error() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("ggg-oauth.json");
        oauth::save_tokens(&path, &tokens()).unwrap();
        let server = Server::start();
        server.mount_status(403, "/account/leagues", "");
        let provider = GggProvider::new(config(&server.uri, path)).unwrap();
        match provider.load_stash(&request(), &FakeClock::new(NOW)) {
            Err(ProviderError::Forbidden { detail, .. }) => {
                assert!(detail.contains("account:leagues"));
            }
            other => panic!("expected a forbidden error, got {other:?}"),
        }
    }

    #[test]
    fn requests_carry_the_bearer_token_and_oauth_user_agent() {
        let dir = TempDir::new().unwrap();
        let token_path = dir.path().join("ggg-oauth.json");
        oauth::save_tokens(&token_path, &tokens()).unwrap();
        let server = Server::start();
        server.runtime.block_on(async {
            Mock::given(method("GET"))
                .and(path("/account/leagues"))
                .and(header("authorization", "Bearer access-token-for-tests"))
                .and(header(
                    "user-agent",
                    format!(
                        "OAuth test-client/{} (contact: tester@example.invalid) wealthytui",
                        env!("CARGO_PKG_VERSION")
                    ),
                ))
                .and(header("accept", "application/json"))
                .respond_with(ResponseTemplate::new(200).set_body_string(
                    r#"{"leagues":[{"id":"Standard","name":"Standard","category":{"current":true}}]}"#,
                ))
                .mount(&server.server)
                .await;
            Mock::given(method("GET"))
                .and(path("/stash/Standard"))
                .and(header("authorization", "Bearer access-token-for-tests"))
                .respond_with(ResponseTemplate::new(200).set_body_string(
                    r#"{"stashes":[{"id":"aaa111","name":"Currency","type":"CurrencyStash"}]}"#,
                ))
                .mount(&server.server)
                .await;
            Mock::given(method("GET"))
                .and(path("/stash/Standard/aaa111"))
                .and(header("authorization", "Bearer access-token-for-tests"))
                .respond_with(ResponseTemplate::new(200).set_body_string(
                    r#"{"stash":{"items":[{"typeLine":"Chaos Orb","frameType":5,"stackSize":1}]}}"#,
                ))
                .mount(&server.server)
                .await;
        });
        let provider = GggProvider::new(config(&server.uri, token_path)).unwrap();
        let data = provider
            .load_stash(&request(), &FakeClock::new(NOW))
            .unwrap();
        assert_eq!(data.items.len(), 1);
    }

    #[test]
    fn a_429_without_retry_after_uses_the_active_rate_limit_state() {
        let dir = TempDir::new().unwrap();
        let token_path = dir.path().join("ggg-oauth.json");
        oauth::save_tokens(&token_path, &tokens()).unwrap();
        let server = Server::start();
        server.mount_json(
            "GET",
            "/account/leagues",
            r#"{"leagues":[{"id":"Standard","name":"Standard","category":{"current":true}}]}"#,
        );
        server.runtime.block_on(async {
            Mock::given(method("GET"))
                .and(path("/stash/Standard"))
                .respond_with(
                    ResponseTemplate::new(429)
                        .insert_header("x-rate-limit-rules", "client")
                        .insert_header("x-rate-limit-client", "10:5:10")
                        .insert_header("x-rate-limit-client-state", "11:5:10"),
                )
                .mount(&server.server)
                .await;
        });
        let provider = GggProvider::new(config(&server.uri, token_path)).unwrap();
        // No `Retry-After`: the server's reported window is the wait (a full period when the
        // budget is spent; the live headers are in `docs/evidence/M9-rate-limits.md`).
        match provider.load_stash(&request(), &FakeClock::new(NOW)) {
            Err(ProviderError::RateLimited {
                retry_after_secs, ..
            }) => assert!(
                (9..=10).contains(&retry_after_secs),
                "the wait is the remaining 5 s window (measured 9 s here), got {retry_after_secs}"
            ),
            other => panic!("expected rate limited, got {other:?}"),
        }
    }

    #[test]
    fn a_tab_filter_reads_only_the_selected_tabs_in_the_selected_order() {
        let dir = TempDir::new().unwrap();
        let server = Server::start();
        server.mount_json(
            "GET",
            "/stash/Standard",
            r#"{"stashes":[
                {"id":"aaa111","name":"Currency","type":"CurrencyStash"},
                {"id":"bbb222","name":"Maps","type":"MapStash"},
                {"id":"ccc333","name":"Gems","type":"GemStash"}
            ]}"#,
        );
        server.mount_json(
            "GET",
            "/stash/Standard/aaa111",
            r#"{"stash":{"items":[{"typeLine":"Chaos Orb","frameType":5,"stackSize":1}]}}"#,
        );
        server.mount_json(
            "GET",
            "/stash/Standard/ccc333",
            r#"{"stash":{"items":[{"typeLine":"Thunderstorm","frameType":4}]}}"#,
        );
        let path = dir.path().join("ggg-oauth.json");
        oauth::save_tokens(&path, &tokens()).unwrap();
        let provider = GggProvider::new(config(&server.uri, path)).unwrap();
        let mut request = request();
        request.league = Some("Standard".to_owned());
        request.tabs = Some(vec!["ccc333".to_owned(), "aaa111".to_owned()]);
        let data = provider.load_stash(&request, &FakeClock::new(NOW)).unwrap();
        assert_eq!(
            data.tabs
                .iter()
                .map(|tab| tab.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Gems", "Currency"],
            "only the selected tabs, in selection order"
        );
        assert_eq!(data.items.len(), 2);
        assert!(
            !data.items.iter().any(|item| item.tab == "Maps"),
            "an untracked tab must not be read"
        );
        assert!(provider.warning().is_none());

        let requests = server
            .runtime
            .block_on(server.server.received_requests())
            .unwrap();
        assert!(
            !requests.iter().any(|req| req.url.path().contains("bbb222")),
            "no request for the untracked tab"
        );
    }

    #[test]
    fn tracked_tabs_that_disappeared_are_skipped_with_a_warning() {
        let dir = TempDir::new().unwrap();
        let server = Server::start();
        server.mount_json(
            "GET",
            "/stash/Standard",
            r#"{"stashes":[{"id":"aaa111","name":"Currency","type":"CurrencyStash"}]}"#,
        );
        server.mount_json(
            "GET",
            "/stash/Standard/aaa111",
            r#"{"stash":{"items":[{"typeLine":"Chaos Orb","frameType":5,"stackSize":1}]}}"#,
        );
        let path = dir.path().join("ggg-oauth.json");
        oauth::save_tokens(&path, &tokens()).unwrap();
        let provider = GggProvider::new(config(&server.uri, path)).unwrap();
        let mut request = request();
        request.league = Some("Standard".to_owned());
        request.tabs = Some(vec!["aaa111".to_owned(), "gone".to_owned()]);
        let data = provider.load_stash(&request, &FakeClock::new(NOW)).unwrap();
        assert_eq!(data.tabs.len(), 1);
        assert_eq!(
            provider.warning().as_deref(),
            Some("1 tracked tab(s) no longer exist and were skipped")
        );
    }

    #[test]
    fn tracking_nothing_reads_no_tab_at_all() {
        // Chosen behaviour (user, 2026-11-14): an empty tracked set means "read no tabs".
        let dir = TempDir::new().unwrap();
        let server = Server::start();
        server.mount_json(
            "GET",
            "/stash/Standard",
            r#"{"stashes":[{"id":"aaa111","name":"Currency","type":"CurrencyStash"}]}"#,
        );
        let path = dir.path().join("ggg-oauth.json");
        oauth::save_tokens(&path, &tokens()).unwrap();
        let provider = GggProvider::new(config(&server.uri, path)).unwrap();
        let mut request = request();
        request.league = Some("Standard".to_owned());
        request.tabs = Some(Vec::new());
        assert!(matches!(
            provider.load_stash(&request, &FakeClock::new(NOW)),
            Err(ProviderError::NoTrackedTabs { .. })
        ));
        let requests = server
            .runtime
            .block_on(server.server.received_requests())
            .unwrap();
        assert_eq!(
            requests.len(),
            1,
            "only the tab list is read; no tab request: {requests:?}"
        );
    }

    #[test]
    fn a_filter_that_matches_nothing_is_a_clear_error() {
        let dir = TempDir::new().unwrap();
        let server = Server::start();
        server.mount_json(
            "GET",
            "/stash/Standard",
            r#"{"stashes":[{"id":"aaa111","name":"Currency","type":"CurrencyStash"}]}"#,
        );
        let path = dir.path().join("ggg-oauth.json");
        oauth::save_tokens(&path, &tokens()).unwrap();
        let provider = GggProvider::new(config(&server.uri, path)).unwrap();
        let mut request = request();
        request.league = Some("Standard".to_owned());
        request.tabs = Some(vec!["gone".to_owned()]);
        match provider.load_stash(&request, &FakeClock::new(NOW)) {
            Err(ProviderError::Malformed { detail, .. }) => {
                assert!(detail.contains("tracked tabs"), "{detail}");
            }
            other => panic!("expected a clear error, got {other:?}"),
        }
    }

    #[test]
    fn the_sliding_window_delays_the_eleventh_request_like_the_live_server() {
        // Live: 10 requests in 15 s succeed, the 11th is refused. The limiter must pause before
        // sending the 11th instead, so a ten-tab sync is instant and a bigger read stays legal.
        let dir = TempDir::new().unwrap();
        let token_path = dir.path().join("ggg-oauth.json");
        oauth::save_tokens(&token_path, &tokens()).unwrap();
        let server = Server::start();
        server.runtime.block_on(async {
            Mock::given(method("GET"))
                .and(path("/stash/Standard"))
                .respond_with(
                    ResponseTemplate::new(200)
                        .insert_header("x-rate-limit-rules", "Account")
                        .insert_header("x-rate-limit-account", "1:1:60")
                        .insert_header("x-rate-limit-account-state", "1:1:0")
                        .set_body_string(
                            r#"{"stashes":[{"id":"aaa111","name":"Currency","type":"CurrencyStash"}]}"#,
                        ),
                )
                .mount(&server.server)
                .await;
        });
        server.runtime.block_on(async {
            Mock::given(method("GET"))
                .and(path("/stash/Standard/aaa111"))
                .respond_with(
                    ResponseTemplate::new(200)
                        .insert_header("x-rate-limit-rules", "Account")
                        .insert_header("x-rate-limit-account", "1:1:60")
                        .insert_header("x-rate-limit-account-state", "1:1:0")
                        .set_body_string(
                            r#"{"stash":{"items":[{"typeLine":"Chaos Orb","frameType":5,"stackSize":1}]}}"#,
                        ),
                )
                .mount(&server.server)
                .await;
            Mock::given(method("GET"))
                .and(path("/stash/Standard/bbb222"))
                .respond_with(
                    ResponseTemplate::new(200).set_body_string(
                        r#"{"stash":{"items":[{"typeLine":"Gem","frameType":4}]}}"#,
                    ),
                )
                .mount(&server.server)
                .await;
        });
        let provider = GggProvider::new(config(&server.uri, token_path)).unwrap();
        // First load with an explicit league: the tab list reports 1 hit of 1.
        let mut first = request();
        first.league = Some("Standard".to_owned());
        provider
            .load_stash(&first, &FakeClock::new(NOW))
            .expect("first load");
        // The limiter now knows a 1-hit/1 s window and has recorded that hit, so the next
        // request must wait for the window rather than exceed it.
        let wait = {
            let mut limiter = provider
                .limiter
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let now = std::time::Instant::now();
            limiter.prune(now);
            (limiter.windows().len(), limiter.wait(now))
        };
        assert_eq!(wait.0, 1, "one window was learned from the headers");
        assert!(
            wait.1 >= Duration::from_millis(500),
            "the spent 1-hit/s budget must delay the next request (waited {:?})",
            wait.1
        );
    }

    #[test]
    fn a_spent_budget_waits_before_the_next_tab_read() {
        let dir = TempDir::new().unwrap();
        let token_path = dir.path().join("ggg-oauth.json");
        oauth::save_tokens(&token_path, &tokens()).unwrap();
        let server = Server::start();
        server.mount_json(
            "GET",
            "/account/leagues",
            r#"{"leagues":[{"id":"Standard","name":"Standard","category":{"current":true}}]}"#,
        );
        server.mount_json(
            "GET",
            "/stash/Standard",
            r#"{"stashes":[
                {"id":"aaa111","name":"Currency","type":"CurrencyStash"},
                {"id":"bbb222","name":"Gems","type":"NormalStash"}
            ]}"#,
        );
        server.runtime.block_on(async {
            Mock::given(method("GET"))
                .and(path("/stash/Standard/aaa111"))
                .respond_with(
                    ResponseTemplate::new(200)
                        .insert_header("x-rate-limit-rules", "client")
                        .insert_header("x-rate-limit-client", "1:1:1")
                        .insert_header("x-rate-limit-client-state", "1:1:0")
                        .set_body_string(
                            r#"{"stash":{"items":[{"typeLine":"Chaos Orb","frameType":5,"stackSize":1}]}}"#,
                        ),
                )
                .mount(&server.server)
                .await;
        });
        server.mount_json(
            "GET",
            "/stash/Standard/bbb222",
            r#"{"stash":{"items":[{"typeLine":"Gem","frameType":4}]}}"#,
        );
        let provider = GggProvider::new(config(&server.uri, token_path)).unwrap();
        let started = std::time::Instant::now();
        let data = provider
            .load_stash(&request(), &FakeClock::new(NOW))
            .unwrap();
        assert_eq!(data.tabs.len(), 2);
        assert!(
            started.elapsed() >= Duration::from_millis(900),
            "the spent 1s budget must delay the next tab read (took {:?})",
            started.elapsed()
        );
    }
}

#[cfg(test)]
mod league_tests {
    use super::*;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[test]
    fn the_league_list_reports_every_league_and_marks_the_current_one() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let server = runtime.block_on(async {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .and(path("/account/leagues"))
                .respond_with(ResponseTemplate::new(200).set_body_string(
                    r#"{"leagues":[
                        {"id":"Standard","name":"Standard"},
                        {"id":"Covens","name":"Covens","category":{"current":true}},
                        {"id":"HC Covens","name":"HC Covens"}
                    ]}"#,
                ))
                .mount(&server)
                .await;
            server
        });
        let dir = tempfile::TempDir::new().unwrap();
        let token_path = dir.path().join("ggg-oauth.json");
        let now: Timestamp = 1_800_000_000_000;
        let tokens = StoredTokens {
            access_token: "access-token-for-tests".to_owned(),
            refresh_token: None,
            expires_at: now + 3_600_000,
            scope: "account:stashes account:leagues".to_owned(),
            username: None,
            client_id: "test-client".to_owned(),
            contact: "tester@example.invalid".to_owned(),
            token_type: None,
        };
        oauth::save_tokens(&token_path, &tokens).unwrap();
        let mut oauth = OAuthConfig::new("tester@example.invalid");
        oauth.client_id = "test-client".to_owned();
        let provider = GggProvider::new(GggConfig {
            base_url: server.uri(),
            token_path,
            timeout: Duration::from_secs(2),
            oauth,
            cancel: None,
        })
        .unwrap();
        let (leagues, current) = provider.leagues(Game::Poe1, now).unwrap();
        assert_eq!(current, "Covens");
        assert_eq!(
            leagues.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(),
            vec!["Standard", "Covens", "HC Covens"]
        );
        assert!(!leagues[0].current);
        assert!(leagues[1].current);
        assert_eq!(leagues[2].name, "HC Covens");
    }
}
