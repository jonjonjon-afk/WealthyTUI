//! Blocking client for the public Path of Exile 2 `trade2` API.
//!
//! This is the transport layer for the temporary public-tab source. It does not implement
//! [`StashProvider`] yet (M74/M75 wire that on top): it only reads leagues, runs an account+marker
//! search, fetches listings in batches of at most ten, observes the independent search/fetch
//! `X-Rate-Limit-*` policies and returns typed [`ProviderError`]s.
//!
//! Politeness: descriptive User-Agent, redirects disabled, connect/total timeouts, a response body
//! cap, cancellation-aware rate-limit waits, and no retries on auth/refusal failures.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::blocking::{Client, RequestBuilder, Response};
use reqwest::header::{ACCEPT, CONTENT_TYPE};
use reqwest::redirect::Policy;

use crate::clock::Clock;
use crate::errors::{CONNECT_TIMEOUT, TOTAL_TIMEOUT};
use crate::model::{StashData, StashItem, StashTab};
use crate::store::{Store, StoreError};
pub use crate::trade2::PROVIDER_NAME;
use crate::trade2::{
    self, FetchEntry, IntRange, LeagueEntry, Marker, ParsedFetch, SearchBody, SearchFacets,
    SearchResult,
};

use super::ggg::LeagueOption;
use super::ratelimit::{self, RateLimiter, RateRule};
use super::{LoadRequest, ProviderError, StashProvider};

pub const DEFAULT_BASE_URL: &str = "https://www.pathofexile.com";
/// SQLite `settings` keys for the public source.
pub const ACCOUNT_SETTING: &str = "public-account";
/// Ordered comma-separated marker list; the first marker has priority.
pub const MARKERS_SETTING: &str = "public-markers";
/// Legacy single-marker key, kept readable/writable for older builds.
pub const MARKER_SETTING: &str = "public-marker";
pub const MAX_PUBLIC_MARKERS: usize = 16;

/// Account handle and ordered marker prices persisted in the local SQLite settings table.
#[derive(Debug, Clone, PartialEq)]
pub struct PublicSettings {
    pub account: String,
    pub markers: Vec<Marker>,
}

impl Default for PublicSettings {
    fn default() -> Self {
        Self {
            account: String::new(),
            markers: vec![Marker::mirror()],
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoadedPublicSettings {
    pub settings: PublicSettings,
    /// Readable warning when an invalid persisted setting was ignored.
    pub warning: Option<String>,
}

/// Format markers for the UI/settings as a comma-separated ordered list.
pub fn format_markers(markers: &[Marker]) -> String {
    markers
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Parse an ordered comma-separated marker list, rejecting invalid entries and deduping.
pub fn parse_markers(text: &str) -> Result<Vec<Marker>, String> {
    if text.trim().is_empty() {
        return Err("Enter a marker price as amount:currency, e.g. 1:mirror".to_owned());
    }
    let mut markers: Vec<Marker> = Vec::new();
    for part in text.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let Some(marker) = Marker::parse_entry(part) else {
            return Err(format!(
                "Invalid marker `{part}` — use amount:currency or amount:currency=Tab name, e.g. 1:mirror=Currency"
            ));
        };
        if !markers.iter().any(|existing| existing.same_price(&marker)) {
            markers.push(marker);
        }
        if markers.len() > MAX_PUBLIC_MARKERS {
            return Err(format!(
                "Use at most {MAX_PUBLIC_MARKERS} marker prices in one sync"
            ));
        }
    }
    if markers.is_empty() {
        return Err("Enter a marker price as amount:currency, e.g. 1:mirror".to_owned());
    }
    Ok(markers)
}

fn dedupe_markers(markers: &[Marker]) -> Vec<Marker> {
    let mut result: Vec<Marker> = Vec::new();
    for marker in markers {
        if !result.iter().any(|existing| existing.same_price(marker)) {
            result.push(marker.clone());
        }
        if result.len() >= MAX_PUBLIC_MARKERS {
            break;
        }
    }
    if result.is_empty() {
        result.push(Marker::mirror());
    }
    result
}

impl PublicSettings {
    /// Load the persisted account and ordered markers. Missing values stay empty/default;
    /// invalid values are ignored with a readable warning instead of crashing startup.
    /// Reads `public-markers` first and falls back to the legacy `public-marker` key.
    pub fn load(store: &Store) -> Result<LoadedPublicSettings, StoreError> {
        let mut warnings = Vec::new();
        let account = match store.setting(ACCOUNT_SETTING)? {
            Some(value) => {
                let trimmed = value.trim();
                if valid_account_handle(trimmed) {
                    trimmed.to_owned()
                } else if trimmed.is_empty() {
                    String::new()
                } else {
                    warnings.push("saved public account is invalid and was ignored".to_owned());
                    String::new()
                }
            }
            None => String::new(),
        };
        let markers = if let Some(value) = store.setting(MARKERS_SETTING)? {
            let mut markers: Vec<Marker> = Vec::new();
            let mut invalid = false;
            let mut too_many = false;
            for part in value.split(',') {
                let part = part.trim();
                if part.is_empty() {
                    continue;
                }
                match Marker::parse_entry(part) {
                    Some(marker) => {
                        if !markers.iter().any(|existing| existing.same_price(&marker)) {
                            if markers.len() < MAX_PUBLIC_MARKERS {
                                markers.push(marker);
                            } else {
                                too_many = true;
                            }
                        }
                    }
                    None => invalid = true,
                }
            }
            if markers.is_empty() {
                if invalid || !value.trim().is_empty() {
                    warnings.push(
                        "saved public marker is invalid and was ignored; using 1:mirror".to_owned(),
                    );
                }
                vec![Marker::mirror()]
            } else {
                if invalid {
                    warnings.push("saved public marker is invalid and was ignored".to_owned());
                }
                if too_many {
                    warnings.push(format!(
                        "saved public marker list is longer than {MAX_PUBLIC_MARKERS}; extra markers were ignored"
                    ));
                }
                markers
            }
        } else {
            match store.setting(MARKER_SETTING)? {
                Some(value) => {
                    let trimmed = value.trim();
                    if trimmed.is_empty() {
                        vec![Marker::mirror()]
                    } else {
                        match Marker::parse_entry(trimmed) {
                            Some(marker) => vec![marker],
                            None => {
                                warnings.push(
                                    "saved public marker is invalid and was ignored; using 1:mirror"
                                        .to_owned(),
                                );
                                vec![Marker::mirror()]
                            }
                        }
                    }
                }
                None => vec![Marker::mirror()],
            }
        };
        Ok(LoadedPublicSettings {
            settings: Self { account, markers },
            warning: (!warnings.is_empty()).then(|| warnings.join("; ")),
        })
    }

    /// Persist the account and ordered markers in SQLite `settings`; an empty account clears
    /// the account key. The legacy single-marker key mirrors the first (highest-priority) marker.
    pub fn save(store: &Store, account: &str, markers: &[Marker]) -> Result<(), StoreError> {
        let account = account.trim();
        let account_value = (!account.is_empty()).then_some(account);
        store.set_setting(ACCOUNT_SETTING, account_value)?;
        let markers = dedupe_markers(markers);
        let markers_text = format_markers(&markers);
        store.set_setting(MARKERS_SETTING, Some(markers_text.as_str()))?;
        let first = markers[0].price_text();
        store.set_setting(MARKER_SETTING, Some(first.as_str()))?;
        Ok(())
    }
}

/// True for a Path of Exile account handle with a discriminator such as `Name#1234`.
pub fn valid_account_handle(account: &str) -> bool {
    let Some((name, tag)) = account.split_once('#') else {
        return false;
    };
    !name.trim().is_empty()
        && !tag.trim().is_empty()
        && !account
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
}

impl PublicConfig {
    /// Build the public provider config from persisted SQLite settings.
    pub fn from_settings(settings: &PublicSettings) -> Self {
        Self::default()
            .with_account(settings.account.clone())
            .with_markers(settings.markers.clone())
    }

    pub fn with_env_base_url(mut self) -> Self {
        if let Ok(value) = std::env::var("WEALTHYTUI_PUBLIC_BASE_URL")
            && !value.trim().is_empty()
        {
            self.base_url = value.trim().to_owned();
        }
        self
    }
}
pub const USER_AGENT: &str = concat!(
    "wealthytui/",
    env!("CARGO_PKG_VERSION"),
    " (local Path of Exile wealth viewer)"
);
pub const MAX_BODY_BYTES: u64 = 16 * 1024 * 1024;
pub const DEFAULT_MAX_SEARCHES: usize = 64;
const CANCEL_POLL_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Debug, Clone)]
pub struct PublicConfig {
    pub account: String,
    /// Ordered marker prices; the first marker is scanned/fetched first.
    pub markers: Vec<Marker>,
    pub base_url: String,
    pub timeout: Duration,
    pub cancel: Option<Arc<AtomicBool>>,
    /// Maximum search requests (including recursive split queries) for one sync.
    pub max_searches: usize,
}

impl PublicConfig {
    pub fn new() -> Self {
        Self {
            account: String::new(),
            markers: vec![Marker::mirror()],
            base_url: DEFAULT_BASE_URL.to_owned(),
            timeout: TOTAL_TIMEOUT,
            cancel: None,
            max_searches: DEFAULT_MAX_SEARCHES,
        }
    }

    pub fn with_account(mut self, account: impl Into<String>) -> Self {
        self.account = account.into();
        self
    }

    /// Single-marker convenience; see [`Self::with_markers`] for an ordered list.
    pub fn with_marker(self, marker: Marker) -> Self {
        self.with_markers(vec![marker])
    }

    pub fn with_markers(mut self, markers: impl IntoIterator<Item = Marker>) -> Self {
        let markers: Vec<Marker> = markers.into_iter().collect();
        self.markers = dedupe_markers(&markers);
        self
    }

    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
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

    pub fn with_max_searches(mut self, max_searches: usize) -> Self {
        self.max_searches = max_searches;
        self
    }
}

impl Default for PublicConfig {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Resource {
    Leagues,
    Search,
    Fetch,
}

pub struct PublicClient {
    config: PublicConfig,
    client: Client,
    leagues_limiter: Mutex<RateLimiter>,
    search_limiter: Mutex<RateLimiter>,
    fetch_limiter: Mutex<RateLimiter>,
    last_search_rules: Mutex<Vec<RateRule>>,
    last_fetch_rules: Mutex<Vec<RateRule>>,
}

impl PublicClient {
    pub fn new(config: PublicConfig) -> Result<Self, ProviderError> {
        let client = Client::builder()
            .timeout(config.timeout)
            .connect_timeout(CONNECT_TIMEOUT)
            .redirect(Policy::none())
            .user_agent(USER_AGENT)
            .build()
            .map_err(|error| ProviderError::Unavailable {
                provider: PROVIDER_NAME,
                detail: error.to_string(),
            })?;
        Ok(Self {
            config,
            client,
            leagues_limiter: Mutex::new(RateLimiter::default()),
            search_limiter: Mutex::new(RateLimiter::default()),
            fetch_limiter: Mutex::new(RateLimiter::default()),
            last_search_rules: Mutex::new(Vec::new()),
            last_fetch_rules: Mutex::new(Vec::new()),
        })
    }

    /// `GET /api/trade2/data/leagues`.
    pub fn leagues(&self) -> Result<Vec<LeagueEntry>, ProviderError> {
        let url = trade2::leagues_url(&self.config.base_url);
        let request = self.client.get(url).header(ACCEPT, "application/json");
        let body = self.send(Resource::Leagues, request)?;
        trade2::parse_leagues(&body)
    }

    /// `POST /api/trade2/search/poe2/<league>` for one account and one marker price.
    pub fn search(
        &self,
        league: &str,
        account: &str,
        marker: &Marker,
    ) -> Result<SearchResult, ProviderError> {
        self.search_with_facets(league, account, marker, &SearchFacets::default())
    }

    /// Search with extra partition facets added to the account + marker query.
    pub fn search_with_facets(
        &self,
        league: &str,
        account: &str,
        marker: &Marker,
        facets: &SearchFacets,
    ) -> Result<SearchResult, ProviderError> {
        let url = trade2::search_url(&self.config.base_url, league);
        let body = trade2::search_body_with_facets(account, marker, facets);
        let bytes = encode_body(&body)?;
        let request = self
            .client
            .post(url)
            .header(ACCEPT, "application/json")
            .header(CONTENT_TYPE, "application/json")
            .body(bytes);
        let response = self.send(Resource::Search, request)?;
        trade2::parse_search(&response)
    }

