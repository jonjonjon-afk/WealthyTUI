//! poe.ninja provider with a disk cache (ETag/If-Modified-Since, >= 5 min TTL).
//!
//! Endpoints and field semantics are recorded in `docs/api-notes.md`.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::blocking::{Client, Response};
use reqwest::header::{ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED};
use reqwest::redirect::Policy;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::errors::{CONNECT_TIMEOUT, TOTAL_TIMEOUT};
use crate::model::{Game, PriceData};
use crate::paths;

use super::{LoadRequest, PriceProvider, ProviderError};

pub const CACHE_TTL: Duration = Duration::from_secs(300);
pub const MAX_BODY_BYTES: u64 = 8 * 1024 * 1024;
pub const USER_AGENT: &str = "stash-tui/0.1 (local Path of Exile wealth viewer)";

const POE1_EXCHANGE: &[&str] = &[
    "Currency",
    "DivinationCard",
    "Fragment",
    "Scarab",
    "Essence",
    "Oil",
    "DeliriumOrb",
    "Fossil",
    "Resonator",
];
const POE1_ITEMS: &[&str] = &[
    "UniqueWeapon",
    "UniqueArmour",
    "UniqueAccessory",
    "UniqueJewel",
    "SkillGem",
    "Map",
    "BaseType",
    "ClusterJewel",
];
const POE2_EXCHANGE: &[&str] = &[
    "Currency",
    "Fragments",
    "Essences",
    "Runes",
    "Ritual",
    "Expedition",
    "Delirium",
    "Breach",
    "UncutGems",
    "LineageSupportGems",
    "SoulCores",
    "Idols",
    "Abyss",
    "Verisium",
];
const POE2_ITEMS: &[&str] = &[
    "UniqueWeapons",
    "UniqueArmours",
    "UniqueAccessories",
    "UniqueFlasks",
    "UniqueCharms",
    "UniqueJewels",
    "UniqueSanctumRelics",
    "UniqueTablets",
    "PrecursorTablets",
];

#[derive(Debug, Serialize, Deserialize, Default)]
struct CacheMeta {
    etag: Option<String>,
    last_modified: Option<String>,
    fetched_at_ms: u128,
}

struct HttpCache {
    dir: PathBuf,
    client: Client,
    base_url: String,
}

impl HttpCache {
    fn new(dir: PathBuf, base_url: String) -> Result<Self, ProviderError> {
        std::fs::create_dir_all(&dir).map_err(|error| ProviderError::Unavailable {
            provider: "poe.ninja",
            detail: format!("cache directory: {error}"),
        })?;
        let client = Client::builder()
            .timeout(TOTAL_TIMEOUT)
            .connect_timeout(CONNECT_TIMEOUT)
            .redirect(Policy::none())
            .user_agent(USER_AGENT)
            .build()
            .map_err(|error| ProviderError::Unavailable {
                provider: "poe.ninja",
                detail: error.to_string(),
            })?;
        Ok(Self {
            dir,
            client,
            base_url,
        })
    }

    fn paths(&self, key: &str) -> (PathBuf, PathBuf) {
        (
            self.dir.join(format!("{key}.json")),
            self.dir.join(format!("{key}.meta.json")),
        )
    }

