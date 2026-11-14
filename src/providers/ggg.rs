//! Official Path of Exile stash reader (GGG OAuth, PoE1 only).
//!
//! Endpoints (verified against <https://www.pathofexile.com/developer/docs/reference#stashes>):
//! - `GET /account/leagues` with `account:leagues`
//! - `GET /stash/<league>` for the tab list
//! - `GET /stash/<league>/<stash_id>[/<substash_id>]` for a tab's items
//!
//! The official item model has no poe.ninja category or unit price. Categories are derived from the
//! stash tab type and `frameType`; prices are applied later by the ordinary poe.ninja step. Unknown
//! items therefore keep a zero fallback price instead of pretending to know one.

use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::blocking::{Client, Response};
use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderMap, RETRY_AFTER, USER_AGENT};
use reqwest::redirect::Policy;
use serde::Deserialize;

use crate::clock::Clock;
use crate::errors::{CONNECT_TIMEOUT, TOTAL_TIMEOUT};
use crate::model::{Game, StashData, StashItem, StashTab, Timestamp};
use crate::oauth::{self, OAuthConfig, OAuthError, StoredTokens};

use super::{LoadRequest, ProviderError, StashProvider};

pub const PROVIDER_NAME: &str = "pathofexile";
pub const DEFAULT_BASE_URL: &str = "https://api.pathofexile.com";
pub const MAX_BODY_BYTES: u64 = 16 * 1024 * 1024;
/// A small pause between per-tab reads. Rate-limit headers are still the authority.
pub const TAB_READ_DELAY: Duration = Duration::from_millis(100);

#[derive(Debug, Clone)]
pub struct GggConfig {
    pub base_url: String,
    pub token_path: std::path::PathBuf,
    pub timeout: Duration,
    pub oauth: OAuthConfig,
    pub cancel: Option<Arc<AtomicBool>>,
}