    /// Fetch every listing id in batches of at most [`trade2::MAX_FETCH_IDS`].
    ///
    /// A null entry in any batch is skipped and counted in [`ParsedFetch::vanished`]. An empty id
    /// list makes no request.
    pub fn fetch(&self, query_id: &str, ids: &[String]) -> Result<ParsedFetch, ProviderError> {
        let mut combined = ParsedFetch::default();
        for batch in trade2::batch_ids(ids) {
            if self.cancelled() {
                return Err(ProviderError::Cancelled {
                    provider: PROVIDER_NAME,
                });
            }
            let url = trade2::fetch_url(&self.config.base_url, &batch, query_id);
            let request = self.client.get(url).header(ACCEPT, "application/json");
            let body = self.send(Resource::Fetch, request)?;
            let parsed = trade2::parse_fetch(&body)?;
            combined.entries.extend(parsed.entries);
            combined.vanished += parsed.vanished;
        }
        Ok(combined)
    }

    /// The latest search rate-limit policy reported by the server, for diagnostics/tests.
    pub fn search_rate_limits(&self) -> Vec<RateRule> {
        self.last_search_rules
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// The latest fetch rate-limit policy reported by the server, for diagnostics/tests.
    pub fn fetch_rate_limits(&self) -> Vec<RateRule> {
        self.last_fetch_rules
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn cancelled(&self) -> bool {
        self.config
            .cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::SeqCst))
    }

    fn limiter(&self, resource: Resource) -> &Mutex<RateLimiter> {
        match resource {
            Resource::Leagues => &self.leagues_limiter,
            Resource::Search => &self.search_limiter,
            Resource::Fetch => &self.fetch_limiter,
        }
    }

    fn wait_for_rate_limit(&self, resource: Resource) -> Result<(), ProviderError> {
        let wait = {
            let mut limiter = self
                .limiter(resource)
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
            let step = remaining.min(CANCEL_POLL_INTERVAL);
            std::thread::sleep(step);
            remaining -= step;
        }
        if self.cancelled() {
            return Err(ProviderError::Cancelled {
                provider: PROVIDER_NAME,
            });
        }
        Ok(())
    }

    fn observe(&self, resource: Resource, response: &Response) {
        let rules = ratelimit::parse_rate_limits(response.headers());
        let retry_after = retry_after(response);
        let status = response.status().as_u16();
        let now = Instant::now();
        {
            let mut limiter = self
                .limiter(resource)
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            // Observe first so the request we just sent is counted in the right window.
            limiter.observe(&rules, now);
            limiter.record(now);
            if let Some(retry_after) = retry_after {
                limiter.penalise(Duration::from_secs(retry_after), now);
            } else if status == 429 {
                let state_wait = limiter.wait(now);
                if !state_wait.is_zero() {
                    limiter.penalise(state_wait, now);
                }
            }
        }
        if !rules.is_empty() {
            let slot = match resource {
                Resource::Search => Some(&self.last_search_rules),
                Resource::Fetch => Some(&self.last_fetch_rules),
                Resource::Leagues => None,
            };
            if let Some(slot) = slot {
                *slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = rules;
            }
        }
    }

    fn rate_limit_wait(&self, resource: Resource, response: &Response) -> u64 {
        if let Some(retry_after) = retry_after(response).filter(|wait| *wait > 0) {
            return retry_after;
        }
        let now = Instant::now();
        let mut limiter = self
            .limiter(resource)
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        limiter.prune(now);
        limiter.wait(now).as_secs().max(1)
    }

    fn send(&self, resource: Resource, request: RequestBuilder) -> Result<Vec<u8>, ProviderError> {
        self.wait_for_rate_limit(resource)?;
        if self.cancelled() {
            return Err(ProviderError::Cancelled {
                provider: PROVIDER_NAME,
            });
        }
        let response = request.send().map_err(|error| {
            if self.cancelled() && !error.is_timeout() {
                ProviderError::Cancelled {
                    provider: PROVIDER_NAME,
                }
            } else {
                request_error(error)
            }
        })?;
        let status = response.status().as_u16();
        self.observe(resource, &response);
        if status == 429 {
            return Err(ProviderError::RateLimited {
                provider: PROVIDER_NAME,
                retry_after_secs: self.rate_limit_wait(resource, &response),
            });
        }
        if status == 401 {
            return Err(ProviderError::Forbidden {
                provider: PROVIDER_NAME,
                detail: "the public trade2 API refused the request (HTTP 401)".to_owned(),
            });
        }
        if status == 403 {
            let content_type_html = is_html(&response);
            let body = read_body(response)?;
            if content_type_html || body_looks_html(&body) {
                return Err(ProviderError::Unavailable {
                    provider: PROVIDER_NAME,
                    detail:
                        "the public trade2 API returned an HTML block page (HTTP 403; Cloudflare challenge)"
                            .to_owned(),
                });
            }
            return Err(ProviderError::Forbidden {
                provider: PROVIDER_NAME,
                detail: "the public trade2 API refused the request (HTTP 403)".to_owned(),
            });
        }
        if (500..=599).contains(&status) {
            return Err(ProviderError::Server {
                provider: PROVIDER_NAME,
                status,
            });
        }
        if !(200..=299).contains(&status) {
            return Err(ProviderError::Unavailable {
                provider: PROVIDER_NAME,
                detail: format!("the public trade2 API returned HTTP {status}"),
            });
        }
        read_body(response)
    }
}

/// The search/fetch operations the public provider needs. `PublicClient` is the real
/// implementation; tests substitute a deterministic fake.
pub trait PublicListingSource: Send + Sync {
    fn search(
        &self,
        league: &str,
        account: &str,
        marker: &Marker,
        facets: &SearchFacets,
    ) -> Result<SearchResult, ProviderError>;

    fn fetch(&self, query_id: &str, ids: &[String]) -> Result<ParsedFetch, ProviderError>;

    /// Trade2 league list. Fakes that do not model leagues keep the default error.
    fn leagues(&self) -> Result<Vec<LeagueEntry>, ProviderError> {
        Err(ProviderError::Unavailable {
            provider: PROVIDER_NAME,
            detail: "trade2 leagues are not available from this test source".to_owned(),
        })
    }
}

impl PublicListingSource for PublicClient {
    fn search(
        &self,
        league: &str,
        account: &str,
        marker: &Marker,
        facets: &SearchFacets,
    ) -> Result<SearchResult, ProviderError> {
        self.search_with_facets(league, account, marker, facets)
    }

    fn fetch(&self, query_id: &str, ids: &[String]) -> Result<ParsedFetch, ProviderError> {
        PublicClient::fetch(self, query_id, ids)
    }

    fn leagues(&self) -> Result<Vec<LeagueEntry>, ProviderError> {
        PublicClient::leagues(self)
    }
}

/// Complete public-tab scanner and aggregator.
pub struct PublicProvider {
    config: PublicConfig,
    source: Arc<dyn PublicListingSource>,
    warning: Mutex<Option<String>>,
}

impl PublicProvider {
    pub fn new(config: PublicConfig) -> Result<Self, ProviderError> {
        let client = PublicClient::new(config.clone())?;
        Ok(Self::with_source(config, Arc::new(client)))
    }

    pub fn with_source(config: PublicConfig, source: Arc<dyn PublicListingSource>) -> Self {
        Self {
            config,
            source,
            warning: Mutex::new(None),
        }
    }

    fn cancelled(&self) -> bool {
        self.config
            .cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::SeqCst))
    }

    fn set_warning(&self, warning: Option<String>) {
        if let Ok(mut slot) = self.warning.lock() {
            *slot = warning;
        }
    }

    fn load_complete(
        &self,
        league: &str,
        account: &str,
        marker: &Marker,
        searches_used: &mut usize,
    ) -> Result<Option<ScanResult>, ProviderError> {
        validate_marker(marker)?;
        let scan = Scan {
            provider: self,
            league,
            account,
            marker,
            searches: *searches_used,
            max_searches: self.config.max_searches,
            root_total: 0,
            root_scanned: false,
            seen_ids: HashSet::new(),
            groups: Vec::new(),
        };
        match scan.run()? {
            None => Ok(None),
            Some((result, used)) => {
                *searches_used = used;
                Ok(Some(result))
            }
        }
    }
}

impl PublicProvider {
    /// The Path of Exile 2 leagues reported by trade2, with the first current trade league first.
    pub fn leagues(&self) -> Result<Vec<LeagueOption>, ProviderError> {
        let entries = self.source.leagues()?;
        let poe2: Vec<&LeagueEntry> = entries
            .iter()
            .filter(|entry| entry.realm == "poe2")
            .collect();
        if poe2.is_empty() {
            return Err(ProviderError::Malformed {
                provider: PROVIDER_NAME,
                detail: "trade2 returned no Path of Exile 2 leagues".to_owned(),
            });
        }
        Ok(poe2
            .into_iter()
            .enumerate()
            .map(|(index, entry)| LeagueOption {
                id: entry.id.clone(),
                name: if entry.text.trim().is_empty() {
                    entry.id.clone()
                } else {
                    entry.text.clone()
                },
                current: index == 0,
            })
            .collect())
    }

    /// The default current league: the first `realm=poe2` entry from trade2 `/data/leagues`.
    pub fn default_league(&self) -> Result<String, ProviderError> {
        self.leagues()?
            .into_iter()
            .next()
            .map(|league| league.id)
            .ok_or_else(|| ProviderError::Malformed {
                provider: PROVIDER_NAME,
                detail: "trade2 returned no Path of Exile 2 leagues".to_owned(),
            })
    }
}

impl StashProvider for PublicProvider {
    fn name(&self) -> &'static str {
        "public"
    }

    fn load_stash(
        &self,
        request: &LoadRequest,
        clock: &dyn Clock,
    ) -> Result<StashData, ProviderError> {
        self.set_warning(None);
        let account = self.config.account.trim();
        if account.is_empty() {
            return Err(ProviderError::Unavailable {
                provider: PROVIDER_NAME,
                detail: "no public trade account is configured; configure an account handle such as Name#1234 in the app settings".to_owned(),
            });
        }
        let league = match request.league.as_deref().map(str::trim) {
            Some(league) if !league.is_empty() => league.to_owned(),
            _ => self.default_league()?,
        };
        let markers = self.config.markers.clone();
        if markers.is_empty() {
            return Err(ProviderError::Unavailable {
                provider: PROVIDER_NAME,
                detail: "the public marker price is invalid; use amount:currency such as 1:mirror"
                    .to_owned(),
            });
        }
        for marker in &markers {
            validate_marker(marker)?;
        }

        let mut searches_used = 0usize;
        let mut vanished = 0usize;
        let mut seen_fetched = HashSet::new();
        let mut filtered = 0usize;
        let mut aggregated: BTreeMap<(String, String), Aggregated> = BTreeMap::new();
        let mut tab_order: Vec<String> = Vec::new();
        let mut empty_markers: Vec<String> = Vec::new();

        for marker in &markers {
            let Some(scan) = self.load_complete(&league, account, marker, &mut searches_used)?
            else {
                empty_markers.push(marker.to_string());
                continue;
            };
            let mut entries: Vec<FetchEntry> = Vec::new();
            for (query_id, ids) in &scan.groups {
                if self.cancelled() {
                    return Err(ProviderError::Cancelled {
                        provider: PROVIDER_NAME,
                    });
                }
                let fetched = self.source.fetch(query_id, ids)?;
                vanished += fetched.vanished;
                for entry in fetched.entries {
                    if seen_fetched.insert(entry.id.clone()) {
                        entries.push(entry);
                    }
                }
            }
            let mut marker_tabs: BTreeSet<String> = BTreeSet::new();
            for entry in entries {
                if entry.listing.account.name != account
                    || !marker_matches(&entry.listing.price, marker)
                {
                    filtered += 1;
                    continue;
                }
                let name = entry.display_name().trim().to_owned();
                if name.is_empty() {
                    return Err(ProviderError::Malformed {
                        provider: PROVIDER_NAME,
                        detail: format!("listing {} has no item name", entry.id),
                    });
                }
                let tab = match marker.label.as_deref() {
                    Some(label) if !label.trim().is_empty() => label.trim().to_owned(),
                    _ => entry.tab_name().to_owned(),
                };
                marker_tabs.insert(tab.clone());
                let category = category_for_item(&entry.item);
                let quantity = entry.stack_size();
                let icon = entry
                    .item
                    .icon
                    .clone()
                    .filter(|value| !value.trim().is_empty());
                let slot = aggregated.entry((tab, name)).or_default();
                slot.quantity = slot.quantity.saturating_add(quantity);
                if slot.icon_url.is_none() {
                    slot.icon_url = icon;
                }
                if slot
                    .category
                    .as_deref()
                    .is_none_or(|value| value.trim().is_empty())
                    && !category.is_empty()
                {
                    slot.category = Some(category.to_owned());
                }
            }
            // Keep tab-chip order deterministic: marker priority first, then tab name within
            // a marker. A single-marker sync stays alphabetical as before.
            for tab in marker_tabs {
                if !tab_order.contains(&tab) {
                    tab_order.push(tab);
                }
            }
        }

        if aggregated.is_empty() {
            if vanished > 0 {
                return Err(ProviderError::Unavailable {
                    provider: PROVIDER_NAME,
                    detail: format!(
                        "no public listings remained after fetching ({vanished} vanished between search and fetch); retry the sync"
                    ),
                });
            }
            let marker_label = if markers.len() == 1 {
                format!("marker {}", format_markers(&markers))
            } else {
                format!("markers {}", format_markers(&markers))
            };
            return Err(ProviderError::Unavailable {
                provider: PROVIDER_NAME,
                detail: format!(
                    "no public listings found for the configured account and {marker_label} in {league}; make the marker tabs public and priced at the marker"
                ),
            });
        }

        let mut items = Vec::with_capacity(aggregated.len());
        let mut category_fallbacks = 0u64;
        for ((tab, name), slot) in aggregated {
            let category = slot
                .category
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_default();
            if category.is_empty() {
                category_fallbacks += 1;
            }
            items.push(StashItem {
                name,
                tab,
                category,
                quantity: slot.quantity,
                unit_price_chaos: 0.0,
                icon_url: slot.icon_url,
            });
        }

        let tabs = tab_order
            .into_iter()
            .enumerate()
            .map(|(position, name)| {
                let colour = Some(default_tab_colour(&name));
                StashTab {
                    id: name.to_ascii_lowercase(),
                    item_count: items.iter().filter(|item| item.tab == name).count() as u64,
                    name,
                    colour,
                    position: position as u32,
                    total_chaos: 0.0,
                    stale: false,
                    kind: None,
                }
            })
            .collect();

        let mut notes = Vec::new();
        if !empty_markers.is_empty() {
            notes.push(format!(
                "no public listings for marker {}",
                empty_markers.join(", ")
            ));
        }
        if vanished > 0 {
            notes.push(format!(
                "{vanished} vanished listing(s) were skipped between search and fetch"
            ));
        }
        if filtered > 0 {
            notes.push(format!(
                "{filtered} listing(s) with a different account or marker were ignored"
            ));
        }
        if category_fallbacks > 0 {
            notes.push(format!(
                "{category_fallbacks} item row(s) had no category metadata (poe.ninja/Items fallback)"
            ));
        }
        self.set_warning((!notes.is_empty()).then(|| notes.join("; ")));

        let now = clock.now();
        Ok(StashData {
            items,
            tabs,
            synced_at: now,
            read_at: now,
            league: Some(league),
        })
    }

    fn warning(&self) -> Option<String> {
        self.warning
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

#[derive(Default)]
struct Aggregated {
    quantity: u64,
    icon_url: Option<String>,
    category: Option<String>,
}

struct ScanResult {
    /// Complete search leaves as `(query id, unique listing ids to fetch)`.
    groups: Vec<(String, Vec<String>)>,
}

struct Scan<'a> {
    provider: &'a PublicProvider,
    league: &'a str,
    account: &'a str,
    marker: &'a Marker,
    searches: usize,
    max_searches: usize,
    root_total: u64,
    root_scanned: bool,
    seen_ids: HashSet<String>,
    groups: Vec<(String, Vec<String>)>,
}

