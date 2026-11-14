//! Wealthy Exile stash reader. Parsing is quarantined here; failures are typed.
//!
//! Shapes are recorded in `docs/api-notes.md`. Site sync uses the same Next.js server action as the
//! page's "Sync stash" button (discovered from the current page chunk) when enabled; otherwise the
//! provider is read-only with a clear warning.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use reqwest::blocking::{Client, Response};
use reqwest::header::COOKIE;
use reqwest::redirect::Policy;
use serde_json::Value;

use crate::clock::Clock;
use crate::credentials::{
    self, CookieForm, CredentialError, CredentialOrigin, Credentials, Secret,
};
use crate::errors::{CONNECT_TIMEOUT, TOTAL_TIMEOUT};
use crate::model::{Game, StashData, StashItem, StashTab, Timestamp};
use crate::timefmt;

use super::{LoadRequest, ProviderError, StashProvider};

pub const MAX_BODY_BYTES: u64 = 4 * 1024 * 1024;
pub const USER_AGENT: &str = "stash-tui/0.1 (local Path of Exile wealth viewer)";
const DEFAULT_BASE: &str = "https://wealthyexile.com";
/// Keep `/stash` reads at least this far apart while waiting for a site sync.
pub const SITE_RE_READ_DELAY: Duration = Duration::from_secs(60);
/// The site's inline sync request can take longer than a normal page read.
pub const SITE_SYNC_REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
/// Give a queued site sync this long to advance `lastSynced` before failing.
pub const SITE_SYNC_WAIT_TIMEOUT: Duration = Duration::from_secs(600);

#[derive(Debug, Clone)]
pub struct WealthyConfig {
    pub game: Game,
    pub allow_sync_post: bool,
    pub base_url: String,
    pub timeout: std::time::Duration,
    /// Minimum delay between the initial read and the post-sync read.
    pub re_read_delay: Duration,
    /// How long to wait for a queued site sync to change `lastSynced`.
    pub site_sync_timeout: Duration,
    /// Override Wealthy Exile's `priceThresholdPerStack` on a site sync. `None` uses the page's
    /// value, so a fresh install behaves exactly like the website.
    pub price_threshold: Option<f64>,
    /// Set by the sync worker so a long wait can be cancelled on quit.
    pub cancel: Option<Arc<AtomicBool>>,
}

impl WealthyConfig {
    pub fn new(game: Game, allow_sync_post: bool) -> Self {
        Self {
            game,
            allow_sync_post,
            base_url: DEFAULT_BASE.to_owned(),
            timeout: TOTAL_TIMEOUT,
            re_read_delay: SITE_RE_READ_DELAY,
            site_sync_timeout: SITE_SYNC_WAIT_TIMEOUT,
            price_threshold: None,
            cancel: None,
        }
    }

    pub fn with_price_threshold(mut self, price_threshold: Option<f64>) -> Self {
        self.price_threshold = price_threshold;
        self
    }

    pub fn with_cancel(mut self, cancel: Option<Arc<AtomicBool>>) -> Self {
        self.cancel = cancel;
        self
    }
}

pub struct WealthyExileProvider {
    config: WealthyConfig,
    credential: Option<Credentials>,
    warning: Mutex<Option<String>>,
    client: Client,
}

impl WealthyExileProvider {
    pub fn new(config: WealthyConfig) -> Result<Self, ProviderError> {
        let client = Client::builder()
            .timeout(config.timeout)
            .connect_timeout(CONNECT_TIMEOUT)
            .redirect(Policy::none())
            .user_agent(USER_AGENT)
            .build()
            .map_err(|error| ProviderError::Unavailable {
                provider: "wealthy-exile",
                detail: error.to_string(),
            })?;
        Ok(Self {
            config,
            credential: None,
            warning: Mutex::new(None),
            client,
        })
    }

    /// Test/injection hook: a bare cookie value (sent as `<name>=value`).
    pub fn with_cookie(mut self, cookie: Secret) -> Self {
        self.credential = Some(Credentials {
            cookie,
            form: CookieForm::Value,
            origin: CredentialOrigin::Injected,
        });
        self
    }

    /// Test/injection hook: a complete `name=value; name2=value2` Cookie header.
    pub fn with_cookie_header(mut self, header: Secret) -> Self {
        self.credential = Some(Credentials {
            cookie: header,
            form: CookieForm::Header,
            origin: CredentialOrigin::Injected,
        });
        self
    }

    fn set_warning(&self, warning: Option<String>) {
        if let Ok(mut slot) = self.warning.lock() {
            *slot = warning;
        }
    }

    fn set_sync_warning(&self, result: &SiteSyncResult) {
        self.set_warning(result.failed_tab_count.and_then(|failed| {
            (failed > 0).then(|| {
                format!("Wealthy Exile synced {failed} tab(s) with errors; some tabs may be stale")
            })
        }));
    }

    /// Load the credential fresh. Public so `auth check` can distinguish "missing" from "expired".
    pub fn load_credential(&self) -> Result<Credentials, CredentialError> {
        match &self.credential {
            Some(credential) => Ok(credential.clone()),
            None => credentials::load_default(),
        }
    }

    fn credential(&self) -> Result<Credentials, ProviderError> {
        self.load_credential().map_err(|error| match error {
            CredentialError::Missing => ProviderError::SessionExpired {
                variable: "WEALTHY_EXILE_COOKIE",
            },
            other => ProviderError::Unavailable {
                provider: "wealthy-exile",
                detail: format!("credential file: {other}"),
            },
        })
    }

    fn cookie_header(&self, credential: &Credentials) -> String {
        let name =
            std::env::var("WEALTHY_EXILE_COOKIE_NAME").unwrap_or_else(|_| "session".to_owned());
        credential.header_value(&name)
    }

    fn check_auth(&self, status: u16, location: Option<&str>) -> Result<(), ProviderError> {
        let own_login = location.is_some_and(|value| {
            value.starts_with("/login")
                || value.starts_with(&format!(
                    "{}/login",
                    self.config.base_url.trim_end_matches('/')
                ))
        });
        if status == 401 || ((300..400).contains(&status) && own_login) {
            return Err(ProviderError::SessionExpired {
                variable: "WEALTHY_EXILE_COOKIE",
            });
        }
        Ok(())
    }