    fn fresh(&self, meta: &CacheMeta) -> bool {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|value| value.as_millis())
            .unwrap_or(0);
        now.saturating_sub(meta.fetched_at_ms) < CACHE_TTL.as_millis()
    }

    fn fetch(&self, key: &str, path: &str) -> Result<Value, ProviderError> {
        let (body_path, meta_path) = self.paths(key);
        let meta: CacheMeta = std::fs::read_to_string(&meta_path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        let cached = std::fs::read_to_string(&body_path).ok();
        if cached.is_some() && self.fresh(&meta) {
            return self.parse_cached(&body_path);
        }

        let url = format!("{}{}", self.base_url, path);
        let mut request = self.client.get(&url);
        if let Some(etag) = &meta.etag {
            request = request.header(IF_NONE_MATCH, etag);
        }
        if let Some(modified) = &meta.last_modified {
            request = request.header(IF_MODIFIED_SINCE, modified);
        }
        let response = request.send().map_err(map_reqwest)?;
        let status = response.status().as_u16();
        if status == 304 && cached.is_some() {
            let mut updated = meta;
            updated.fetched_at_ms = now_ms();
            let _ = std::fs::write(&meta_path, serde_json::to_vec(&updated).unwrap_or_default());
            return self.parse_cached(&body_path);
        }
        if status == 429 {
            let retry = response
                .headers()
                .get("retry-after")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse().ok())
                .unwrap_or(60);
            return Err(ProviderError::RateLimited {
                provider: "poe.ninja",
                retry_after_secs: retry,
            });
        }
        if !(200..300).contains(&status) {
            return Err(ProviderError::Server {
                provider: "poe.ninja",
                status,
            });
        }
        let etag = response
            .headers()
            .get(ETAG)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let last_modified = response
            .headers()
            .get(LAST_MODIFIED)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = read_limited(response)?;
        std::fs::write(&body_path, &body).map_err(|error| ProviderError::Unavailable {
            provider: "poe.ninja",
            detail: format!("cache write: {error}"),
        })?;
        let meta = CacheMeta {
            etag,
            last_modified,
            fetched_at_ms: now_ms(),
        };
        let _ = std::fs::write(&meta_path, serde_json::to_vec(&meta).unwrap_or_default());
        serde_json::from_str(&body).map_err(|error| ProviderError::Malformed {
            provider: "poe.ninja",
            detail: error.to_string(),
        })
    }

    fn parse_cached(&self, path: &PathBuf) -> Result<Value, ProviderError> {
        let text = std::fs::read_to_string(path).map_err(|error| ProviderError::Unavailable {
            provider: "poe.ninja",
            detail: format!("cache read: {error}"),
        })?;
        serde_json::from_str(&text).map_err(|error| ProviderError::Malformed {
            provider: "poe.ninja",
            detail: error.to_string(),
        })
    }
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis())
        .unwrap_or(0)
}

fn map_reqwest(error: reqwest::Error) -> ProviderError {
    if error.is_timeout() {
        ProviderError::Timeout {
            provider: "poe.ninja",
        }
    } else {
        ProviderError::Unavailable {
            provider: "poe.ninja",
            detail: error.to_string(),
        }
    }
}

fn read_limited(response: Response) -> Result<String, ProviderError> {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_BODY_BYTES)
    {
        return Err(ProviderError::Malformed {
            provider: "poe.ninja",
            detail: "response too large".to_owned(),
        });
    }
    let mut body = String::new();
    response
        .take(MAX_BODY_BYTES + 1)
        .read_to_string(&mut body)
        .map_err(|error| ProviderError::Unavailable {
            provider: "poe.ninja",
            detail: error.to_string(),
        })?;
    if body.len() as u64 > MAX_BODY_BYTES {
        return Err(ProviderError::Malformed {
            provider: "poe.ninja",
            detail: "response too large".to_owned(),
        });
    }
    Ok(body)
}

pub struct PoeNinjaProvider {
    game: Game,
    league: Option<String>,
    cache_dir: PathBuf,
    base_url: String,
}

impl PoeNinjaProvider {
    pub fn new(game: Game, league: Option<String>) -> Self {
        let cache_dir = paths::data_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("cache")
            .join("poe-ninja");
        Self {
            game,
            league,
            cache_dir,
            base_url: "https://poe.ninja".to_owned(),
        }
    }

    #[cfg(test)]
    pub fn with_base(mut self, base_url: String, cache_dir: PathBuf) -> Self {
        self.base_url = base_url;
        self.cache_dir = cache_dir;
        self
    }

    fn cache(&self) -> Result<HttpCache, ProviderError> {
        HttpCache::new(self.cache_dir.clone(), self.base_url.clone())
    }