impl Scan<'_> {
    fn run(mut self) -> Result<Option<(ScanResult, usize)>, ProviderError> {
        let base = self.search_once(&SearchFacets::default())?;
        if base.total == 0 {
            return Ok(None);
        }
        self.visit(SearchFacets::default(), base)?;
        if self.seen_ids.len() as u64 != self.root_total {
            return Err(ProviderError::Unavailable {
                provider: PROVIDER_NAME,
                detail: format!(
                    "public scan incomplete: collected {} unique listing ids but the search reported {}; split the tab/marker or retry",
                    self.seen_ids.len(),
                    self.root_total
                ),
            });
        }
        if self.seen_ids.is_empty() {
            return Ok(None);
        }
        Ok(Some((
            ScanResult {
                groups: std::mem::take(&mut self.groups),
            },
            self.searches,
        )))
    }

    fn check_cancel(&self) -> Result<(), ProviderError> {
        if self.provider.cancelled() {
            Err(ProviderError::Cancelled {
                provider: PROVIDER_NAME,
            })
        } else {
            Ok(())
        }
    }

    fn budget_error(&self) -> ProviderError {
        ProviderError::Unavailable {
            provider: PROVIDER_NAME,
            detail: format!(
                "public scan incomplete: search budget of {} queries exhausted after collecting {} of {} listing ids; split the tab/marker or retry",
                self.max_searches,
                self.seen_ids.len(),
                self.root_total
            ),
        }
    }

    fn search_once(&mut self, facets: &SearchFacets) -> Result<SearchResult, ProviderError> {
        self.check_cancel()?;
        if self.searches >= self.max_searches {
            return Err(self.budget_error());
        }
        self.check_cancel()?;
        self.searches += 1;
        let response =
            self.provider
                .source
                .search(self.league, self.account, self.marker, facets)?;
        if !self.root_scanned {
            self.root_total = response.total;
            self.root_scanned = true;
        }
        Ok(response)
    }

    fn record_leaf(&mut self, response: &SearchResult) {
        let mut new_ids = Vec::new();
        for id in &response.result {
            if self.seen_ids.insert(id.clone()) {
                new_ids.push(id.clone());
            }
        }
        if !new_ids.is_empty() {
            self.groups.push((response.id.clone(), new_ids));
        }
    }

    fn visit(&mut self, facets: SearchFacets, response: SearchResult) -> Result<(), ProviderError> {
        if response.total <= response.result.len() as u64 {
            self.record_leaf(&response);
            return Ok(());
        }
        let parent_total = response.total;
        let candidates = split_candidates(&facets);
        if candidates.is_empty() {
            return Err(self.unresolved_leaf(parent_total));
        }
        for candidate in candidates {
            self.check_cancel()?;
            let mut child_results = Vec::with_capacity(candidate.children.len());
            let mut sum_total = 0u64;
            let mut single_bin_holds_all = false;
            for child in &candidate.children {
                let result = self.search_once(child)?;
                sum_total = sum_total.saturating_add(result.total);
                if candidate.require_multiple && result.total == parent_total {
                    // A disjoint partition cannot make progress if one child holds every
                    // listing; skip the remaining child queries for this candidate.
                    single_bin_holds_all = true;
                    break;
                }
                child_results.push((child.clone(), result));
            }
            if single_bin_holds_all || sum_total != parent_total {
                continue;
            }
            let nonempty = child_results
                .iter()
                .filter(|(_, result)| result.total > 0)
                .count();
            if candidate.require_multiple && nonempty < 2 {
                continue;
            }
            for (child, result) in child_results {
                self.visit(child, result)?;
            }
            return Ok(());
        }
        Err(self.unresolved_leaf(parent_total))
    }

    fn unresolved_leaf(&self, total: u64) -> ProviderError {
        ProviderError::Unavailable {
            provider: PROVIDER_NAME,
            detail: format!(
                "public scan incomplete: {total} listings could not be split below {} per query; split the tab/marker or retry",
                trade2::MAX_SEARCH_RESULTS
            ),
        }
    }
}

struct SplitCandidate {
    children: Vec<SearchFacets>,
    require_multiple: bool,
}

fn split_candidates(facets: &SearchFacets) -> Vec<SplitCandidate> {
    let mut candidates = Vec::new();
    // Stackable items (currency, essences, ritual, delirium, ...) have no rarity or item level;
    // trying stack size first avoids several dead-end facet queries. If it is not a useful
    // partition the early-abort or single-nonempty check falls through to the other facets.
    if let Some(range) = facets.stack_size {
        if range.narrowed() {
            let children = split_range(range)
                .into_iter()
                .map(|range| {
                    let mut child = facets.clone();
                    child.stack_size = Some(range);
                    child
                })
                .collect();
            candidates.push(SplitCandidate {
                children,
                require_multiple: false,
            });
        }
    } else {
        let children = [(1, 1), (2, 10), (11, 100), (101, 1_000), (1_001, 1_000_000)]
            .into_iter()
            .map(|(min, max)| {
                let mut child = facets.clone();
                child.stack_size = Some(IntRange { min, max });
                child
            })
            .collect();
        candidates.push(SplitCandidate {
            children,
            require_multiple: true,
        });
    }
    if facets.rarity.is_none() {
        let children = ["normal", "magic", "rare", "unique"]
            .into_iter()
            .map(|rarity| {
                let mut child = facets.clone();
                child.rarity = Some(rarity.to_owned());
                child
            })
            .collect();
        candidates.push(SplitCandidate {
            children,
            require_multiple: true,
        });
    }
    if facets.corrupted.is_none() {
        let children = [true, false]
            .into_iter()
            .map(|corrupted| {
                let mut child = facets.clone();
                child.corrupted = Some(corrupted);
                child
            })
            .collect();
        candidates.push(SplitCandidate {
            children,
            require_multiple: true,
        });
    }
    if let Some(range) = facets.item_level {
        if range.narrowed() {
            let children = split_range(range)
                .into_iter()
                .map(|range| {
                    let mut child = facets.clone();
                    child.item_level = Some(range);
                    child
                })
                .collect();
            candidates.push(SplitCandidate {
                children,
                require_multiple: false,
            });
        }
    } else {
        candidates.push(range_candidate(facets, 0, 100, |child, range| {
            child.item_level = Some(range);
        }));
    }
    if let Some(range) = facets.quality {
        if range.narrowed() {
            let children = split_range(range)
                .into_iter()
                .map(|range| {
                    let mut child = facets.clone();
                    child.quality = Some(range);
                    child
                })
                .collect();
            candidates.push(SplitCandidate {
                children,
                require_multiple: false,
            });
        }
    } else {
        candidates.push(range_candidate(facets, 0, 100, |child, range| {
            child.quality = Some(range);
        }));
    }
    candidates
}

fn split_range(range: IntRange) -> [IntRange; 2] {
    let mid = range.min + (range.max - range.min) / 2;
    [
        IntRange {
            min: range.min,
            max: mid,
        },
        IntRange {
            min: mid + 1,
            max: range.max,
        },
    ]
}

fn range_candidate(
    facets: &SearchFacets,
    min: u64,
    max: u64,
    apply: impl Fn(&mut SearchFacets, IntRange),
) -> SplitCandidate {
    let children = split_range(IntRange { min, max })
        .into_iter()
        .map(|range| {
            let mut child = facets.clone();
            apply(&mut child, range);
            child
        })
        .collect();
    SplitCandidate {
        children,
        require_multiple: false,
    }
}

/// Deterministic default chip colour for a public tab name (the trade API sends no tab colour).
pub fn default_tab_colour(name: &str) -> String {
    const PALETTE: [&str; 8] = [
        "#6b7280", "#c9a227", "#7c3aed", "#b45309", "#b91c1c", "#15803d", "#2563eb", "#0f766e",
    ];
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in name.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    PALETTE[(hash as usize) % PALETTE.len()].to_owned()
}

fn marker_matches(price: &trade2::Price, marker: &Marker) -> bool {
    price.currency == marker.currency
        && (price.amount - marker.amount).abs() <= 1e-9 * marker.amount.abs().max(1.0)
}

fn validate_marker(marker: &Marker) -> Result<(), ProviderError> {
    let valid_label = marker.label.as_deref().is_none_or(|label| {
        !label.trim().is_empty() && !label.chars().any(|character| character.is_control())
    });
    if marker.amount.is_finite()
        && marker.amount > 0.0
        && !marker.currency.trim().is_empty()
        && valid_label
    {
        Ok(())
    } else {
        Err(ProviderError::Unavailable {
            provider: PROVIDER_NAME,
            detail: "the public marker is invalid; use amount:currency or amount:currency=Tab name, e.g. 1:mirror=Currency"
                .to_owned(),
        })
    }
}

fn category_for_item(item: &trade2::Item) -> &'static str {
    match item.frame_type {
        Some(5) => "Currency",
        Some(6) => "Divination Cards",
        Some(4) => "Skill Gems",
        Some(3) => "Unique Items",
        _ if item.rarity.as_deref() == Some("unique") => "Unique Items",
        _ => "",
    }
}

fn encode_body(body: &SearchBody) -> Result<Vec<u8>, ProviderError> {
    serde_json::to_vec(body).map_err(|error| ProviderError::Malformed {
        provider: PROVIDER_NAME,
        detail: format!("could not encode the trade2 search body: {error}"),
    })
}

fn is_html(response: &Response) -> bool {
    response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|content_type| content_type.to_ascii_lowercase().contains("text/html"))
}