    fn get_page(
        &self,
        credential: &Credentials,
        snapshot_id: Option<u64>,
    ) -> Result<String, ProviderError> {
        let mut url = format!("{}/stash", self.config.base_url.trim_end_matches('/'));
        if let Some(id) = snapshot_id {
            url = format!("{url}?snapshotID={id}");
        }
        tracing::debug!(url = %url, "wealthy-exile GET /stash");
        let response = self
            .client
            .get(&url)
            .header("Accept", "text/html")
            .header(COOKIE.as_str(), self.cookie_header(credential))
            .send()
            .map_err(map_reqwest)?;
        let status = response.status().as_u16();
        let location = response
            .headers()
            .get("location")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        self.check_auth(status, location.as_deref())?;
        if status == 429 {
            return Err(ProviderError::RateLimited {
                provider: "wealthy-exile",
                retry_after_secs: retry_after(&response).unwrap_or(60),
            });
        }
        if !(200..300).contains(&status) {
            return Err(ProviderError::Server {
                provider: "wealthy-exile",
                status,
            });
        }
        let body = read_limited(response)?;
        if is_login_page(&body) {
            return Err(ProviderError::SessionExpired {
                variable: "WEALTHY_EXILE_COOKIE",
            });
        }
        Ok(body)
    }

    /// One `GET /stash`, parsed; no sync-action discovery, no POST. Used by `auth check`.
    pub fn read_once(&self, clock: &dyn Clock) -> Result<StashData, ProviderError> {
        self.read_page(clock).map(|(_, _, data)| data)
    }

    fn read_page(
        &self,
        clock: &dyn Clock,
    ) -> Result<(String, Credentials, StashData), ProviderError> {
        self.read_page_with_snapshot(clock, None)
    }

    fn read_page_with_snapshot(
        &self,
        clock: &dyn Clock,
        snapshot_id: Option<u64>,
    ) -> Result<(String, Credentials, StashData), ProviderError> {
        let result = (|| {
            if self.config.game == Game::Poe2 {
                return Err(ProviderError::Unavailable {
                    provider: "wealthy-exile",
                    detail: "provider does not expose PoE2 stashes yet (captured account shows PoE1 league Allflame)"
                        .to_owned(),
                });
            }
            let credential = self.credential()?;
            let html = self.get_page(&credential, snapshot_id)?;
            let data = parse_stash(&html, clock.now())?;
            Ok((html, credential, data))
        })();
        if let Err(error) = &result {
            tracing::warn!(error = %error, "wealthy-exile read failed");
        }
        result
    }

    fn discover_action(&self, html: &str, credential: &Credentials) -> Option<String> {
        if let Some(action) = find_sync_action(html) {
            return Some(action);
        }
        for asset in javascript_assets(html, &self.config.base_url)
            .into_iter()
            .take(12)
        {
            let response = match self
                .client
                .get(&asset)
                .header(COOKIE.as_str(), self.cookie_header(credential))
                .send()
            {
                Ok(response) if response.status().as_u16() == 200 => response,
                _ => continue,
            };
            if let Ok(body) = read_limited(response)
                && let Some(action) = find_sync_action(&body)
            {
                return Some(action);
            }
        }
        None
    }

    /// Sleep in small chunks so quitting cancels a long site-sync wait promptly.
    fn wait_for_re_read(&self, duration: Duration) -> Result<(), ProviderError> {
        let mut remaining = duration;
        while !remaining.is_zero() {
            if self
                .config
                .cancel
                .as_ref()
                .is_some_and(|flag| flag.load(Ordering::SeqCst))
            {
                return Err(ProviderError::Cancelled {
                    provider: "wealthy-exile",
                });
            }
            let step = remaining.min(Duration::from_millis(100));
            std::thread::sleep(step);
            remaining -= step;
        }
        Ok(())
    }

    fn post_sync(
        &self,
        html: &str,
        action: &str,
        credential: &Credentials,
    ) -> Result<SiteSyncResult, ProviderError> {
        let threshold = self
            .config
            .price_threshold
            .or_else(|| find_number_after(html, "priceThresholdPerStack"))
            .unwrap_or(0.0);
        let last = find_string_after(html, "lastSynced").unwrap_or_default();
        let hourly = find_string_after(html, "lastHourlySync").unwrap_or_default();
        let body = sync_action_body(threshold, &last, &hourly);
        let url = format!("{}/stash", self.config.base_url.trim_end_matches('/'));
        let response = self
            .client
            .post(&url)
            .timeout(SITE_SYNC_REQUEST_TIMEOUT)
            .header("Accept", "text/x-component")
            .header("Content-Type", "text/plain;charset=UTF-8")
            .header("Next-Action", action)
            .header("Origin", self.config.base_url.trim_end_matches('/'))
            .header("Referer", &url)
            .header(COOKIE.as_str(), self.cookie_header(credential))
            .body(body)
            .send()
            .map_err(map_reqwest)?;
        let status = response.status().as_u16();
        self.check_auth(status, None)?;
        if !(200..300).contains(&status) {
            return Err(ProviderError::Server {
                provider: "wealthy-exile",
                status,
            });
        }
        parse_sync_result(&read_limited(response)?)
    }
}

fn map_reqwest(error: reqwest::Error) -> ProviderError {
    if error.is_timeout() {
        ProviderError::Timeout {
            provider: "wealthy-exile",
        }
    } else {
        ProviderError::Unavailable {
            provider: "wealthy-exile",
            detail: error.to_string(),
        }
    }
}

fn retry_after(response: &Response) -> Option<u64> {
    response
        .headers()
        .get("retry-after")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok())
}

fn read_limited(response: Response) -> Result<String, ProviderError> {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_BODY_BYTES)
    {
        return Err(ProviderError::Malformed {
            provider: "wealthy-exile",
            detail: "response too large".to_owned(),
        });
    }
    let mut body = String::new();
    response
        .take(MAX_BODY_BYTES + 1)
        .read_to_string(&mut body)
        .map_err(|error| ProviderError::Unavailable {
            provider: "wealthy-exile",
            detail: error.to_string(),
        })?;
    if body.len() as u64 > MAX_BODY_BYTES {
        return Err(ProviderError::Malformed {
            provider: "wealthy-exile",
            detail: "response too large".to_owned(),
        });
    }
    Ok(body)
}