impl GggConfig {
    /// Real defaults. The token path is the platform config file for `stash-tui`.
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
    /// The latest `X-Rate-Limit-*` budget from the server. Requests wait before the next call
    /// when the server says the budget is exhausted.
    rate_limit: Mutex<Vec<RateRule>>,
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
            rate_limit: Mutex::new(Vec::new()),
        })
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
        let rules = parse_rate_limits(response.headers());
        let computed_wait = rate_limit_wait(&rules).as_secs();
        {
            let mut stored = self
                .rate_limit
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *stored = rules;
        }
        let retry_after = retry_after(&response)
            .or_else(|| (status == 429 && computed_wait > 0).then_some(computed_wait));
        if let Some(error) = classify_status(PROVIDER_NAME, status, retry_after) {
            return Err(error);
        }
        let body = read_body(response)?;
        serde_json::from_slice(&body).map_err(|error| ProviderError::Malformed {
            provider: PROVIDER_NAME,
            detail: format!("{} returned unreadable JSON: {error}", self.config.base_url),
        })
    }

    /// Validate the saved token with exactly two requests: `/account/leagues` and `/stash/<league>`.
    /// Pass `league` to test a specific league (for example `Standard`) instead of the current one.
    pub fn check(
        &self,
        now: Timestamp,
        league: Option<&str>,
    ) -> Result<CheckResult, ProviderError> {
        let tokens = self.tokens(now)?;
        let account_league = self.account_league(&tokens)?;
        let league = league.unwrap_or(&account_league).to_owned();
        let stashes = self.stash_list(&tokens, &league)?;
        let rate_limits = self
            .rate_limit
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

    /// Sleep until the server's reported budget allows another request. Cancellation stays prompt.
    fn wait_for_rate_limit(&self) -> Result<(), ProviderError> {
        let wait = {
            let stored = self
                .rate_limit
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            rate_limit_wait(&stored)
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

    fn account_league(&self, tokens: &StoredTokens) -> Result<String, ProviderError> {
        let url = format!(
            "{}/account/leagues",
            self.config.base_url.trim_end_matches('/')
        );
        let response: LeagueList = self.get_json(tokens, &url)?;
        let leagues = response.leagues;
        if leagues.is_empty() {
            return Err(ProviderError::Malformed {
                provider: PROVIDER_NAME,
                detail: "the account has no Path of Exile 1 leagues".to_owned(),
            });
        }
        let current = leagues
            .iter()
            .find(|league| {
                league
                    .category
                    .as_ref()
                    .and_then(|category| category.current)
                    .unwrap_or(false)
            })
            .or_else(|| leagues.first())
            .ok_or_else(|| ProviderError::Malformed {
                provider: PROVIDER_NAME,
                detail: "the account has no Path of Exile 1 leagues".to_owned(),
            })?;
        Ok(current.id.clone())
    }

    fn stash_list(
        &self,
        tokens: &StoredTokens,
        league: &str,
    ) -> Result<Vec<StashSummary>, ProviderError> {
        let url = format!(
            "{}/stash/{}",
            self.config.base_url.trim_end_matches('/'),
            oauth::percent_encode(league)
        );
        let response: StashList = self.get_json(tokens, &url).map_err(|error| match error {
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
        league: &str,
        leaf: &Leaf,
    ) -> Result<Vec<ItemJson>, ProviderError> {
        let base = format!(
            "{}/stash/{}",
            self.config.base_url.trim_end_matches('/'),
            oauth::percent_encode(league)
        );
        let url = match &leaf.parent {
            Some(parent) => format!(
                "{base}/{}/{}",
                oauth::percent_encode(parent),
                oauth::percent_encode(&leaf.id)
            ),
            None => format!("{base}/{}", oauth::percent_encode(&leaf.id)),
        };
        let response: StashDetail = self.get_json(tokens, &url)?;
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

    fn load_stash(
        &self,
        request: &LoadRequest,
        clock: &dyn Clock,
    ) -> Result<StashData, ProviderError> {
        if request.game != Game::Poe1 {
            return Err(ProviderError::Malformed {
                provider: PROVIDER_NAME,
                detail: "the official GGG stash API exposes Path of Exile 1 stashes only"
                    .to_owned(),
            });
        }
        let now = clock.now();
        let tokens = self.tokens(now)?;
        let league = match request.league.clone() {
            Some(league) => league,
            None => self.account_league(&tokens).map_err(|error| match error {
                ProviderError::Forbidden { .. } => ProviderError::Forbidden {
                    provider: PROVIDER_NAME,
                    detail:
                        "the token was not granted account:leagues; pass --league <name> or log in again"
                            .to_owned(),
                },
                other => other,
            })?,
        };
        let summaries = self.stash_list(&tokens, &league)?;
        let leaves = flatten(&summaries);
        if leaves.is_empty() {
            return Err(ProviderError::Empty {
                provider: PROVIDER_NAME,
            });
        }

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
                _ => self.stash_items(&tokens, &league, &leaf)?,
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
            retry_after_secs: retry_after.unwrap_or(60),
        }),
        500..=599 => Some(ProviderError::Server { provider, status }),
        _ => None,
    }
}

/// One `X-Rate-Limit-{rule}` / `X-Rate-Limit-{rule}-State` pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RateRule {
    pub name: String,
    pub max_hits: u64,
    pub period_secs: u64,
    pub restricted_secs: u64,
    pub current_hits: u64,
    pub state_period_secs: u64,
    pub active_restriction_secs: u64,
}

/// Parse every `X-Rate-Limit-*` policy the server reported.
///
/// Header names are case-insensitive; `reqwest` exposes them lowercased. Missing or malformed
/// values are ignored rather than guessed.
pub fn parse_rate_limits(headers: &HeaderMap) -> Vec<RateRule> {
    let Some(rules) = headers
        .get("x-rate-limit-rules")
        .and_then(|value| value.to_str().ok())
    else {
        return Vec::new();
    };
    let mut parsed = Vec::new();
    for name in rules
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        let lower = name.to_ascii_lowercase();
        let Some(limit) = headers
            .get(format!("x-rate-limit-{lower}"))
            .and_then(|value| value.to_str().ok())
        else {
            continue;
        };
        let Some(state) = headers
            .get(format!("x-rate-limit-{lower}-state"))
            .and_then(|value| value.to_str().ok())
        else {
            continue;
        };
        let limits = parse_triples(limit);
        let states = parse_triples(state);
        for (limit, state) in limits.into_iter().zip(states) {
            let (max_hits, period_secs, restricted_secs) = limit;
            let (current_hits, state_period_secs, active_restriction_secs) = state;
            parsed.push(RateRule {
                name: lower.clone(),
                max_hits,
                period_secs,
                restricted_secs,
                current_hits,
                state_period_secs,
                active_restriction_secs,
            });
        }
    }
    parsed
}

fn parse_triples(value: &str) -> Vec<(u64, u64, u64)> {
    value
        .split(',')
        .filter_map(|triple| {
            let mut parts = triple.trim().split(':');
            let hits = parts.next()?.trim().parse::<u64>().ok()?;
            let period = parts.next()?.trim().parse::<u64>().ok()?;
            let restricted = parts.next()?.trim().parse::<u64>().ok()?;
            Some((hits, period, restricted))
        })
        .collect()
}

/// Conservative wait before the next request, based on the latest policy state.
///
/// - an active restriction waits exactly that long;
/// - a fully spent budget waits one full period (the server does not expose the window start);
/// - otherwise no wait is needed.
pub fn rate_limit_wait(rules: &[RateRule]) -> Duration {
    let mut wait = 0u64;
    for rule in rules {
        if rule.active_restriction_secs > 0 {
            wait = wait.max(rule.active_restriction_secs);
        } else if rule.max_hits > 0 && rule.current_hits > rule.max_hits {
            // Already over the limit but the server did not report an active restriction. Use the
            // restriction the policy advertises rather than guessing a shorter wait.
            wait = wait.max(rule.period_secs.max(rule.restricted_secs));
        } else if rule.max_hits > 0 && rule.current_hits == rule.max_hits && rule.period_secs > 0 {
            wait = wait.max(rule.period_secs);
        }
    }
    Duration::from_secs(wait)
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
struct LeagueList {
    #[serde(default)]
    leagues: Vec<League>,
}

#[derive(Debug, Deserialize)]
struct League {
    id: String,
    #[serde(default)]
    category: Option<LeagueCategory>,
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
    fn poe2_is_rejected_before_any_request() {
        let dir = TempDir::new().unwrap();
        let provider =
            GggProvider::new(config("http://127.0.0.1:9", dir.path().join("token.json"))).unwrap();
        let mut request = request();
        request.game = Game::Poe2;
        let error = provider
            .load_stash(&request, &FakeClock::new(NOW))
            .unwrap_err();
        assert!(error.to_string().contains("Path of Exile 1"));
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
            ProviderError::Server { status: 500, .. }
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
    fn rate_limit_headers_are_parsed_and_waits_are_conservative() {
        use reqwest::header::HeaderValue;
        let mut headers = HeaderMap::new();
        headers.insert("x-rate-limit-rules", HeaderValue::from_static("ip,client"));
        headers.insert("x-rate-limit-ip", HeaderValue::from_static("10:5:10"));
        headers.insert("x-rate-limit-ip-state", HeaderValue::from_static("1:5:0"));
        headers.insert("x-rate-limit-client", HeaderValue::from_static("2:60:120"));
        headers.insert(
            "x-rate-limit-client-state",
            HeaderValue::from_static("2:60:0"),
        );
        let rules = parse_rate_limits(&headers);
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[1].name, "client");
        assert_eq!(rules[1].max_hits, 2);
        assert_eq!(rules[1].current_hits, 2);
        assert_eq!(
            rate_limit_wait(&rules),
            Duration::from_secs(60),
            "a spent budget waits a full period; the restriction time wins if it is longer"
        );

        headers.insert(
            "x-rate-limit-client-state",
            HeaderValue::from_static("1:60:0"),
        );
        headers.insert("x-rate-limit-ip-state", HeaderValue::from_static("1:5:7"));
        let rules = parse_rate_limits(&headers);
        assert_eq!(
            rate_limit_wait(&rules),
            Duration::from_secs(7),
            "an active restriction is used even when the budget is not exhausted"
        );

        headers.remove("x-rate-limit-rules");
        assert!(parse_rate_limits(&headers).is_empty());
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
                    "OAuth test-client/0.1.0 (contact: tester@example.invalid) stash-tui",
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
        assert!(matches!(
            provider.load_stash(&request(), &FakeClock::new(NOW)),
            Err(ProviderError::RateLimited {
                retry_after_secs: 10,
                ..
            })
        ));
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