    fn resolve_league(&self, requested: Option<&str>) -> Result<String, ProviderError> {
        if let Some(league) = requested {
            return Ok(league.to_owned());
        }
        if let Some(league) = &self.league {
            return Ok(league.clone());
        }
        let cache = self.cache()?;
        let value = cache.fetch(
            &format!("{}-leagues", self.game.as_str()),
            &format!("/{}/api/economy/leagues", self.game.as_str()),
        )?;
        value
            .as_array()
            .and_then(|rows| rows.first())
            .and_then(|row| row.get("id"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| ProviderError::Malformed {
                provider: "poe.ninja",
                detail: "no leagues".to_owned(),
            })
    }
}

impl PriceProvider for PoeNinjaProvider {
    fn load_prices(&self, request: &LoadRequest) -> Result<PriceData, ProviderError> {
        let league = self.resolve_league(request.league.as_deref())?;
        let cache = self.cache()?;
        let game = self.game.as_str();
        let league_query = url_escape(&league);
        let (exchange, items) = match self.game {
            Game::Poe1 => (POE1_EXCHANGE, POE1_ITEMS),
            Game::Poe2 => (POE2_EXCHANGE, POE2_ITEMS),
        };
        let mut prices = BTreeMap::new();
        let mut rate = None;
        for (index, kind) in exchange.iter().enumerate() {
            let path = format!(
                "/{game}/api/economy/exchange/current/overview?league={league_query}&type={kind}"
            );
            let value = cache.fetch(&format!("{game}-exchange-{index}-{kind}"), &path)?;
            let core = value.get("core");
            let primary = core
                .and_then(|core| core.get("primary"))
                .and_then(Value::as_str);
            let metadata: BTreeMap<String, String> = value
                .get("items")
                .and_then(Value::as_array)
                .map(|rows| {
                    rows.iter()
                        .filter_map(|row| {
                            Some((
                                row.get("id")?.as_str()?.to_owned(),
                                row.get("name")?.as_str()?.to_owned(),
                            ))
                        })
                        .collect()
                })
                .unwrap_or_default();
            let lines = value
                .get("lines")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if *kind == "Currency" {
                let divine = lines
                    .iter()
                    .find(|line| line.get("id").and_then(Value::as_str) == Some("divine"));
                let chaos = lines
                    .iter()
                    .find(|line| line.get("id").and_then(Value::as_str) == Some("chaos"));
                rate = match primary {
                    Some("divine") => core
                        .and_then(|core| core.get("rates"))
                        .and_then(|rates| rates.get("chaos"))
                        .and_then(Value::as_f64),
                    Some("chaos") => divine
                        .and_then(|line| line.get("primaryValue"))
                        .and_then(Value::as_f64),
                    _ => {
                        let divine_value = divine
                            .and_then(|line| line.get("primaryValue"))
                            .and_then(Value::as_f64);
                        let chaos_value = chaos
                            .and_then(|line| line.get("primaryValue"))
                            .and_then(Value::as_f64);
                        match (divine_value, chaos_value) {
                            (Some(divine), Some(chaos)) if chaos > 0.0 => Some(divine / chaos),
                            _ => None,
                        }
                    }
                };
            }
            let rate_for_items = rate;
            for line in lines {
                let Some(id) = line.get("id").and_then(Value::as_str) else {
                    continue;
                };
                let Some(name) = metadata.get(id) else {
                    continue;
                };
                let Some(primary_value) = line.get("primaryValue").and_then(Value::as_f64) else {
                    continue;
                };
                let chaos_price = match primary {
                    Some("divine") => rate_for_items.unwrap_or(1.0) * primary_value,
                    _ => primary_value,
                };
                if chaos_price > 0.0 {
                    prices.insert(normalise(name), chaos_price);
                }
            }
        }
        for (index, kind) in items.iter().enumerate() {
            let path = format!(
                "/{game}/api/economy/stash/current/item/overview?league={league_query}&type={kind}"
            );
            let value = cache.fetch(&format!("{game}-items-{index}-{kind}"), &path)?;
            let lines = value
                .get("lines")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let category_prices: Vec<f64> = lines
                .iter()
                .filter_map(|line| {
                    line.get("chaosValue").and_then(Value::as_f64).or_else(|| {
                        let primary = line.get("primaryValue")?.as_f64()?;
                        Some(primary * rate?)
                    })
                })
                .collect();
            let median = median_of(&category_prices);
            for line in lines {
                let Some(name) = line.get("name").and_then(Value::as_str) else {
                    continue;
                };
                let price = line.get("chaosValue").and_then(Value::as_f64).or_else(|| {
                    let primary = line.get("primaryValue")?.as_f64()?;
                    Some(primary * rate?)
                });
                let listings = line.get("listingCount").and_then(Value::as_u64);
                if let Some(price) = price
                    && price > 0.0
                    && plausible_price(price, median, listings)
                {
                    prices.insert(normalise(name), price);
                }
            }
        }
        let rate = rate.ok_or_else(|| ProviderError::Malformed {
            provider: "poe.ninja",
            detail: "divine rate missing".to_owned(),
        })?;
        tracing::info!(
            game = %self.game,
            league = %league,
            prices = prices.len(),
            chaos_per_divine = rate,
            "poe.ninja prices loaded"
        );
        let _ = request;
        Ok(PriceData {
            chaos_per_divine: rate,
            prices,
        })
    }
}

fn median_of(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    Some(sorted[sorted.len() / 2])
}

/// Q8: a single-listing price more than 10x the category median is a garbage listing.
pub fn plausible_price(price: f64, median: Option<f64>, listings: Option<u64>) -> bool {
    match (median, listings) {
        (Some(median), Some(1)) if median > 0.0 => price <= median * 10.0,
        _ => true,
    }
}

pub fn normalise(name: &str) -> String {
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

fn url_escape(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_normalised_like_the_stash_provider() {
        assert_eq!(normalise("Divine Orb"), "divine-orb");
        assert_eq!(normalise("Rogue's Marker"), "rogue-s-marker");
        assert_eq!(normalise("Thunderstorm - 20/0"), "thunderstorm-20-0");
    }

    #[test]
    fn cache_ttl_is_at_least_five_minutes() {
        let dir = tempfile::tempdir().unwrap();
        let cache = HttpCache::new(
            dir.path().to_path_buf(),
            "http://example.invalid".to_owned(),
        )
        .unwrap();
        let fresh = CacheMeta {
            etag: Some("\"v1\"".to_owned()),
            last_modified: None,
            fetched_at_ms: now_ms(),
        };
        assert!(cache.fresh(&fresh));
        let stale = CacheMeta {
            fetched_at_ms: now_ms().saturating_sub(CACHE_TTL.as_millis() + 1),
            ..fresh
        };
        assert!(!cache.fresh(&stale));
        assert!(CACHE_TTL >= Duration::from_secs(300));
    }

    #[test]
    fn a_request_league_overrides_the_first_ninja_league_without_fetching() {
        use std::sync::mpsc;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let dir = tempfile::tempdir().unwrap();
        let (ready_tx, ready_rx) = mpsc::channel();
        let (stop_tx, stop_rx) = mpsc::channel();
        let handle = std::thread::spawn(move || {
            let runtime = tokio::runtime::Runtime::new().unwrap();
            let (uri, server) = runtime.block_on(async {
                let server = MockServer::start().await;
                Mock::given(method("GET"))
                    .and(path("/poe1/api/economy/leagues"))
                    .respond_with(
                        ResponseTemplate::new(200).set_body_string("[{\"id\":\"Allflame\"}]"),
                    )
                    .expect(0)
                    .mount(&server)
                    .await;
                (server.uri(), server)
            });
            ready_tx.send(uri).unwrap();
            let _ = stop_rx.recv();
            runtime.block_on(async {
                server.verify().await;
            });
        });
        let uri = ready_rx.recv().unwrap();
        let provider =
            PoeNinjaProvider::new(Game::Poe1, None).with_base(uri, dir.path().to_path_buf());
        assert_eq!(
            provider
                .resolve_league(Some("TestLeague"))
                .expect("explicit league"),
            "TestLeague"
        );
        let _ = stop_tx.send(());
        handle.join().unwrap();
    }

    #[test]
    fn single_listing_outliers_are_rejected() {
        assert!(!plausible_price(1_000.0, Some(10.0), Some(1)));
        assert!(plausible_price(50.0, Some(10.0), Some(1)));
        assert!(plausible_price(1_000.0, Some(10.0), Some(2)));
    }

    #[test]
    fn league_queries_are_escaped() {
        assert_eq!(url_escape("Forbidden Rites"), "Forbidden%20Rites");
    }

    #[test]
    fn a_304_reuses_the_cached_body_and_sends_if_none_match() {
        use std::sync::mpsc;
        use wiremock::matchers::{header, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("key.json"), r#"{"ok":true}"#).unwrap();
        std::fs::write(
            dir.path().join("key.meta.json"),
            r#"{"etag":"\"v1\"","last_modified":null,"fetched_at_ms":0}"#,
        )
        .unwrap();

        let (ready_tx, ready_rx) = mpsc::channel();
        let (stop_tx, stop_rx) = mpsc::channel();
        let handle = std::thread::spawn(move || {
            let runtime = tokio::runtime::Runtime::new().unwrap();
            let (uri, server) = runtime.block_on(async {
                let server = MockServer::start().await;
                Mock::given(method("GET"))
                    .and(path("/thing"))
                    .and(header("if-none-match", "\"v1\""))
                    .respond_with(ResponseTemplate::new(304))
                    .mount(&server)
                    .await;
                (server.uri(), server)
            });
            ready_tx.send(uri).unwrap();
            let _ = stop_rx.recv();
            drop(server);
        });
        let uri = ready_rx.recv().unwrap();
        let cache = HttpCache::new(dir.path().to_path_buf(), uri).unwrap();
        let value = cache.fetch("key", "/thing").expect("304 uses cache");
        assert_eq!(value["ok"], true);
        let meta = std::fs::read_to_string(dir.path().join("key.meta.json")).unwrap();
        let meta: CacheMeta = serde_json::from_str(&meta).unwrap();
        assert!(
            meta.fetched_at_ms > 0,
            "304 must refresh the cache timestamp"
        );
        let _ = stop_tx.send(());
        handle.join().unwrap();
    }
}