pub fn is_login_page(html: &str) -> bool {
    let has_tabs = html.contains("\"tabs\":") || html.contains("\\\"tabs\\\":");
    !has_tabs
        || html.contains("signin-poe")
        || html.contains("Sign in with")
        || html.contains("Log in to Wealthy Exile")
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SiteSyncResult {
    pub job_id: Option<u64>,
    pub snapshot_id: Option<u64>,
    pub requested_tabs: Option<u64>,
    pub failed_tab_count: Option<u64>,
    pub started_at: Option<Timestamp>,
}

pub fn parse_sync_result(flight: &str) -> Result<SiteSyncResult, ProviderError> {
    for line in flight.lines() {
        let Some(payload) = line.strip_prefix("1:") else {
            continue;
        };
        let value: Value =
            serde_json::from_str(payload).map_err(|error| ProviderError::Malformed {
                provider: "wealthy-exile",
                detail: error.to_string(),
            })?;
        if value.is_null() || value.as_str() == Some("$undefined") {
            return Ok(SiteSyncResult::default());
        }
        if let Some(error) = value.get("error") {
            let detail = error
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| "site sync rejected".to_owned());
            return Err(ProviderError::Malformed {
                provider: "wealthy-exile",
                detail: format!("site sync: {}", sanitize_text(&detail, 160)),
            });
        }
        let result = SiteSyncResult {
            job_id: value.get("jobID").and_then(Value::as_u64),
            snapshot_id: value.get("snapshotID").and_then(Value::as_u64),
            requested_tabs: value.get("requestedTabs").and_then(Value::as_u64),
            failed_tab_count: value.get("failedTabCount").and_then(Value::as_u64),
            started_at: value
                .get("startedAt")
                .and_then(Value::as_str)
                .and_then(|text| text.strip_prefix("$D"))
                .and_then(timefmt::parse_iso8601),
        };
        if result.job_id.is_some()
            || result.snapshot_id.is_some()
            || result.requested_tabs.is_some()
        {
            return Ok(result);
        }
    }
    Err(ProviderError::Malformed {
        provider: "wealthy-exile",
        detail: "unreadable sync result".to_owned(),
    })
}

fn sanitize_text(text: &str, limit: usize) -> String {
    text.chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .take(limit)
        .collect::<String>()
        .trim()
        .to_owned()
}

impl StashProvider for WealthyExileProvider {
    fn name(&self) -> &'static str {
        "wealthy-exile"
    }

    fn load_stash(
        &self,
        _request: &LoadRequest,
        clock: &dyn Clock,
    ) -> Result<StashData, ProviderError> {
        let started = Instant::now();
        let (html, credential, parsed_old) = self.read_page(clock)?;
        if !self.config.allow_sync_post {
            // Ordinary reads must not download JavaScript chunks or depend on Next.js action
            // discovery. Only an explicit site-sync action does that.
            self.set_warning(Some(
                "Read-only: re-reads Wealthy Exile's last sync; trigger a new site sync, then press s"
                    .to_owned(),
            ));
            return Ok(parsed_old);
        }

        let Some(action) = self.discover_action(&html, &credential) else {
            self.set_warning(Some(
                "Site sync action not found; read-only: re-reads Wealthy Exile's last sync"
                    .to_owned(),
            ));
            return Ok(parsed_old);
        };

        // This is the same Next.js server action the site's "Sync stash" button calls:
        // syncUser(priceThresholdPerStack, lastSynced, lastHourlySync).
        let result = self.post_sync(&html, &action, &credential)?;
        if let Some(snapshot_id) = result.snapshot_id {
            // The website immediately refreshes with `?snapshotID=<new id>` after the action.
            // Doing the same avoids the background-read interval for an inline sync.
            match self.read_page_with_snapshot(clock, Some(snapshot_id)) {
                Ok((_, _, parsed)) if !parsed.items.is_empty() => {
                    self.set_sync_warning(&result);
                    return Ok(parsed);
                }
                Ok(_) => {
                    tracing::warn!(snapshot_id, "post-sync snapshot was empty; falling back");
                }
                Err(error) => {
                    tracing::warn!(%error, snapshot_id, "post-sync snapshot read failed; falling back");
                }
            }
        }
        let deadline = Instant::now() + self.config.site_sync_timeout;
        // If the snapshot read was attempted, keep the 60 s interval before the fallback read.
        let mut last_read = if result.snapshot_id.is_some() {
            Instant::now()
        } else {
            started
        };
        loop {
            let elapsed = last_read.elapsed();
            if elapsed < self.config.re_read_delay {
                self.wait_for_re_read(self.config.re_read_delay - elapsed)?;
            }
            last_read = Instant::now();
            let (_, _, parsed) = self.read_page(clock)?;
            let advanced = parsed.synced_at > parsed_old.synced_at;
            if advanced {
                self.set_sync_warning(&result);
                return Ok(parsed);
            }
            if Instant::now() >= deadline {
                return Err(ProviderError::Timeout {
                    provider: "wealthy-exile",
                });
            }
        }
    }

    fn warning(&self) -> Option<String> {
        self.warning.lock().ok().and_then(|value| value.clone())
    }
}

struct TabInfo {
    name: String,
    colour: Option<String>,
    position: u32,
    league: Option<String>,
}

pub fn parse_stash(html: &str, now: Timestamp) -> Result<StashData, ProviderError> {
    let tabs = parse_tabs(html)?;
    if tabs.is_empty() {
        return Err(ProviderError::Malformed {
            provider: "wealthy-exile",
            detail: "no tabs".to_owned(),
        });
    }
    let items = parse_flight_items(html)?;
    if items.is_empty() {
        return Err(ProviderError::Empty {
            provider: "wealthy-exile",
        });
    }
    let mut tab_rows: Vec<StashTab> = tabs
        .iter()
        .map(|(id, info)| StashTab {
            id: id.clone(),
            name: info.name.clone(),
            colour: info.colour.clone(),
            position: info.position,
            item_count: 0,
            total_chaos: 0.0,
            stale: false,
        })
        .collect();
    let mut rows = Vec::new();
    for ((tab_id, name), (quantity, value, category, icon)) in items {
        let tab_name = tabs
            .get(&tab_id)
            .map(|tab| tab.name.clone())
            .unwrap_or_else(|| format!("Tab {tab_id}"));
        if let Some(tab) = tab_rows.iter_mut().find(|tab| tab.name == tab_name) {
            tab.item_count = tab.item_count.saturating_add(quantity);
            tab.total_chaos += quantity as f64 * value;
        }
        rows.push(StashItem {
            name,
            tab: tab_name,
            category,
            quantity,
            unit_price_chaos: value,
            icon_url: icon,
        });
    }
    rows.sort_by(|left, right| right.total_chaos().total_cmp(&left.total_chaos()));
    let league = tabs.values().find_map(|tab| tab.league.clone());
    Ok(StashData {
        items: rows,
        tabs: tab_rows,
        synced_at: parse_last_synced(html).unwrap_or(now),
        read_at: now,
        league,
    })
}