fn body_looks_html(body: &[u8]) -> bool {
    let prefix = String::from_utf8_lossy(&body[..body.len().min(512)]).to_ascii_lowercase();
    let trimmed = prefix.trim_start();
    trimmed.starts_with('<') || trimmed.contains("<html") || trimmed.contains("cloudflare")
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

fn retry_after(response: &Response) -> Option<u64> {
    response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize};
    use std::time::Duration;

    use crate::FakeClock;
    use crate::model::{Game, PriceData};
    use crate::providers::PriceProvider;
    use crate::providers::poeninja::PoeNinjaProvider;
    use crate::store::Store;
    use crate::sync::{apply_prices, apply_threshold, write_snapshot};
    use tempfile::TempDir;
    use wiremock::matchers::{body_string, header, method, path, query_param};
    use wiremock::{Mock, MockServer, Request, ResponseTemplate};

    const LEAGUES_FIXTURE: &str = include_str!("../../tests/fixtures/trade2/leagues.json");
    const SEARCH_FIXTURE: &str = include_str!("../../tests/fixtures/trade2/search.json");
    const FETCH_FIXTURE: &str = include_str!("../../tests/fixtures/trade2/fetch.json");
    const SEARCH_LIMIT: &str = "5:10:60,15:60:300,30:300:1800,600:21600:3600";
    const FETCH_LIMIT: &str = "12:4:10,16:12:300,50:300:300,1000:21600:1800";
    const FETCH_STATE: &str = "1:4:0,1:12:0,2:300:0,20:21600:0";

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

        fn mount(&self, mock: Mock) {
            let server = &self.server;
            self.runtime.block_on(async {
                mock.mount(server).await;
            });
        }

        fn mount_search(&self, response: ResponseTemplate) {
            self.mount(
                Mock::given(method("POST"))
                    .and(path("/api/trade2/search/poe2/Standard"))
                    .respond_with(response),
            );
        }

        fn requests(&self) -> Vec<wiremock::Request> {
            self.runtime
                .block_on(self.server.received_requests())
                .unwrap_or_default()
        }
    }

    fn client(uri: &str) -> PublicClient {
        PublicClient::new(
            PublicConfig::default()
                .with_base_url(uri)
                .with_timeout(Duration::from_secs(2)),
        )
        .unwrap()
    }

    fn search_response(status: u16, body: &'static str) -> ResponseTemplate {
        ResponseTemplate::new(status).set_body_raw(body, "application/json")
    }

    fn minimal_fetch_body(listing_id: &str) -> String {
        format!(
            r#"{{"result":[{{"id":"{listing_id}","listing":{{"stash":{{"name":"Currency"}},"price":{{"type":"~price","amount":1,"currency":"mirror"}},"account":{{"name":"Example#1234"}}}},"item":{{"typeLine":"Divine Orb","baseType":"Divine Orb","stackSize":2}}}}]}}"#
        )
    }

    fn rate_headers(response: ResponseTemplate, limit: &str, state: &str) -> ResponseTemplate {
        response
            .insert_header("x-rate-limit-rules", "Ip")
            .insert_header("x-rate-limit-ip", limit.to_owned())
            .insert_header("x-rate-limit-ip-state", state.to_owned())
    }

    #[test]
    fn leagues_search_and_fetch_flow_uses_the_recorded_contract() {
        let server = Server::start();
        server.mount(
            Mock::given(method("GET"))
                .and(path("/api/trade2/data/leagues"))
                .respond_with(ResponseTemplate::new(200).set_body_string(LEAGUES_FIXTURE)),
        );
        let expected_body =
            serde_json::to_string(&trade2::search_body("Name#1234", &Marker::mirror())).unwrap();
        server.mount(
            Mock::given(method("POST"))
                .and(path("/api/trade2/search/poe2/Conquerors%20of%20Wraeclast"))
                .and(header("user-agent", USER_AGENT))
                .and(header("content-type", "application/json"))
                .and(body_string(expected_body))
                .respond_with(ResponseTemplate::new(200).set_body_string(SEARCH_FIXTURE)),
        );
        server.mount(
            Mock::given(method("GET"))
                .and(path(
                    "/api/trade2/fetch/listing-1,listing-2,listing-3,listing-gone",
                ))
                .and(query_param("query", "synthetic-query-id"))
                .respond_with(ResponseTemplate::new(200).set_body_string(FETCH_FIXTURE)),
        );

        let client = client(&server.uri);
        let leagues = client.leagues().expect("leagues");
        assert_eq!(leagues.len(), 4);
        assert_eq!(leagues[0].id, "Synthetic League");

        let search = client
            .search("Conquerors of Wraeclast", "Name#1234", &Marker::mirror())
            .expect("search");
        assert_eq!(search.id, "synthetic-query-id");
        assert_eq!(search.total, 4);
        assert_eq!(search.result.len(), 4);

        let fetched = client.fetch(&search.id, &search.result).expect("fetch");
        assert_eq!(fetched.entries.len(), 3);
        assert_eq!(fetched.vanished, 1);
        assert_eq!(fetched.entries[0].display_name(), "Divine Orb");
        assert_eq!(fetched.entries[0].tab_name(), "Currency");

        let requests = server.requests();
        assert_eq!(requests.len(), 3);
        assert_eq!(
            requests[1].url.path(),
            "/api/trade2/search/poe2/Conquerors%20of%20Wraeclast"
        );
    }

    #[test]
    fn fetch_splits_more_than_ten_ids_and_sends_the_query_parameter() {
        let server = Server::start();
        let ids: Vec<String> = (1..=12).map(|index| format!("id-{index}")).collect();
        let first = format!("/api/trade2/fetch/{}", ids[..10].join(","));
        let second = format!("/api/trade2/fetch/{}", ids[10..].join(","));
        server.mount(
            Mock::given(method("GET"))
                .and(path(first))
                .and(query_param("query", "query-1"))
                .respond_with(
                    ResponseTemplate::new(200).set_body_string(minimal_fetch_body("listing-a")),
                ),
        );
        server.mount(
            Mock::given(method("GET"))
                .and(path(second))
                .and(query_param("query", "query-1"))
                .respond_with(
                    ResponseTemplate::new(200).set_body_string(minimal_fetch_body("listing-b")),
                ),
        );

        let client = client(&server.uri);
        let fetched = client.fetch("query-1", &ids).expect("fetch");
        assert_eq!(fetched.entries.len(), 2);
        assert_eq!(fetched.vanished, 0);

        let requests = server.requests();
        assert_eq!(requests.len(), 2, "12 ids are two fetch requests");
        let first_ids = requests[0]
            .url
            .path()
            .trim_start_matches("/api/trade2/fetch/")
            .split(',')
            .count();
        let second_ids = requests[1]
            .url
            .path()
            .trim_start_matches("/api/trade2/fetch/")
            .split(',')
            .count();
        assert_eq!((first_ids, second_ids), (10, 2));
        for request in &requests {
            let query = request
                .url
                .query_pairs()
                .find(|(key, _)| key == "query")
                .map(|(_, value)| value.into_owned());
            assert_eq!(query.as_deref(), Some("query-1"));
        }
    }

    #[test]
    fn http_status_failures_are_typed_and_never_retried() {
        let cases: [(u16, ProviderError, usize); 5] = [
            (
                401,
                ProviderError::Forbidden {
                    provider: PROVIDER_NAME,
                    detail: "the public trade2 API refused the request (HTTP 401)".to_owned(),
                },
                1,
            ),
            (
                403,
                ProviderError::Forbidden {
                    provider: PROVIDER_NAME,
                    detail: "the public trade2 API refused the request (HTTP 403)".to_owned(),
                },
                1,
            ),
            (
                429,
                ProviderError::RateLimited {
                    provider: PROVIDER_NAME,
                    retry_after_secs: 17,
                },
                1,
            ),
            (
                500,
                ProviderError::Server {
                    provider: PROVIDER_NAME,
                    status: 500,
                },
                1,
            ),
            (
                503,
                ProviderError::Server {
                    provider: PROVIDER_NAME,
                    status: 503,
                },
                1,
            ),
        ];
        for (status, expected, expected_requests) in cases {
            let server = Server::start();
            let mut response = search_response(status, r#"{"error":{"message":"nope"}}"#);
            if status == 429 {
                response = response.insert_header("retry-after", "17");
            }
            server.mount_search(response);
            let client = client(&server.uri);
            let error = client
                .search("Standard", "Name#1234", &Marker::mirror())
                .expect_err("status must fail");
            assert_eq!(error, expected, "HTTP {status}");
            assert_eq!(
                server.requests().len(),
                expected_requests,
                "HTTP {status} is not retried"
            );
        }
    }

    #[test]
    fn a_403_html_block_page_is_unavailable_not_malformed_or_leaked() {
        let server = Server::start();
        server.mount_search(ResponseTemplate::new(403).set_body_raw(
            "<html><title>Just a moment...</title><body>Cloudflare</body></html>",
            "text/html; charset=UTF-8",
        ));
        let client = client(&server.uri);
        match client.search("Standard", "Name#1234", &Marker::mirror()) {
            Err(ProviderError::Unavailable { provider, detail }) => {
                assert_eq!(provider, PROVIDER_NAME);
                assert!(detail.contains("HTTP 403"), "{detail}");
                assert!(!detail.contains("<html>"), "{detail}");
            }
            other => panic!("expected Unavailable, got {other:?}"),
        }
        assert_eq!(server.requests().len(), 1, "no retry on a 403 block page");
    }

    #[test]
    fn a_403_html_body_without_a_html_content_type_is_still_typed_unavailable() {
        let server = Server::start();
        server.mount_search(
            ResponseTemplate::new(403)
                .set_body_string("<!DOCTYPE html><html><body>Just a moment...</body></html>"),
        );
        let client = client(&server.uri);
        assert!(matches!(
            client.search("Standard", "Name#1234", &Marker::mirror()),
            Err(ProviderError::Unavailable { .. })
        ));
    }

    #[test]
    fn redirects_are_not_followed() {
        let server = Server::start();
        server.mount_search(
            ResponseTemplate::new(302).insert_header("location", "http://127.0.0.1:9/elsewhere"),
        );
        let client = client(&server.uri);
        match client.search("Standard", "Name#1234", &Marker::mirror()) {
            Err(ProviderError::Unavailable { provider, detail }) => {
                assert_eq!(provider, PROVIDER_NAME);
                assert!(detail.contains("HTTP 302"), "{detail}");
            }
            other => panic!("expected Unavailable for a redirect, got {other:?}"),
        }
        assert_eq!(server.requests().len(), 1);
    }

    #[test]
    fn a_429_without_retry_after_uses_the_reported_restriction() {
        let server = Server::start();
        let response = rate_headers(
            search_response(429, r#"{"error":{"message":"rate limited"}}"#),
            SEARCH_LIMIT,
            "5:10:7,2:60:0,5:300:0,15:21600:0",
        );
        server.mount_search(response);
        let client = client(&server.uri);
        match client.search("Standard", "Name#1234", &Marker::mirror()) {
            Err(ProviderError::RateLimited {
                retry_after_secs, ..
            }) => assert!(
                (6..=7).contains(&retry_after_secs),
                "expected the 7 s active restriction, got {retry_after_secs}"
            ),
            other => panic!("expected RateLimited, got {other:?}"),
        }
    }

    #[test]
    fn a_429_retry_after_is_returned_and_penalises_the_limiter() {
        let server = Server::start();
        server.mount_search(
            search_response(429, r#"{"error":{"message":"slow down"}}"#)
                .insert_header("retry-after", "17"),
        );
        let client = client(&server.uri);
        match client.search("Standard", "Name#1234", &Marker::mirror()) {
            Err(ProviderError::RateLimited {
                retry_after_secs, ..
            }) => assert_eq!(retry_after_secs, 17),
            other => panic!("expected RateLimited, got {other:?}"),
        }
        let wait = client.search_limiter.lock().unwrap().wait(Instant::now());
        assert!(
            wait >= Duration::from_secs(15) && wait <= Duration::from_secs(17),
            "unexpected limiter penalty {wait:?}"
        );
        assert_eq!(server.requests().len(), 1);
    }

    #[test]
    fn a_slow_response_maps_to_timeout() {
        let server = Server::start();
        server.mount_search(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_secs(2))
                .set_body_string(SEARCH_FIXTURE),
        );
        let client = PublicClient::new(
            PublicConfig::default()
                .with_base_url(&server.uri)
                .with_timeout(Duration::from_millis(150)),
        )
        .unwrap();
        let started = Instant::now();
        let error = client
            .search("Standard", "Name#1234", &Marker::mirror())
            .expect_err("slow response must time out");
        assert_eq!(
            error,
            ProviderError::Timeout {
                provider: PROVIDER_NAME
            }
        );
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn malformed_json_is_a_typed_malformed_error() {
        let server = Server::start();
        server.mount_search(search_response(200, "not json"));
        let client = client(&server.uri);
        match client.search("Standard", "Name#1234", &Marker::mirror()) {
            Err(ProviderError::Malformed { provider, detail }) => {
                assert_eq!(provider, PROVIDER_NAME);
                assert!(detail.contains("malformed"), "{detail}");
            }
            other => panic!("expected Malformed, got {other:?}"),
        }
    }

    #[test]
    fn empty_search_and_fetch_results_are_valid_empty_values() {
        let server = Server::start();
        server.mount_search(search_response(
            200,
            r#"{"id":"empty-query","complexity":0,"result":[],"total":0}"#,
        ));
        server.mount(
            Mock::given(method("GET"))
                .and(path("/api/trade2/fetch/listing-1"))
                .and(query_param("query", "empty-query"))
                .respond_with(ResponseTemplate::new(200).set_body_string(r#"{"result":[]}"#)),
        );
        let client = client(&server.uri);
        let search = client
            .search("Standard", "Name#1234", &Marker::mirror())
            .expect("empty search is valid");
        assert!(search.result.is_empty());
        assert_eq!(search.total, 0);
        let fetched = client
            .fetch("empty-query", &["listing-1".to_owned()])
            .expect("empty fetch result is valid");
        assert!(fetched.entries.is_empty());
        assert_eq!(fetched.vanished, 0);
    }

    #[test]
    fn a_cancelled_client_does_not_send_a_request() {
        let server = Server::start();
        let cancel = Arc::new(AtomicBool::new(true));
        let client = PublicClient::new(
            PublicConfig::default()
                .with_base_url(&server.uri)
                .with_cancel(Some(cancel)),
        )
        .unwrap();
        assert_eq!(
            client
                .search("Standard", "Name#1234", &Marker::mirror())
                .unwrap_err(),
            ProviderError::Cancelled {
                provider: PROVIDER_NAME
            }
        );
        assert!(server.requests().is_empty());
    }

    #[test]
    fn cancellation_interrupts_a_rate_limit_wait_promptly() {
        let server = Server::start();
        let response = rate_headers(
            search_response(200, SEARCH_FIXTURE),
            SEARCH_LIMIT,
            "5:10:60,2:60:0,5:300:0,15:21600:0",
        );
        server.mount_search(response);
        let cancel = Arc::new(AtomicBool::new(false));
        let client = PublicClient::new(
            PublicConfig::default()
                .with_base_url(&server.uri)
                .with_timeout(Duration::from_secs(2))
                .with_cancel(Some(cancel.clone())),
        )
        .unwrap();
        client
            .search("Standard", "Name#1234", &Marker::mirror())
            .expect("first search");

        let flag = cancel.clone();
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            flag.store(true, Ordering::SeqCst);
        });
        let started = Instant::now();
        let error = client
            .search("Standard", "Name#1234", &Marker::mirror())
            .expect_err("the wait is cancelled");
        canceller.join().unwrap();
        assert_eq!(
            error,
            ProviderError::Cancelled {
                provider: PROVIDER_NAME
            }
        );
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "cancellation took {:?}",
            started.elapsed()
        );
        assert_eq!(
            server.requests().len(),
            1,
            "the cancelled request was never sent"
        );
    }

    #[test]
    fn search_and_fetch_use_separate_rate_limiters() {
        let server = Server::start();
        let search = rate_headers(
            search_response(200, SEARCH_FIXTURE),
            SEARCH_LIMIT,
            "5:10:2,2:60:0,5:300:0,15:21600:0",
        );
        server.mount_search(search);
        let fetch = rate_headers(
            ResponseTemplate::new(200).set_body_string(FETCH_FIXTURE),
            FETCH_LIMIT,
            FETCH_STATE,
        );
        server.mount(
            Mock::given(method("GET"))
                .and(path(
                    "/api/trade2/fetch/listing-1,listing-2,listing-3,listing-gone",
                ))
                .respond_with(fetch),
        );
        let client = client(&server.uri);
        let search = client
            .search("Standard", "Name#1234", &Marker::mirror())
            .expect("search");
        let started = Instant::now();
        let fetched = client.fetch(&search.id, &search.result).expect("fetch");
        assert_eq!(fetched.entries.len(), 3);
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "a search penalty must not delay a fetch: {:?}",
            started.elapsed()
        );
        assert_eq!(client.search_limiter.lock().unwrap().windows().len(), 4);
        assert_eq!(client.fetch_limiter.lock().unwrap().windows().len(), 4);
        assert_eq!(client.search_rate_limits().len(), 4);
        assert_eq!(client.fetch_rate_limits().len(), 4);
        let now = Instant::now();
        assert!(
            client.search_limiter.lock().unwrap().wait(now) >= Duration::from_secs(1),
            "the search penalty remains on the search limiter"
        );
        assert!(
            client.fetch_limiter.lock().unwrap().wait(now).is_zero(),
            "the fetch limiter has no penalty from search"
        );
    }

    #[test]
    fn a_spent_window_paces_the_next_request() {
        let server = Server::start();
        let response = rate_headers(search_response(200, SEARCH_FIXTURE), "1:1:10", "1:1:0");
        server.mount_search(response);
        let client = client(&server.uri);
        client
            .search("Standard", "Name#1234", &Marker::mirror())
            .expect("first search");
        let started = Instant::now();
        client
            .search("Standard", "Name#1234", &Marker::mirror())
            .expect("second search after waiting");
        let elapsed = started.elapsed();
        assert!(
            elapsed >= Duration::from_millis(800) && elapsed < Duration::from_secs(4),
            "expected a ~1 s wait for the spent window, got {elapsed:?}"
        );
    }

    const NOW: i64 = 1_800_000_000_000;

    #[derive(Clone)]
    struct FakeListing {
        id: String,
        tab: String,
        account: String,
        marker_amount: f64,
        marker_currency: String,
        item_name: String,
        type_line: String,
        base_type: String,
        stack_size: Option<u64>,
        icon: Option<String>,
        rarity: Option<String>,
        frame_type: Option<u32>,
        corrupted: bool,
        ilvl: u64,
        quality: u64,
    }

    impl FakeListing {
        fn new(id: impl Into<String>, tab: &str, type_line: &str) -> Self {
            let id = id.into();
            Self {
                icon: Some(format!("https://web.poecdn.com/{id}.png")),
                id,
                tab: tab.to_owned(),
                account: "Tester#0001".to_owned(),
                marker_amount: 1.0,
                marker_currency: "mirror".to_owned(),
                item_name: String::new(),
                type_line: type_line.to_owned(),
                base_type: type_line.to_owned(),
                stack_size: Some(1),
                rarity: Some("normal".to_owned()),
                frame_type: Some(5),
                corrupted: false,
                ilvl: 1,
                quality: 0,
            }
        }

        fn quantity(mut self, quantity: u64) -> Self {
            self.stack_size = Some(quantity);
            self
        }

        fn entry(&self) -> FetchEntry {
            FetchEntry {
                id: self.id.clone(),
                listing: trade2::Listing {
                    stash: trade2::StashLocation {
                        name: self.tab.clone(),
                        x: 0,
                        y: 0,
                    },
                    price: trade2::Price {
                        price_type: "~price".to_owned(),
                        amount: self.marker_amount,
                        currency: self.marker_currency.clone(),
                    },
                    account: trade2::Account {
                        name: self.account.clone(),
                        online: Some(serde_json::Value::Bool(false)),
                    },
                },
                item: trade2::Item {
                    realm: "poe2".to_owned(),
                    name: self.item_name.clone(),
                    type_line: self.type_line.clone(),
                    base_type: self.base_type.clone(),
                    rarity: self.rarity.clone(),
                    stack_size: self.stack_size,
                    max_stack_size: None,
                    icon: self.icon.clone(),
                    frame_type: self.frame_type,
                    corrupted: None,
                    extended: None,
                },
            }
        }

        fn matches(&self, facets: &SearchFacets) -> bool {
            if let Some(rarity) = &facets.rarity
                && self.rarity.as_deref() != Some(rarity.as_str())
            {
                return false;
            }
            if let Some(range) = facets.item_level
                && !range.contains(self.ilvl)
            {
                return false;
            }
            if let Some(range) = facets.quality
                && !range.contains(self.quality)
            {
                return false;
            }
            if let Some(range) = facets.stack_size
                && !range.contains(self.stack_size.unwrap_or(1))
            {
                return false;
            }
            if let Some(corrupted) = facets.corrupted
                && self.corrupted != corrupted
            {
                return false;
            }
            true
        }

        fn matches_marker(&self, marker: &Marker) -> bool {
            self.marker_currency == marker.currency
                && (self.marker_amount - marker.amount).abs() <= 1e-9 * marker.amount.abs().max(1.0)
        }
    }

    struct FakeSource {
        listings: Vec<FakeListing>,
        leagues: Vec<LeagueEntry>,
        searches: Mutex<Vec<SearchFacets>>,
        search_markers: Mutex<Vec<Marker>>,
        searched_leagues: Mutex<Vec<String>>,
        league_calls: AtomicUsize,
        fetches: Mutex<Vec<(String, Vec<String>)>>,
        counter: AtomicUsize,
        cancel_after: Option<(usize, Arc<AtomicBool>)>,
        duplicate_fetch: bool,
        duplicate_search_result: bool,
        vanished_per_fetch: usize,
        honour_marker_filter: bool,
        fail_search_marker: Option<Marker>,
    }

    impl FakeSource {
        fn new(listings: Vec<FakeListing>) -> Self {
            Self {
                listings,
                leagues: Vec::new(),
                searches: Mutex::new(Vec::new()),
                search_markers: Mutex::new(Vec::new()),
                searched_leagues: Mutex::new(Vec::new()),
                league_calls: AtomicUsize::new(0),
                fetches: Mutex::new(Vec::new()),
                counter: AtomicUsize::new(0),
                cancel_after: None,
                duplicate_fetch: false,
                duplicate_search_result: false,
                vanished_per_fetch: 0,
                honour_marker_filter: false,
                fail_search_marker: None,
            }
        }
    }

    impl PublicListingSource for FakeSource {
        fn search(
            &self,
            league: &str,
            _account: &str,
            marker: &Marker,
            facets: &SearchFacets,
        ) -> Result<SearchResult, ProviderError> {
            self.searched_leagues
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(league.to_owned());
            self.search_markers
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(marker.clone());
            if self.fail_search_marker.as_ref() == Some(marker) {
                return Err(ProviderError::RateLimited {
                    provider: PROVIDER_NAME,
                    retry_after_secs: 60,
                });
            }
            let number = self.counter.fetch_add(1, Ordering::SeqCst) + 1;
            if let Some((at, flag)) = &self.cancel_after
                && number >= *at
            {
                flag.store(true, Ordering::SeqCst);
            }
            self.searches
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(facets.clone());
            let matching: Vec<&FakeListing> = self
                .listings
                .iter()
                .filter(|listing| {
                    listing.matches(facets)
                        && (!self.honour_marker_filter || listing.matches_marker(marker))
                })
                .collect();
            let total = matching.len() as u64;
            let mut result: Vec<String> = matching
                .iter()
                .take(trade2::MAX_SEARCH_RESULTS)
                .map(|listing| listing.id.clone())
                .collect();
            if self.duplicate_search_result
                && let Some(first) = result.first().cloned()
            {
                result.push(first);
            }
            Ok(SearchResult {
                id: format!("query-{number}"),
                complexity: Some(0),
                result,
                total,
            })
        }

        fn fetch(&self, query_id: &str, ids: &[String]) -> Result<ParsedFetch, ProviderError> {
            self.fetches
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push((query_id.to_owned(), ids.to_vec()));
            let mut entries: Vec<FetchEntry> = ids
                .iter()
                .filter_map(|id| {
                    self.listings
                        .iter()
                        .find(|listing| &listing.id == id)
                        .map(FakeListing::entry)
                })
                .collect();
            if self.duplicate_fetch
                && let Some(first) = entries.first().cloned()
            {
                entries.push(first);
            }
            Ok(ParsedFetch {
                entries,
                vanished: self.vanished_per_fetch,
            })
        }

        fn leagues(&self) -> Result<Vec<LeagueEntry>, ProviderError> {
            self.league_calls.fetch_add(1, Ordering::SeqCst);
            if self.leagues.is_empty() {
                Err(ProviderError::Unavailable {
                    provider: PROVIDER_NAME,
                    detail: "no fake leagues".to_owned(),
                })
            } else {
                Ok(self.leagues.clone())
            }
        }
    }

    fn public_provider(source: Arc<FakeSource>, max_searches: usize) -> PublicProvider {
        PublicProvider::with_source(
            PublicConfig::default()
                .with_account("Tester#0001")
                .with_marker(Marker::mirror())
                .with_max_searches(max_searches),
            source,
        )
    }

    fn load_request() -> LoadRequest {
        LoadRequest {
            game: Game::Poe2,
            league: Some("Synthetic League".to_owned()),
            seed: 1,
            tabs: None,
        }
    }

    fn bulk_listings() -> Vec<FakeListing> {
        (0..250u64)
            .map(|index| {
                let (rarity, corrupted) = if index < 60 {
                    ("normal", false)
                } else if index < 100 {
                    ("magic", false)
                } else if index < 160 {
                    ("rare", true)
                } else if index < 210 {
                    ("rare", false)
                } else {
                    ("unique", false)
                };
                let type_line = format!("Item {index}");
                let mut listing = FakeListing::new(format!("listing-{index}"), "Bulk", &type_line);
                listing.rarity = Some(rarity.to_owned());
                listing.corrupted = corrupted;
                listing
            })
            .collect()
    }

    #[test]
    fn public_scan_aggregates_tabs_stacks_names_icons_and_filters() {
        let mut divine_first = FakeListing::new("listing-1", "Currency", "Divine Orb").quantity(3);
        divine_first.icon = Some("https://web.poecdn.com/divine-first.png".to_owned());
        let mut divine_second = FakeListing::new("listing-2", "Currency", "Divine Orb").quantity(2);
        divine_second.icon = Some("https://web.poecdn.com/divine-second.png".to_owned());

        let mut winter = FakeListing::new("listing-3", "", "Warden Bow");
        winter.item_name = "Winter's Bite".to_owned();
        winter.type_line = "Warden Bow".to_owned();
        winter.base_type = "Bow".to_owned();
        winter.stack_size = None;
        winter.icon = Some("https://web.poecdn.com/winter.png".to_owned());
        winter.frame_type = Some(3);
        winter.rarity = Some("unique".to_owned());

        let mut base_type_only = FakeListing::new("listing-4", "Dump", "ignored");
        base_type_only.type_line = String::new();
        base_type_only.base_type = "Chaos Orb".to_owned();
        base_type_only.icon = None;

        let mut wrong_account =
            FakeListing::new("listing-wrong-account", "Currency", "Divine Orb").quantity(100);
        wrong_account.account = "Someone#9999".to_owned();

        let mut wrong_marker =
            FakeListing::new("listing-wrong-marker", "Currency", "Divine Orb").quantity(50);
        wrong_marker.marker_amount = 2.0;

        let mut source = FakeSource::new(vec![
            divine_first,
            divine_second,
            winter,
            base_type_only,
            wrong_account,
            wrong_marker,
        ]);
        source.duplicate_fetch = true;
        source.vanished_per_fetch = 1;
        let source = Arc::new(source);
        let provider = public_provider(source.clone(), 16);
        let data = provider
            .load_stash(&load_request(), &FakeClock::new(NOW))
            .expect("complete public scan");

        assert_eq!(data.league.as_deref(), Some("Synthetic League"));
        assert_eq!((data.synced_at, data.read_at), (NOW, NOW));
        assert_eq!(data.items.len(), 3);
        assert_eq!(data.items[0].name, "Divine Orb");
        assert_eq!(data.items[0].tab, "Currency");
        assert_eq!(data.items[0].quantity, 5, "3 + 2 stacks summed once");
        assert_eq!(data.items[0].category, "Currency");
        assert_eq!(
            data.items[0].icon_url.as_deref(),
            Some("https://web.poecdn.com/divine-first.png")
        );
        assert_eq!(
            data.items[1].name, "Chaos Orb",
            "baseType is the last fallback"
        );
        assert_eq!(data.items[1].tab, "Dump");
        assert_eq!(data.items[1].quantity, 1);
        assert_eq!(data.items[1].icon_url, None);
        assert_eq!(data.items[2].name, "Winter's Bite", "item.name wins");
        assert_eq!(data.items[2].tab, "Unnamed Tab");
        assert_eq!(data.items[2].quantity, 1, "missing stackSize is one");
        assert_eq!(data.items[2].category, "Unique Items");
        assert_eq!(
            data.items[2].icon_url.as_deref(),
            Some("https://web.poecdn.com/winter.png")
        );

        assert_eq!(
            data.tabs
                .iter()
                .map(|tab| tab.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Currency", "Dump", "Unnamed Tab"]
        );
        assert!(data.tabs.iter().all(|tab| {
            tab.colour
                .as_deref()
                .is_some_and(|colour| colour == default_tab_colour(&tab.name))
        }));
        assert_eq!(
            default_tab_colour("Currency"),
            default_tab_colour("Currency"),
            "the default colour is deterministic per tab name"
        );
        assert_eq!(data.tabs[0].item_count, 1);
        assert_eq!(data.tabs[2].id, "unnamed tab");

        let warning = provider.warning().expect("warnings");
        assert!(warning.contains("1 vanished listing(s)"), "{warning}");
        assert!(
            warning.contains("2 listing(s) with a different account or marker were ignored"),
            "{warning}"
        );
        let fetches = source.fetches.lock().unwrap();
        assert_eq!(fetches.len(), 1);
        assert_eq!(fetches[0].1.len(), 6, "each unique search id fetched once");
    }

    fn marked_listing(
        id: impl Into<String>,
        tab: &str,
        name: &str,
        marker: &Marker,
    ) -> FakeListing {
        let mut listing = FakeListing::new(id, tab, name).quantity(2);
        listing.marker_amount = marker.amount;
        listing.marker_currency = marker.currency.clone();
        listing.rarity = None;
        listing
    }

    #[test]
    fn multiple_markers_scan_in_priority_order_and_keep_marker_tab_order() {
        let one = Marker::mirror().with_label("Currency");
        let two = Marker::new(2.0, "mirror").with_label("Essence");
        let three = Marker::new(3.0, "mirror").with_label("Ritual");
        let four = Marker::new(4.0, "mirror").with_label("Delirium");
        let mut source = FakeSource::new(vec![
            marked_listing("c1", "Raw 1", "Divine Orb", &one),
            marked_listing("c2", "Raw 1", "Chaos Orb", &one),
            marked_listing("e1", "Raw 2", "Essence of X", &two),
            marked_listing("e2", "Raw 2", "Essence of Y", &two),
            marked_listing("r1", "Raw 3", "Ritual Item", &three),
            marked_listing("d1", "Raw 4", "Delirium Item", &four),
        ]);
        source.honour_marker_filter = true;
        let source = Arc::new(source);
        let provider = PublicProvider::with_source(
            PublicConfig::default()
                .with_account("Tester#0001")
                .with_markers(vec![one.clone(), two.clone(), three.clone(), four.clone()])
                .with_max_searches(20),
            source.clone(),
        );
        let data = provider
            .load_stash(&load_request(), &FakeClock::new(NOW))
            .expect("multi-marker scan");
        assert_eq!(
            data.tabs
                .iter()
                .map(|tab| tab.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Currency", "Essence", "Ritual", "Delirium"]
        );
        assert!(data.items.iter().all(|item| {
            matches!(
                item.tab.as_str(),
                "Currency" | "Essence" | "Ritual" | "Delirium"
            )
        }));
        assert_eq!(data.items.len(), 6);
        assert_eq!(
            *source.search_markers.lock().unwrap(),
            vec![one, two, three, four]
        );
        assert_eq!(
            source.searches.lock().unwrap().len(),
            4,
            "one root search each"
        );
        let fetches = source.fetches.lock().unwrap();
        let fetched: HashSet<String> = fetches
            .iter()
            .flat_map(|(_, ids)| ids.iter().cloned())
            .collect();
        assert_eq!(fetched.len(), 6);
    }

    #[test]
    fn empty_marker_is_skipped_with_a_warning_while_other_markers_load() {
        let one = Marker::mirror();
        let two = Marker::new(2.0, "mirror");
        let three = Marker::new(3.0, "mirror");
        let mut source = FakeSource::new(vec![
            marked_listing("c1", "Currency", "Divine Orb", &one),
            marked_listing("d1", "Delirium", "Delirium Item", &three),
        ]);
        source.honour_marker_filter = true;
        let source = Arc::new(source);
        let provider = PublicProvider::with_source(
            PublicConfig::default()
                .with_account("Tester#0001")
                .with_markers(vec![one.clone(), two, three.clone()])
                .with_max_searches(20),
            source.clone(),
        );
        let data = provider
            .load_stash(&load_request(), &FakeClock::new(NOW))
            .expect("partial empty marker scan");
        assert_eq!(
            data.tabs
                .iter()
                .map(|tab| tab.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Currency", "Delirium"]
        );
        let warning = provider.warning().expect("warning");
        assert!(
            warning.contains("no public listings for marker 2:mirror"),
            "{warning}"
        );
        assert_eq!(
            *source.search_markers.lock().unwrap(),
            vec![one, Marker::new(2.0, "mirror"), three]
        );
    }

    #[test]
    fn later_marker_failure_aborts_the_whole_scan() {
        let one = Marker::mirror();
        let two = Marker::new(2.0, "mirror");
        let mut source = FakeSource::new(vec![
            marked_listing("c1", "Currency", "Divine Orb", &one),
            marked_listing("e1", "Essence", "Essence of X", &two),
        ]);
        source.honour_marker_filter = true;
        source.fail_search_marker = Some(two.clone());
        let source = Arc::new(source);
        let provider = PublicProvider::with_source(
            PublicConfig::default()
                .with_account("Tester#0001")
                .with_markers(vec![one, two])
                .with_max_searches(20),
            source.clone(),
        );
        assert_eq!(
            provider
                .load_stash(&load_request(), &FakeClock::new(NOW))
                .expect_err("later marker fails"),
            ProviderError::RateLimited {
                provider: PROVIDER_NAME,
                retry_after_secs: 60
            }
        );
        assert_eq!(
            source.fetches.lock().unwrap().len(),
            1,
            "the first marker was fetched before the second failed"
        );
    }

    #[test]
    fn all_empty_markers_are_an_actionable_error_naming_the_list() {
        let source = Arc::new(FakeSource::new(Vec::new()));
        let provider = PublicProvider::with_source(
            PublicConfig::default()
                .with_account("Tester#0001")
                .with_markers(vec![Marker::mirror(), Marker::new(2.0, "mirror")])
                .with_max_searches(8),
            source.clone(),
        );
        match provider.load_stash(&load_request(), &FakeClock::new(NOW)) {
            Err(ProviderError::Unavailable { detail, .. }) => {
                assert!(detail.contains("no public listings found"), "{detail}");
                assert!(detail.contains("markers 1:mirror, 2:mirror"), "{detail}");
                assert!(detail.contains("Synthetic League"), "{detail}");
                assert!(detail.contains("make the marker tabs public"), "{detail}");
            }
            other => panic!("expected actionable Unavailable, got {other:?}"),
        }
        assert_eq!(source.searches.lock().unwrap().len(), 2);
        assert!(source.fetches.lock().unwrap().is_empty());
    }

    #[test]
    fn duplicate_listing_ids_are_counted_once() {
        let listing = FakeListing::new("dup", "Currency", "Divine Orb").quantity(4);
        let mut source = FakeSource::new(vec![listing]);
        source.duplicate_search_result = true;
        source.duplicate_fetch = true;
        let source = Arc::new(source);
        let provider = public_provider(source.clone(), 8);
        let data = provider
            .load_stash(&load_request(), &FakeClock::new(NOW))
            .expect("scan");
        assert_eq!(data.items.len(), 1);
        assert_eq!(data.items[0].quantity, 4, "not doubled by duplicate ids");
        let fetches = source.fetches.lock().unwrap();
        assert_eq!(fetches.len(), 1);
        assert_eq!(fetches[0].1, vec!["dup".to_owned()]);
    }

    #[test]
    fn category_fallback_warning_and_price_mapping_cover_unknown_items() {
        let mut listing = FakeListing::new("cat-1", "Tab", "Mystery Token");
        listing.frame_type = None;
        listing.rarity = None;
        let source = Arc::new(FakeSource::new(vec![listing]));
        let provider = public_provider(source, 8);
        let mut data = provider
            .load_stash(&load_request(), &FakeClock::new(NOW))
            .expect("scan");
        assert_eq!(data.items[0].category, "");
        assert!(
            provider
                .warning()
                .unwrap_or_default()
                .contains("1 item row(s) had no category metadata")
        );
        let mut prices = PriceData {
            chaos_per_divine: 10.0,
            prices: Default::default(),
            history: Default::default(),
            categories: Default::default(),
        };
        prices
            .categories
            .insert("mystery-token".to_owned(), "Essences".to_owned());
        apply_prices(&mut data, &prices);
        assert_eq!(data.items[0].category, "Essences");
    }

    #[test]
    fn two_hundred_fifty_listings_split_across_facets_are_all_fetched_once() {
        let source = Arc::new(FakeSource::new(bulk_listings()));
        let provider = public_provider(source.clone(), 20);
        let data = provider
            .load_stash(&load_request(), &FakeClock::new(NOW))
            .expect("complete scan");
        assert_eq!(data.items.len(), 250);
        let searches = source.searches.lock().unwrap();
        assert_eq!(
            searches.len(),
            9,
            "base + 1 stack-size early abort + 4 rarity + 1 child early abort + 2 corrupted"
        );
        assert!(searches.iter().any(|facets| {
            facets.rarity.as_deref() == Some("rare") && facets.corrupted == Some(true)
        }));
        drop(searches);
        let fetches = source.fetches.lock().unwrap();
        let ids: Vec<String> = fetches
            .iter()
            .flat_map(|(_, ids)| ids.iter().cloned())
            .collect();
        let unique: HashSet<String> = ids.iter().cloned().collect();
        assert_eq!(ids.len(), 250);
        assert_eq!(
            unique.len(),
            250,
            "every unique listing fetched exactly once"
        );
    }

    #[test]
    fn nested_item_level_split_recurses_until_every_leaf_fits() {
        let mut listings = Vec::new();
        for index in 0..150u64 {
            let type_line = format!("Low {index}");
            let mut listing = FakeListing::new(format!("low-{index}"), "Bulk", &type_line);
            listing.ilvl = 1 + index % 50;
            listings.push(listing);
        }
        for index in 0..100u64 {
            let type_line = format!("High {index}");
            let mut listing = FakeListing::new(format!("high-{index}"), "Bulk", &type_line);
            listing.ilvl = 51 + index % 50;
            listings.push(listing);
        }
        let source = Arc::new(FakeSource::new(listings));
        let provider = public_provider(source.clone(), 25);
        let data = provider
            .load_stash(&load_request(), &FakeClock::new(NOW))
            .expect("complete nested scan");
        assert_eq!(data.items.len(), 250);
        let searches = source.searches.lock().unwrap();
        assert_eq!(searches.len(), 13);
        assert!(
            searches
                .iter()
                .any(|facets| { facets.item_level == Some(IntRange { min: 0, max: 25 }) })
        );
        drop(searches);
        let fetches = source.fetches.lock().unwrap();
        let ids: HashSet<String> = fetches
            .iter()
            .flat_map(|(_, ids)| ids.iter().cloned())
            .collect();
        assert_eq!(ids.len(), 250);
    }

    #[test]
    fn stackable_items_without_rarity_split_by_stack_size_first() {
        // Live-like shape: 126 listings with no rarity and only stack-size variation.
        // 45×1, 57×2, 21×11, 3×101.
        let mut listings = Vec::new();
        for (index, (quantity, count)) in [(1u64, 45usize), (2, 57), (11, 21), (101, 3)]
            .into_iter()
            .enumerate()
        {
            for offset in 0..count {
                let id = format!("stack-{index}-{offset}");
                let type_line = format!("Stackable {index}-{offset}");
                let mut listing = FakeListing::new(id, "Currency", &type_line).quantity(quantity);
                listing.rarity = None;
                listings.push(listing);
            }
        }
        let source = Arc::new(FakeSource::new(listings));
        let provider = public_provider(source.clone(), 20);
        let data = provider
            .load_stash(&load_request(), &FakeClock::new(NOW))
            .expect("complete stackable scan");
        assert_eq!(data.items.len(), 126);
        let searches = source.searches.lock().unwrap();
        assert_eq!(
            searches.len(),
            6,
            "base + five stack-size bins, no rarity/corrupted/ilvl/quality probes"
        );
        assert!(
            searches
                .iter()
                .skip(1)
                .all(|facets| facets.stack_size.is_some()
                    && facets.rarity.is_none()
                    && facets.corrupted.is_none()
                    && facets.item_level.is_none()
                    && facets.quality.is_none()),
            "{searches:?}"
        );
        drop(searches);
        let fetches = source.fetches.lock().unwrap();
        let ids: Vec<String> = fetches
            .iter()
            .flat_map(|(_, ids)| ids.iter().cloned())
            .collect();
        let unique: HashSet<String> = ids.iter().cloned().collect();
        assert_eq!(ids.len(), 126);
        assert_eq!(unique.len(), 126);
    }

    #[test]
    fn exhausted_search_budget_is_typed_incomplete_and_fetches_nothing() {
        let source = Arc::new(FakeSource::new(bulk_listings()));
        let provider = public_provider(source.clone(), 6);
        let error = provider
            .load_stash(&load_request(), &FakeClock::new(NOW))
            .expect_err("budget must fail");
        match error {
            ProviderError::Unavailable { provider, detail } => {
                assert_eq!(provider, PROVIDER_NAME);
                assert!(detail.contains("public scan incomplete"), "{detail}");
                assert!(detail.contains("budget of 6"), "{detail}");
                assert!(detail.contains("100 of 250"), "{detail}");
            }
            other => panic!("expected incomplete Unavailable, got {other:?}"),
        }
        assert!(source.fetches.lock().unwrap().is_empty());
    }

    #[test]
    fn cancellation_mid_split_returns_cancelled_and_fetches_nothing() {
        let cancel = Arc::new(AtomicBool::new(false));
        let mut source = FakeSource::new(bulk_listings());
        source.cancel_after = Some((2, cancel.clone()));
        let source = Arc::new(source);
        let provider = PublicProvider::with_source(
            PublicConfig::default()
                .with_account("Tester#0001")
                .with_marker(Marker::mirror())
                .with_cancel(Some(cancel))
                .with_max_searches(20),
            source.clone(),
        );
        assert_eq!(
            provider
                .load_stash(&load_request(), &FakeClock::new(NOW))
                .expect_err("cancelled"),
            ProviderError::Cancelled {
                provider: PROVIDER_NAME
            }
        );
        assert!(source.fetches.lock().unwrap().is_empty());
    }

    #[test]
    fn empty_or_unconfigured_public_scans_are_actionable_errors() {
        let source = Arc::new(FakeSource::new(Vec::new()));
        let provider = public_provider(source.clone(), 8);
        match provider.load_stash(&load_request(), &FakeClock::new(NOW)) {
            Err(ProviderError::Unavailable { detail, .. }) => {
                assert!(detail.contains("no public listings found"), "{detail}");
                assert!(detail.contains("1:mirror"), "{detail}");
                assert!(detail.contains("Synthetic League"), "{detail}");
                assert!(detail.contains("make the marker tabs public"), "{detail}");
            }
            other => panic!("expected actionable Unavailable, got {other:?}"),
        }
        assert_eq!(source.searches.lock().unwrap().len(), 1);
        assert!(source.fetches.lock().unwrap().is_empty());

        let source = Arc::new(FakeSource::new(Vec::new()));
        let provider = PublicProvider::with_source(
            PublicConfig::default().with_max_searches(8),
            source.clone(),
        );
        match provider.load_stash(&load_request(), &FakeClock::new(NOW)) {
            Err(ProviderError::Unavailable { detail, .. }) => {
                assert!(
                    detail.contains("no public trade account is configured"),
                    "{detail}"
                );
            }
            other => panic!("expected missing-account Unavailable, got {other:?}"),
        }
        assert!(source.searches.lock().unwrap().is_empty());
    }

    fn public_config_for(uri: &str) -> PublicConfig {
        PublicConfig::default()
            .with_account("Example#1234")
            .with_marker(Marker::mirror())
            .with_base_url(uri)
            .with_timeout(Duration::from_secs(2))
            .with_max_searches(8)
    }

    const PROVIDER_FETCH_BODY: &str = r#"{
      "result": [
        {"id":"listing-1","listing":{"stash":{"name":"Currency"},"price":{"type":"~price","amount":1,"currency":"mirror"},"account":{"name":"Example#1234"}},
         "item":{"typeLine":"Divine Orb","baseType":"Divine Orb","stackSize":3,"icon":"https://web.poecdn.com/divine.png","frameType":5}},
        {"id":"listing-2","listing":{"stash":{"name":"Currency"},"price":{"type":"~price","amount":1,"currency":"mirror"},"account":{"name":"Example#1234"}},
         "item":{"typeLine":"Chaos Orb","baseType":"Chaos Orb","stackSize":617,"icon":"https://web.poecdn.com/chaos.png","frameType":5}},
        {"id":"listing-3","listing":{"stash":{"name":"Dump"},"price":{"type":"~price","amount":1,"currency":"mirror"},"account":{"name":"Example#1234"}},
         "item":{"typeLine":"Orb of Augmentation","baseType":"Orb of Augmentation","stackSize":12,"icon":"https://web.poecdn.com/aug.png","frameType":5}},
        {"id":"listing-4","listing":{"stash":{"name":"Dump"},"price":{"type":"~price","amount":1,"currency":"mirror"},"account":{"name":"Example#1234"}},
         "item":{"name":"Winter's Bite","typeLine":"Warden Bow","baseType":"Bow","icon":"https://web.poecdn.com/winter.png"}},
        null
      ]
    }"#;

    #[test]
    fn wiremock_end_to_end_scan_prices_threshold_and_vanished_warning() {
        let server = Server::start();
        server.mount(
            Mock::given(method("POST"))
                .and(path("/api/trade2/search/poe2/Synthetic%20League"))
                .respond_with(ResponseTemplate::new(200).set_body_raw(
                    r#"{"id":"synthetic-query-id","complexity":5,"result":["listing-1","listing-2","listing-3","listing-4","listing-5"],"total":5}"#,
                    "application/json",
                )),
        );
        server.mount(
            Mock::given(method("GET"))
                .and(path(
                    "/api/trade2/fetch/listing-1,listing-2,listing-3,listing-4,listing-5",
                ))
                .and(query_param("query", "synthetic-query-id"))
                .respond_with(
                    ResponseTemplate::new(200)
                        .set_body_raw(PROVIDER_FETCH_BODY, "application/json"),
                ),
        );
        let provider = PublicProvider::new(public_config_for(&server.uri)).expect("provider");
        let mut data = provider
            .load_stash(&load_request(), &FakeClock::new(NOW))
            .expect("public scan");
        assert_eq!(data.items.len(), 4);
        let winter = data
            .items
            .iter()
            .find(|item| item.name == "Winter's Bite")
            .expect("unique item");
        assert_eq!(winter.tab, "Dump");
        assert_eq!(winter.quantity, 1);
        assert_eq!(winter.category, "");
        assert_eq!(
            winter.icon_url.as_deref(),
            Some("https://web.poecdn.com/winter.png")
        );
        let warning = provider.warning().expect("warning");
        assert!(warning.contains("1 vanished listing(s)"), "{warning}");
        assert!(
            warning.contains("1 item row(s) had no category metadata"),
            "{warning}"
        );

        // poe.ninja mock: divine rate 10c, Chaos Orb 1c, Winter's Bite 20c in UniqueWeapons.
        let ninja = Server::start();
        ninja.mount(
            Mock::given(method("GET")).respond_with(|request: &Request| {
                let path = request.url.path();
                let query = request.url.query().unwrap_or("");
                let body = if path.contains("/exchange/current/overview")
                    && query.contains("type=Currency")
                {
                    r#"{
                      "core":{"primary":"divine","rates":{"chaos":10.0}},
                      "items":[
                        {"id":"divine","name":"Divine Orb","detailsId":"divine-orb","image":"/divine.png"},
                        {"id":"chaos","name":"Chaos Orb","detailsId":"chaos-orb","image":"/chaos.png"}
                      ],
                      "lines":[{"id":"divine","primaryValue":1.0},{"id":"chaos","primaryValue":0.1}]
                    }"#
                } else if path.contains("/stash/current/item/overview")
                    && query.contains("type=UniqueWeapons")
                {
                    r#"{"lines":[{"name":"Winter's Bite","primaryValue":2.0,"listingCount":5,"id":42,"icon":"https://web.poecdn.com/winter.png"}]}"#
                } else {
                    r#"{"lines":[]}"#
                };
                ResponseTemplate::new(200).set_body_raw(body, "application/json")
            }),
        );
        let cache = TempDir::new().expect("cache dir");
        let poe_ninja = PoeNinjaProvider::new(Game::Poe2, Some("Synthetic League".to_owned()))
            .with_base(ninja.uri.clone(), cache.path().to_path_buf());
        let prices = poe_ninja
            .load_prices(&LoadRequest {
                game: Game::Poe2,
                league: Some("Synthetic League".to_owned()),
                seed: 1,
                tabs: None,
            })
            .expect("poe.ninja prices");
        assert_eq!(prices.chaos_per_divine, 10.0);
        assert_eq!(prices.price_for("Divine Orb"), Some(10.0));
        assert_eq!(prices.price_for("Winter's Bite"), Some(20.0));
        assert_eq!(prices.category_for("Winter's Bite"), Some("Unique Weapons"));

        apply_prices(&mut data, &prices);
        let divine = data
            .items
            .iter()
            .find(|item| item.name == "Divine Orb")
            .expect("divine");
        assert_eq!(divine.unit_price_chaos, 10.0);
        let winter = data
            .items
            .iter()
            .find(|item| item.name == "Winter's Bite")
            .expect("winter");
        assert_eq!(winter.unit_price_chaos, 20.0);
        assert_eq!(winter.category, "Unique Weapons");
        let removed = apply_threshold(&mut data, 5.0);
        assert_eq!(removed, 1, "the unpriced Orb of Augmentation is dropped");
        assert_eq!(data.items.len(), 3);
        assert!(
            data.items
                .iter()
                .all(|item| item.name != "Orb of Augmentation")
        );
        assert_eq!(
            data.tabs
                .iter()
                .find(|tab| tab.name == "Dump")
                .map(|tab| tab.item_count),
            Some(1)
        );
    }

    #[test]
    fn wiremock_malformed_fetch_is_a_typed_malformed_error() {
        let server = Server::start();
        server.mount(
            Mock::given(method("POST"))
                .and(path("/api/trade2/search/poe2/Synthetic%20League"))
                .respond_with(ResponseTemplate::new(200).set_body_raw(
                    r#"{"id":"query-bad","complexity":1,"result":["listing-1"],"total":1}"#,
                    "application/json",
                )),
        );
        server.mount(
            Mock::given(method("GET"))
                .and(path("/api/trade2/fetch/listing-1"))
                .and(query_param("query", "query-bad"))
                .respond_with(
                    ResponseTemplate::new(200).set_body_raw("not json", "application/json"),
                ),
        );
        let provider = PublicProvider::new(public_config_for(&server.uri)).expect("provider");
        match provider.load_stash(&load_request(), &FakeClock::new(NOW)) {
            Err(ProviderError::Malformed { provider, detail }) => {
                assert_eq!(provider, PROVIDER_NAME);
                assert!(detail.contains("fetch"), "{detail}");
            }
            other => panic!("expected Malformed, got {other:?}"),
        }
    }

    #[test]
    fn wiremock_empty_scan_is_actionable_and_makes_no_fetch_request() {
        let server = Server::start();
        server.mount(
            Mock::given(method("POST"))
                .and(path("/api/trade2/search/poe2/Synthetic%20League"))
                .respond_with(ResponseTemplate::new(200).set_body_raw(
                    r#"{"id":"empty-query","complexity":0,"result":[],"total":0}"#,
                    "application/json",
                )),
        );
        let provider = PublicProvider::new(public_config_for(&server.uri)).expect("provider");
        match provider.load_stash(&load_request(), &FakeClock::new(NOW)) {
            Err(ProviderError::Unavailable { detail, .. }) => {
                assert!(detail.contains("no public listings found"), "{detail}");
                assert!(detail.contains("make the marker tabs public"), "{detail}");
            }
            other => panic!("expected actionable Unavailable, got {other:?}"),
        }
        assert_eq!(server.requests().len(), 1, "only the search request");
    }

    #[test]
    fn public_leagues_use_trade2_poe2_entries_and_explicit_league_wins() {
        let mut source = FakeSource::new(vec![FakeListing::new(
            "listing-1",
            "Currency",
            "Divine Orb",
        )]);
        source.leagues = vec![
            LeagueEntry {
                id: "PC Ignored".to_owned(),
                realm: "pc".to_owned(),
                text: "PC Ignored".to_owned(),
            },
            LeagueEntry {
                id: "Conquerors of Wraeclast".to_owned(),
                realm: "poe2".to_owned(),
                text: "Conquerors of Wraeclast".to_owned(),
            },
            LeagueEntry {
                id: "HC Conquerors of Wraeclast".to_owned(),
                realm: "poe2".to_owned(),
                text: "HC Conquerors of Wraeclast".to_owned(),
            },
        ];
        let source = Arc::new(source);
        let provider = public_provider(source.clone(), 8);
        let leagues = provider.leagues().expect("leagues");
        assert_eq!(leagues.len(), 2);
        assert_eq!(leagues[0].id, "Conquerors of Wraeclast");
        assert!(leagues[0].current);
        assert!(!leagues[1].current);
        assert_eq!(
            provider.default_league().unwrap(),
            "Conquerors of Wraeclast"
        );
        let league_calls = source.league_calls.load(Ordering::SeqCst);
        assert_eq!(league_calls, 2, "leagues() + default_league()");

        provider
            .load_stash(
                &LoadRequest {
                    game: Game::Poe2,
                    league: None,
                    seed: 1,
                    tabs: None,
                },
                &FakeClock::new(NOW),
            )
            .expect("default league scan");
        assert_eq!(
            source.searched_leagues.lock().unwrap().last().unwrap(),
            "Conquerors of Wraeclast"
        );

        let source = Arc::new(FakeSource::new(vec![FakeListing::new(
            "listing-1",
            "Currency",
            "Divine Orb",
        )]));
        let provider = public_provider(source.clone(), 8);
        provider
            .load_stash(
                &LoadRequest {
                    game: Game::Poe2,
                    league: Some("Explicit League".to_owned()),
                    seed: 1,
                    tabs: None,
                },
                &FakeClock::new(NOW),
            )
            .expect("explicit league scan");
        assert_eq!(
            source.searched_leagues.lock().unwrap()[0],
            "Explicit League"
        );
        assert_eq!(
            source.league_calls.load(Ordering::SeqCst),
            0,
            "--league wins without calling /data/leagues"
        );
    }

    #[test]
    fn public_settings_round_trip_and_invalid_persisted_values_are_ignored() {
        let dir = TempDir::new().expect("tempdir");
        let store = Store::open(&dir.path().join("settings.sqlite3")).expect("store");
        let loaded = PublicSettings::load(&store).expect("load defaults");
        assert_eq!(loaded.settings, PublicSettings::default());
        assert_eq!(loaded.warning, None);

        let marker = Marker::new(99.0, "exalted");
        PublicSettings::save(&store, "  Example#1234  ", std::slice::from_ref(&marker))
            .expect("save");
        let loaded = PublicSettings::load(&store).expect("load saved");
        assert_eq!(loaded.settings.account, "Example#1234");
        assert_eq!(loaded.settings.markers, vec![marker]);
        assert_eq!(loaded.warning, None);

        let markers = vec![
            Marker::mirror().with_label("Currency"),
            Marker::new(2.0, "mirror").with_label("Essence"),
            Marker::new(3.0, "mirror").with_label("Ritual"),
            Marker::new(4.0, "mirror").with_label("Delirium"),
        ];
        PublicSettings::save(&store, "Example#1234", &markers).expect("save list");
        let loaded = PublicSettings::load(&store).expect("load list");
        assert_eq!(loaded.settings.markers, markers);
        assert_eq!(
            store.setting(MARKER_SETTING).unwrap().as_deref(),
            Some("1:mirror"),
            "legacy key stores the first marker price without label"
        );
        assert_eq!(
            store.setting(MARKERS_SETTING).unwrap().as_deref(),
            Some("1:mirror=Currency, 2:mirror=Essence, 3:mirror=Ritual, 4:mirror=Delirium")
        );

        store
            .set_setting(ACCOUNT_SETTING, Some("not-a-handle"))
            .unwrap();
        store
            .set_setting(MARKERS_SETTING, Some("1:mirror, broken, 2:mirror"))
            .unwrap();
        let loaded = PublicSettings::load(&store).expect("invalid entry is ignored");
        assert_eq!(loaded.settings.account, "");
        assert_eq!(
            loaded.settings.markers,
            vec![Marker::mirror(), Marker::new(2.0, "mirror")]
        );
        let warning = loaded.warning.expect("readable warning");
        assert!(warning.contains("account is invalid"), "{warning}");
        assert!(warning.contains("marker is invalid"), "{warning}");

        // Legacy `public-marker` is still read when `public-markers` is absent.
        store
            .set_setting(ACCOUNT_SETTING, Some("Example#1234"))
            .unwrap();
        store.set_setting(MARKERS_SETTING, None).unwrap();
        store
            .set_setting(MARKER_SETTING, Some("7:exalted"))
            .unwrap();
        let loaded = PublicSettings::load(&store).expect("legacy valid is read");
        assert_eq!(loaded.settings.markers, vec![Marker::new(7.0, "exalted")]);
        assert_eq!(loaded.warning, None);

        store
            .set_setting(MARKER_SETTING, Some("not-a-marker"))
            .unwrap();
        let loaded = PublicSettings::load(&store).expect("legacy invalid is ignored");
        assert_eq!(loaded.settings.markers, vec![Marker::mirror()]);
        let warning = loaded.warning.expect("readable warning");
        assert!(warning.contains("marker is invalid"), "{warning}");
    }

    #[test]
    fn marker_list_parsing_dedupes_and_rejects_invalid_entries() {
        let parsed =
            parse_markers(" 1:mirror=Currency, 2:mirror=Essence, 1:mirror=Other, 3:mirror=Ritual ")
                .expect("valid marker list");
        assert_eq!(
            parsed,
            vec![
                Marker::mirror().with_label("Currency"),
                Marker::new(2.0, "mirror").with_label("Essence"),
                Marker::new(3.0, "mirror").with_label("Ritual")
            ]
        );
        assert_eq!(
            format_markers(&parsed),
            "1:mirror=Currency, 2:mirror=Essence, 3:mirror=Ritual"
        );
        assert_eq!(
            parse_markers("1:mirror, 2:mirror").unwrap(),
            vec![Marker::mirror(), Marker::new(2.0, "mirror")]
        );
        assert!(parse_markers("").is_err());
        assert!(parse_markers("1:mirror, bad").is_err());
        assert!(parse_markers("1:mirror=, 2:mirror").is_err());
        assert!(parse_markers("1:mirror, 0:mirror").is_err());
        let too_many = (1..=17)
            .map(|amount| format!("{amount}:mirror"))
            .collect::<Vec<_>>()
            .join(",");
        assert!(parse_markers(&too_many).is_err());
    }

    #[test]
    fn public_snapshots_write_history_hourly_gains_and_no_screen_baseline() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join("public.sqlite3");
        let mut store = Store::open(&path).expect("store");
        let mut prices = PriceData {
            chaos_per_divine: 10.0,
            prices: Default::default(),
            history: Default::default(),
            categories: Default::default(),
        };
        prices.prices.insert("divine-orb".to_owned(), 10.0);
        prices.prices.insert("chaos-orb".to_owned(), 1.0);

        let make_scan = |divine_quantity: u64, taken_at: i64| {
            let divine =
                FakeListing::new("divine", "Currency", "Divine Orb").quantity(divine_quantity);
            let chaos = FakeListing::new("chaos", "Currency", "Chaos Orb").quantity(617);
            let source = Arc::new(FakeSource::new(vec![divine, chaos]));
            let provider = public_provider(source, 8);
            let mut data = provider
                .load_stash(&load_request(), &FakeClock::new(taken_at))
                .expect("scan");
            apply_prices(&mut data, &prices);
            data
        };

        const T1: i64 = 1_800_000_000_000;
        const T2: i64 = T1 + 3_600_000;
        let first = make_scan(3, T1);
        write_snapshot(
            &mut store,
            &first,
            &prices,
            T1,
            Game::Poe2,
            "Synthetic League",
            false,
        )
        .expect("first snapshot");
        let second = make_scan(5, T2);
        let second_id = write_snapshot(
            &mut store,
            &second,
            &prices,
            T2,
            Game::Poe2,
            "Synthetic League",
            false,
        )
        .expect("second snapshot");

        let points = store.points(Game::Poe2, "Synthetic League").unwrap();
        assert_eq!(points.len(), 2);
        assert_eq!(points[0].total_chaos, 3.0 * 10.0 + 617.0);
        assert_eq!(points[1].total_chaos, 5.0 * 10.0 + 617.0);
        let gains = store.hourly_gains(Game::Poe2, "Synthetic League").unwrap();
        assert_eq!(gains.get(None, T2), Some(20.0));
        assert_eq!(gains.get(Some("Currency"), T2), Some(20.0));
        let loaded = store
            .load_snapshot(second_id)
            .unwrap()
            .expect("second snapshot loaded");
        assert_eq!(loaded.items.len(), 2);

        let connection = rusqlite::Connection::open(&path).expect("read connection");
        let baseline_rows: i64 = connection
            .query_row("SELECT COUNT(*) FROM snapshot_baseline_tabs", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(
            baseline_rows, 0,
            "public scans never write screen baselines"
        );
        let snapshot_rows: i64 = connection
            .query_row("SELECT COUNT(*) FROM snapshots", [], |row| row.get(0))
            .unwrap();
        assert_eq!(snapshot_rows, 2);
    }
}