fn parse_tabs(html: &str) -> Result<BTreeMap<String, TabInfo>, ProviderError> {
    let normalised = html.replace("\\\"", "\"");
    let source = if html.contains("\\\"tabs\\\"") {
        normalised.as_str()
    } else {
        html
    };
    let Some(marker) = source.find("\"tabs\":") else {
        return Err(ProviderError::Malformed {
            provider: "wealthy-exile",
            detail: "tabs not found".to_owned(),
        });
    };
    let Some(open) = source[marker..].find('[') else {
        return Err(ProviderError::Malformed {
            provider: "wealthy-exile",
            detail: "tabs array not found".to_owned(),
        });
    };
    let start = marker + open;
    let bytes = source.as_bytes();
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escape = false;
    let mut end = start;
    for (offset, byte) in bytes[start..].iter().enumerate() {
        let character = *byte as char;
        if in_string {
            if escape {
                escape = false;
            } else if character == '\\' {
                escape = true;
            } else if character == '"' {
                in_string = false;
            }
        } else if character == '"' {
            in_string = true;
        } else if character == '[' {
            depth += 1;
        } else if character == ']' {
            depth -= 1;
            if depth == 0 {
                end = start + offset + 1;
                break;
            }
        }
    }
    let cleaned = source[start..end].replace("\"$D", "\"");
    let value: Value =
        serde_json::from_str(&cleaned).map_err(|error| ProviderError::Malformed {
            provider: "wealthy-exile",
            detail: error.to_string(),
        })?;
    let mut tabs = BTreeMap::new();
    for tab in value.as_array().into_iter().flatten() {
        let id = tab
            .get("id")
            .map(|id| id.to_string().trim_matches('"').to_owned());
        let name = tab.get("name").and_then(Value::as_str);
        let (Some(id), Some(name)) = (id, name) else {
            continue;
        };
        let colour = tab
            .get("color")
            .and_then(Value::as_str)
            .map(|value| format!("#{value}"));
        let position = tab.get("position").and_then(Value::as_u64).unwrap_or(0) as u32;
        let league = tab.get("league").and_then(Value::as_str).map(str::to_owned);
        tabs.insert(
            id,
            TabInfo {
                name: name.to_owned(),
                colour,
                position,
                league,
            },
        );
    }
    Ok(tabs)
}

type FlightEntry = (u64, f64, String, Option<String>);
type FlightRows = BTreeMap<(String, String), FlightEntry>;

fn parse_flight_items(html: &str) -> Result<FlightRows, ProviderError> {
    let mut flight = String::new();
    let mut cursor = 0;
    while let Some(start) = html[cursor..].find("<script") {
        let script_start = cursor + start;
        let Some(open_end) = html[script_start..].find('>') else {
            break;
        };
        let content_start = script_start + open_end + 1;
        let Some(close) = html[content_start..].find("</script>") else {
            break;
        };
        let content = &html[content_start..content_start + close];
        if let Some(push) = content.find("self.__next_f.push(") {
            let rest = &content[push + "self.__next_f.push(".len()..];
            if let Some(end) = rest.rfind(')')
                && let Ok(value) = serde_json::from_str::<Value>(&rest[..end])
                && let Some(payload) = value.get(1).and_then(Value::as_str)
            {
                flight.push_str(payload);
            }
        }
        cursor = content_start + close + "</script>".len();
    }
    if flight.is_empty() {
        return Err(ProviderError::Malformed {
            provider: "wealthy-exile",
            detail: "flight payload missing".to_owned(),
        });
    }
    let mut items = BTreeMap::new();
    let mut stack = Vec::new();
    let mut in_string = false;
    let mut escape = false;
    for (index, character) in flight.char_indices() {
        if in_string {
            if escape {
                escape = false;
            } else if character == '\\' {
                escape = true;
            } else if character == '"' {
                in_string = false;
            }
            continue;
        }
        match character {
            '"' => in_string = true,
            '{' => stack.push(index),
            '}' => {
                let Some(start) = stack.pop() else { continue };
                let slice = &flight[start..=index];
                if slice.len() > 10_000
                    || !slice.contains("\"quantity\"")
                    || !slice.contains("\"price\"")
                {
                    continue;
                }
                let Ok(value) = serde_json::from_str::<Value>(slice) else {
                    continue;
                };
                let Some(price) = value.get("price") else {
                    continue;
                };
                let Some(name) = price.get("name").and_then(Value::as_str) else {
                    continue;
                };
                let Some(quantity) = value.get("quantity").and_then(Value::as_u64) else {
                    continue;
                };
                let Some(unit) = price.get("value").and_then(Value::as_f64) else {
                    continue;
                };
                if quantity == 0 {
                    continue;
                }
                let tab_id = value
                    .get("tabID")
                    .map(|id| id.to_string().trim_matches('"').to_owned())
                    .unwrap_or_default();
                let category = price
                    .get("category")
                    .and_then(Value::as_str)
                    .unwrap_or("Unknown")
                    .to_owned();
                let icon = price.get("icon").and_then(Value::as_str).map(str::to_owned);
                let entry = items
                    .entry((tab_id, name.to_owned()))
                    .or_insert((0, unit, category, icon));
                entry.0 += quantity;
            }
            _ => {}
        }
    }
    Ok(items)
}

fn parse_last_synced(html: &str) -> Option<Timestamp> {
    for needle in ["\"lastSynced\":\"$D", "\\\"lastSynced\\\":\\\"$D"] {
        if let Some(index) = html.find(needle) {
            let start = index + needle.len();
            let rest = &html[start..];
            let end = rest
                .find('"')
                .or_else(|| rest.find("\\\""))
                .unwrap_or(rest.len());
            return timefmt::parse_iso8601(&rest[..end]);
        }
    }
    None
}

/// The exact `syncUser(priceThresholdPerStack, lastSynced, lastHourlySync)` argument list.
fn sync_action_body(threshold: f64, last: &str, hourly: &str) -> String {
    let threshold_json = if threshold.is_finite() && threshold.fract() == 0.0 {
        serde_json::Value::from(threshold as i64)
    } else {
        serde_json::Value::from(threshold)
    };
    serde_json::json!([threshold_json, format!("$D{last}"), format!("$D{hourly}")]).to_string()
}

fn find_sync_action(text: &str) -> Option<String> {
    // The page chunk contains several server references next to each other:
    //   getQueuedSyncJobStatus, queueFullSync, syncUser
    // Searching a wide window and taking the first hex id can select the wrong action. Associate
    // the id with the quoted action name instead.
    for label in ["syncUser", "syncTabs"] {
        if let Some(id) = find_server_action(text, label) {
            return Some(id);
        }
    }
    None
}

fn find_server_action(text: &str, label: &str) -> Option<String> {
    let needle = format!("\"{label}\"");
    let mut cursor = 0;
    while let Some(relative) = text[cursor..].find(&needle) {
        let index = cursor + relative;
        let window_start = index.saturating_sub(1_000);
        let window = &text[window_start..index];
        if let Some(marker) = window.rfind("createServerReference")
            && let Some(id) = first_hex_id(&window[marker..])
        {
            return Some(id);
        }
        cursor = index + needle.len();
    }
    None
}

fn first_hex_id(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut position = 0;
    while position < bytes.len() {
        if bytes[position].is_ascii_hexdigit() {
            let begin = position;
            while position < bytes.len() && bytes[position].is_ascii_hexdigit() {
                position += 1;
            }
            if (40..=64).contains(&(position - begin)) {
                return Some(text[begin..position].to_owned());
            }
        } else {
            position += 1;
        }
    }
    None
}

fn javascript_assets(html: &str, base: &str) -> Vec<String> {
    let mut assets = BTreeSet::new();
    for marker in ["/_next/static/chunks/", "static/chunks/"] {
        let mut cursor = 0;
        while let Some(relative) = html[cursor..].find(marker) {
            let start = cursor + relative;
            let rest = &html[start..];
            let end = rest
                .find(|character: char| {
                    character == '"'
                        || character == '\''
                        || character == '\\'
                        || character.is_whitespace()
                })
                .unwrap_or(rest.len());
            let mut path = rest[..end].replace("\\u0026", "&");
            if let Some(query) = path.find("?dpl=") {
                path.truncate(query);
            }
            if !path.starts_with("/_next/") {
                path = format!("/_next/{path}");
            }
            let url = format!("{}{}", base.trim_end_matches('/'), path);
            if url.starts_with(base) {
                assets.insert(url);
            }
            cursor = start + end;
        }
    }
    assets.into_iter().collect()
}

fn find_string_after(text: &str, key: &str) -> Option<String> {
    for pattern in [
        format!("\"{key}\":\"$D"),
        format!("\\\"{key}\\\":\\\"$D"),
        format!("\"{key}\":\""),
    ] {
        if let Some(index) = text.find(&pattern) {
            let start = index + pattern.len();
            let rest = &text[start..];
            // The live RSC payload escapes quotes as `\"`, so the value also ends at a backslash.
            let end = rest.find(['"', '\\']).unwrap_or(rest.len());
            return Some(rest[..end].trim().to_owned());
        }
    }
    None
}

fn find_number_after(text: &str, key: &str) -> Option<f64> {
    for pattern in [format!("{key}\\\":"), format!("\"{key}\":")] {
        let Some(index) = text.find(&pattern) else {
            continue;
        };
        let rest = &text[index + pattern.len()..];
        let end = rest
            .find(|character: char| !character.is_ascii_digit() && character != '.')
            .unwrap_or(rest.len());
        if let Ok(value) = rest[..end].parse() {
            return Some(value);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_action_is_found_near_the_marker() {
        let id = "705819e5b8fc2f450800e4a2baaf2ef1a71d6287f9";
        assert_eq!(
            find_sync_action(&format!(
                "createServerReference(\"{id}\",callServer,\"syncUser\")"
            )),
            Some(id.to_owned())
        );
        assert!(find_sync_action("nothing here").is_none());
    }

    #[test]
    fn the_action_id_is_associated_with_its_quoted_label() {
        let status = "407da40c6500c44452d43dced4d999df0d9c8ba826";
        let queue = "600202c31094d9542682a75170dbbe2a3989faf534";
        let user = "7001717f091484e5b76feb4ef197a249d1d369972c";
        let tabs = "6015f5ac9d223afcc78e1fa3f961d553c19b214da3";
        let text = format!(
            "a=(0,P.createServerReference)(\"{status}\",P.callServer,void 0,P.findSourceMapURL,\"getQueuedSyncJobStatus\");\
             b=(0,P.createServerReference)(\"{queue}\",P.callServer,void 0,P.findSourceMapURL,\"queueFullSync\");\
             c=(0,P.createServerReference)(\"{user}\",P.callServer,void 0,P.findSourceMapURL,\"syncUser\");\
             d=(0,P.createServerReference)(\"{tabs}\",P.callServer,void 0,P.findSourceMapURL,\"syncTabs\");"
        );
        // The site's primary Sync stash button calls syncUser; prefer it over the other actions.
        assert_eq!(find_sync_action(&text), Some(user.to_owned()));
        assert_eq!(
            find_server_action(&text, "queueFullSync"),
            Some(queue.to_owned())
        );
        assert_eq!(find_server_action(&text, "syncTabs"), Some(tabs.to_owned()));
        assert_eq!(
            find_server_action(&text, "getQueuedSyncJobStatus"),
            Some(status.to_owned())
        );
    }

    #[test]
    fn page_chunks_are_found_in_the_flight_payload() {
        let html = r#"1a:I[70694,["5740","static/chunks/app/(routes)/stash/page-abc.js?dpl=dpl_x"],"StashRoute"]
            <script src="/_next/static/chunks/main-app-def.js"></script>"#;
        let assets = javascript_assets(html, "https://wealthyexile.com");
        assert!(
            assets.iter().any(|asset| {
                asset
                    == "https://wealthyexile.com/_next/static/chunks/app/(routes)/stash/page-abc.js"
            }),
            "{assets:?}"
        );
        assert!(
            assets.iter().any(
                |asset| asset == "https://wealthyexile.com/_next/static/chunks/main-app-def.js"
            ),
            "{assets:?}"
        );
    }

    #[test]
    fn an_override_changes_the_sync_threshold_body() {
        let config = WealthyConfig::new(Game::Poe1, true).with_price_threshold(Some(2.5));
        assert_eq!(config.price_threshold, Some(2.5));
        assert_eq!(
            sync_action_body(2.5, "2026-11-05T19:00:00Z", "2025-01-15T04:09:34Z"),
            r#"[2.5,"$D2026-11-05T19:00:00Z","$D2025-01-15T04:09:34Z"]"#
        );
        assert_eq!(sync_action_body(3.0, "a", "b"), r#"[3,"$Da","$Db"]"#);
    }

    #[test]
    fn the_price_threshold_is_read_from_plain_and_escaped_payloads() {
        assert_eq!(
            find_number_after(r#"\"priceThresholdPerStack\":1"#, "priceThresholdPerStack"),
            Some(1.0)
        );
        assert_eq!(
            find_number_after(r#""priceThresholdPerStack":2.5"#, "priceThresholdPerStack"),
            Some(2.5)
        );
        assert_eq!(find_number_after("nothing", "priceThresholdPerStack"), None);
    }

    #[test]
    fn escaped_sync_timestamps_have_no_trailing_backslash() {
        let html = r#"\"lastSynced\":\"$D2026-11-05T19:40:38.000Z\"#;
        assert_eq!(
            find_string_after(html, "lastSynced"),
            Some("2026-11-05T19:40:38.000Z".to_owned())
        );
        let html = "\"lastSynced\":\"$D2026-11-05T19:40:38.000Z\"";
        assert_eq!(
            find_string_after(html, "lastSynced"),
            Some("2026-11-05T19:40:38.000Z".to_owned())
        );
    }

    #[test]
    fn sync_result_variants_parse() {
        assert_eq!(
            parse_sync_result("0:{}\n1:\"$undefined\"").unwrap(),
            SiteSyncResult::default()
        );
        let job = parse_sync_result("0:{}\n1:{\"jobID\":7}").unwrap();
        assert_eq!(job.job_id, Some(7));
        let live = parse_sync_result(
            "0:{}\n1:{\"jobID\":11150327,\"snapshotID\":11139171,\"requestedTabs\":9,\"failedTabCount\":0,\"startedAt\":\"$D2026-11-05T19:40:38.000Z\"}",
        )
        .unwrap();
        assert_eq!(live.job_id, Some(11_150_327));
        assert_eq!(live.snapshot_id, Some(11_139_171));
        assert_eq!(live.requested_tabs, Some(9));
        assert_eq!(live.failed_tab_count, Some(0));
        assert_eq!(
            live.started_at,
            crate::timefmt::parse_iso8601("2026-11-05T19:40:38Z")
        );
        assert!(parse_sync_result("0:{}\n1:{\"error\":\"Please wait 5 minutes\"}").is_err());
        assert!(parse_sync_result("garbage").is_err());
    }

    #[test]
    #[ignore = "reads the live Wealthy Exile page; run manually with --ignored --nocapture"]
    fn live_discovered_action_and_body() {
        let provider = WealthyExileProvider::new(WealthyConfig::new(Game::Poe1, false)).unwrap();
        let clock = crate::SystemClock;
        let (html, credential, _) = provider.read_page(&clock).expect("live page");
        let action = provider
            .discover_action(&html, &credential)
            .expect("site sync action");
        println!(
            "action={action} threshold={:?} lastSynced={:?} lastHourlySync={:?}",
            find_number_after(&html, "priceThresholdPerStack"),
            find_string_after(&html, "lastSynced"),
            find_string_after(&html, "lastHourlySync")
        );
    }

    #[test]
    #[ignore = "reads the local redacted capture; run manually with --ignored"]
    fn real_capture_replay() {
        let Ok(html) = std::fs::read_to_string("captures/stash-good.body") else {
            return;
        };
        let data = parse_stash(&html, 1_800_000_000_000).expect("real capture parses");
        println!(
            "real capture: {} items, {} tabs",
            data.items.len(),
            data.tabs.len()
        );
        assert!(data.items.len() > 500);
        assert_eq!(data.tabs.len(), 9);
        assert!(data.items.iter().any(|item| item.name == "Divine Orb"));
    }

    #[test]
    fn the_stash_league_is_read_from_the_tabs_not_assumed() {
        let data = parse_stash(
            include_str!("../../tests/fixtures/wealthy/league-mismatch.html"),
            1_800_000_000_000,
        )
        .expect("league fixture parses");
        assert_eq!(data.league.as_deref(), Some("TestLeague"));
        assert!(data.tabs.iter().all(|tab| tab.name != "TestLeague"));
    }

    #[test]
    fn capture_derived_fixture_parses() {
        let data = parse_stash(
            include_str!("../../tests/fixtures/wealthy/stash.html"),
            1_800_000_000_000,
        )
        .expect("fixture parses");
        assert_eq!(data.items.len(), 4);
        assert_eq!(data.tabs.len(), 3);
        assert!(
            data.items
                .iter()
                .any(|item| item.name == "Divine Orb" && item.quantity == 8)
        );
        assert_eq!(data.synced_at, 1_793_830_157_000);
        assert!(parse_stash(include_str!("../../tests/fixtures/wealthy/empty.html"), 0).is_err());
    }

    fn test_provider(uri: &str, timeout_ms: u64) -> WealthyExileProvider {
        let mut config = WealthyConfig::new(Game::Poe1, false);
        config.base_url = uri.to_owned();
        config.timeout = std::time::Duration::from_millis(timeout_ms);
        WealthyExileProvider::new(config)
            .unwrap()
            .with_cookie(Secret::new("test-cookie"))
    }

    fn load(provider: WealthyExileProvider) -> Result<StashData, ProviderError> {
        let clock = crate::FakeClock::new(1_800_000_000_000);
        let request = LoadRequest {
            game: Game::Poe1,
            league: None,
            seed: 1,
            tabs: None,
        };
        provider.load_stash(&request, &clock)
    }

    struct MockSpec {
        status: u16,
        body: &'static str,
        header: Option<(&'static str, &'static str)>,
        delay_ms: u64,
    }

    fn with_mock<F>(spec: MockSpec, timeout_ms: u64, check: F)
    where
        F: FnOnce(Result<StashData, ProviderError>),
    {
        use std::sync::mpsc;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let (ready_tx, ready_rx) = mpsc::channel();
        let (stop_tx, stop_rx) = mpsc::channel();
        let handle = std::thread::spawn(move || {
            let runtime = tokio::runtime::Runtime::new().unwrap();
            let (uri, server) = runtime.block_on(async {
                let server = MockServer::start().await;
                let mut response = ResponseTemplate::new(spec.status).set_body_string(spec.body);
                if let Some((key, value)) = spec.header {
                    response = response.insert_header(key, value);
                }
                if spec.delay_ms > 0 {
                    response = response.set_delay(std::time::Duration::from_millis(spec.delay_ms));
                }
                Mock::given(method("GET"))
                    .and(path("/stash"))
                    .respond_with(response)
                    .mount(&server)
                    .await;
                (server.uri(), server)
            });
            ready_tx.send(uri).unwrap();
            let _ = stop_rx.recv();
            drop(server);
        });
        let uri = ready_rx.recv().unwrap();
        let provider = test_provider(&uri, timeout_ms);
        check(load(provider));
        let _ = stop_tx.send(());
        handle.join().unwrap();
    }

    #[test]
    fn wiremock_good_page_parses() {
        with_mock(
            MockSpec {
                status: 200,
                body: include_str!("../../tests/fixtures/wealthy/stash.html"),
                header: None,
                delay_ms: 0,
            },
            2_000,
            |result| {
                let data = result.expect("good page");
                assert_eq!(data.items.len(), 4);
                assert_eq!(data.tabs.len(), 3);
            },
        );
    }

    #[test]
    fn wiremock_401_is_auth_expired() {
        with_mock(
            MockSpec {
                status: 401,
                body: "no",
                header: None,
                delay_ms: 0,
            },
            2_000,
            |result| assert!(matches!(result, Err(ProviderError::SessionExpired { .. }))),
        );
    }

    #[test]
    fn wiremock_login_redirect_is_auth_expired() {
        with_mock(
            MockSpec {
                status: 307,
                body: "",
                header: Some(("location", "/login")),
                delay_ms: 0,
            },
            2_000,
            |result| assert!(matches!(result, Err(ProviderError::SessionExpired { .. }))),
        );
    }

    #[test]
    fn wiremock_200_login_page_is_auth_expired() {
        with_mock(
            MockSpec {
                status: 200,
                body: include_str!("../../tests/fixtures/wealthy/login.html"),
                header: None,
                delay_ms: 0,
            },
            2_000,
            |result| assert!(matches!(result, Err(ProviderError::SessionExpired { .. }))),
        );
    }

    #[test]
    fn wiremock_429_honours_retry_after() {
        with_mock(
            MockSpec {
                status: 429,
                body: "",
                header: Some(("retry-after", "17")),
                delay_ms: 0,
            },
            2_000,
            |result| {
                assert!(matches!(
                    result,
                    Err(ProviderError::RateLimited {
                        retry_after_secs: 17,
                        ..
                    })
                ));
            },
        );
    }

    #[test]
    fn wiremock_500_is_server_error() {
        with_mock(
            MockSpec {
                status: 500,
                body: "boom",
                header: None,
                delay_ms: 0,
            },
            2_000,
            |result| {
                assert!(matches!(
                    result,
                    Err(ProviderError::Server { status: 500, .. })
                ))
            },
        );
    }

    #[test]
    fn wiremock_timeout_is_typed() {
        with_mock(
            MockSpec {
                status: 200,
                body: include_str!("../../tests/fixtures/wealthy/stash.html"),
                header: None,
                delay_ms: 800,
            },
            150,
            |result| assert!(matches!(result, Err(ProviderError::Timeout { .. }))),
        );
    }

    #[test]
    fn wiremock_malformed_and_empty_pages() {
        with_mock(
            MockSpec {
                status: 200,
                body: "<html><body>garbage</body></html>",
                header: None,
                delay_ms: 0,
            },
            2_000,
            |result| {
                assert!(matches!(
                    result,
                    Err(ProviderError::SessionExpired { .. })
                        | Err(ProviderError::Malformed { .. })
                ));
            },
        );
        with_mock(
            MockSpec {
                status: 200,
                body: include_str!("../../tests/fixtures/wealthy/empty.html"),
                header: None,
                delay_ms: 0,
            },
            2_000,
            |result| assert!(matches!(result, Err(ProviderError::Empty { .. }))),
        );
    }

    #[test]
    fn wiremock_partial_page_keeps_empty_tabs() {
        with_mock(
            MockSpec {
                status: 200,
                body: include_str!("../../tests/fixtures/wealthy/partial.html"),
                header: None,
                delay_ms: 0,
            },
            2_000,
            |result| {
                let data = result.expect("partial read");
                assert_eq!(data.tabs.len(), 3);
                assert_eq!(
                    data.tabs.iter().filter(|tab| tab.item_count == 0).count(),
                    1
                );
            },
        );
    }

    const SUCCESS_SYNC_BODY: &str = "0:{}\n1:{\"jobID\":7,\"snapshotID\":8,\"requestedTabs\":3,\"failedTabCount\":0,\"startedAt\":\"$D2026-11-05T20:00:00.000Z\"}";
    /// The action id served by the fake page chunk in `with_action_mock`.
    const FAKE_SYNC_ACTION: &str = "705819e5b8fc2f450800e4a2baaf2ef1a71d6287f9";
    /// The exact body the site's Sync stash button sends: syncUser(priceThresholdPerStack,
    /// lastSynced, lastHourlySync). The fixture has no lastHourlySync, hence the empty `$D` value.
    const EXPECTED_SYNC_BODY: &str = "[1,\"$D2026-11-04T22:09:17.000Z\",\"$D\"]";

    fn with_action_mock<F>(
        allow_sync_post: bool,
        post_body: &'static str,
        second_read: bool,
        check: F,
    ) where
        F: FnOnce(Result<StashData, ProviderError>, Option<String>),
    {
        with_action_mock_delay(
            allow_sync_post,
            post_body,
            second_read,
            Duration::ZERO,
            check,
        );
    }

    fn with_action_mock_delay<F>(
        allow_sync_post: bool,
        post_body: &'static str,
        second_read: bool,
        re_read_delay: Duration,
        check: F,
    ) where
        F: FnOnce(Result<StashData, ProviderError>, Option<String>),
    {
        use std::sync::mpsc;
        use wiremock::matchers::{body_string, header, method, path, query_param};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let (ready_tx, ready_rx) = mpsc::channel();
        let (stop_tx, stop_rx) = mpsc::channel();
        let handle = std::thread::spawn(move || {
            let runtime = tokio::runtime::Runtime::new().unwrap();
            let (uri, server) = runtime.block_on(async {
                let server = MockServer::start().await;
                let mut html = include_str!("../../tests/fixtures/wealthy/stash.html").to_owned();
                html.push_str("<script src=\"/_next/static/chunks/fake.js\"></script>");
                let new_html = html.replace("2026-11-04T22:09:17", "2026-11-05T20:00:00");
                Mock::given(method("GET"))
                    .and(path("/stash"))
                    .respond_with(ResponseTemplate::new(200).set_body_string(html))
                    .up_to_n_times(1)
                    .with_priority(1)
                    .expect(1)
                    .mount(&server)
                    .await;
                if allow_sync_post && second_read {
                    Mock::given(method("GET"))
                        .and(path("/stash"))
                        .and(query_param("snapshotID", "8"))
                        .respond_with(ResponseTemplate::new(200).set_body_string(new_html))
                        .with_priority(5)
                        .expect(1)
                        .mount(&server)
                        .await;
                }
                Mock::given(method("GET"))
                    .and(path("/_next/static/chunks/fake.js"))
                    .respond_with(ResponseTemplate::new(200).set_body_string(format!(
                        "createServerReference(\"{FAKE_SYNC_ACTION}\",callServer,\"syncUser\")"
                    )))
                    .expect(if allow_sync_post { 1 } else { 0 })
                    .mount(&server)
                    .await;
                if allow_sync_post {
                    // Lock the same Next.js server action and argument list the website's
                    // "Sync stash" button uses; a different label/body must fail this test.
                    Mock::given(method("POST"))
                        .and(path("/stash"))
                        .and(header("Next-Action", FAKE_SYNC_ACTION))
                        .and(header("Accept", "text/x-component"))
                        .and(body_string(EXPECTED_SYNC_BODY))
                        .respond_with(ResponseTemplate::new(200).set_body_string(post_body))
                        .expect(1)
                        .mount(&server)
                        .await;
                }
                (server.uri(), server)
            });
            ready_tx.send(uri).unwrap();
            let _ = stop_rx.recv();
            runtime.block_on(async {
                server.verify().await;
            });
        });
        let uri = ready_rx.recv().unwrap();
        let config = WealthyConfig {
            game: Game::Poe1,
            allow_sync_post,
            base_url: uri,
            timeout: std::time::Duration::from_secs(2),
            re_read_delay,
            site_sync_timeout: Duration::from_secs(5),
            price_threshold: None,
            cancel: None,
        };
        let provider = WealthyExileProvider::new(config)
            .unwrap()
            .with_cookie(Secret::new("test-cookie"));
        let clock = crate::FakeClock::new(1_800_000_000_000);
        let request = LoadRequest {
            game: Game::Poe1,
            league: None,
            seed: 1,
            tabs: None,
        };
        let result = provider.load_stash(&request, &clock);
        let warning = provider.warning();
        check(result, warning);
        let _ = stop_tx.send(());
        handle.join().unwrap();
    }

    #[test]
    fn read_only_loads_never_fetch_next_chunks() {
        with_action_mock(false, SUCCESS_SYNC_BODY, false, |result, warning| {
            let data = result.expect("read-only page parses");
            assert_eq!(data.items.len(), 4);
            let warning = warning.expect("read-only warning");
            assert!(warning.starts_with("Read-only:"), "{warning}");
        });
    }

    #[test]
    fn an_explicit_site_sync_posts_then_reads_the_new_page() {
        with_action_mock(true, SUCCESS_SYNC_BODY, true, |result, warning| {
            let data = result.expect("site sync flow succeeds");
            assert_eq!(
                data.synced_at,
                crate::timefmt::parse_iso8601("2026-11-05T20:00:00Z").unwrap(),
                "the second read must be the post-sync page"
            );
            assert!(warning.is_none(), "{warning:?}");
        });
    }

    #[test]
    fn an_inline_sync_reads_the_snapshot_without_the_background_read_delay() {
        let started = Instant::now();
        with_action_mock_delay(
            true,
            SUCCESS_SYNC_BODY,
            true,
            Duration::from_secs(3),
            |result, warning| {
                result.expect("inline site sync succeeds");
                assert!(warning.is_none(), "{warning:?}");
            },
        );
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "inline sync waited for the fallback read interval: {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_site_sync_rejection_keeps_its_reason() {
        with_action_mock(
            true,
            "0:{}\n1:{\"error\":\"Hourly sync just happened 2 years ago.\"}",
            false,
            |result, warning| {
                match result {
                    Err(ProviderError::Malformed { detail, .. }) => {
                        assert!(detail.contains("site sync"), "{detail}");
                        assert!(detail.contains("Hourly sync"), "{detail}");
                    }
                    other => panic!("expected a site sync error, got {other:?}"),
                }
                assert!(warning.is_none());
            },
        );
    }

    #[test]
    fn live_poe2_returns_the_typed_unavailable_error() {
        let config = WealthyConfig::new(Game::Poe2, false);
        let provider = WealthyExileProvider::new(config).unwrap();
        let clock = crate::FakeClock::new(1_800_000_000_000);
        let request = LoadRequest {
            game: Game::Poe2,
            league: None,
            seed: 1,
            tabs: None,
        };
        let result = provider.load_stash(&request, &clock);
        match result {
            Err(ProviderError::Unavailable { detail, .. }) => assert!(detail.contains("PoE2")),
            other => panic!("expected typed PoE2 error, got {other:?}"),
        }
    }

    #[test]
    fn wiremock_redirect_to_another_host_is_not_followed() {
        with_mock(
            MockSpec {
                status: 302,
                body: "",
                header: Some(("location", "https://example.com/login")),
                delay_ms: 0,
            },
            2_000,
            |result| {
                assert!(matches!(
                    result,
                    Err(ProviderError::Server { status: 302, .. })
                ))
            },
        );
    }

    #[test]
    fn login_page_detection() {
        assert!(is_login_page("<html>Sign in with Path of Exile</html>"));
        assert!(is_login_page("<html>nothing</html>"));
        assert!(!is_login_page(
            "<html>\\\"tabs\\\":[{\"name\":\"x\"}]</html>"
        ));
    }
}
