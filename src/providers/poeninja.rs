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

use sha2::{Digest, Sha256};

use crate::errors::{CONNECT_TIMEOUT, TOTAL_TIMEOUT};
use crate::history::{HistoryParseError, HistoryRequest, PriceHistory};
use crate::model::{Game, PriceData, PriceHistoryMarket, PriceHistoryRef, StashItem};
use crate::paths;

use super::{LoadRequest, PriceHistoryProvider, PriceProvider, ProviderError};

pub const CACHE_TTL: Duration = Duration::from_secs(300);
pub const MAX_BODY_BYTES: u64 = 8 * 1024 * 1024;
pub const USER_AGENT: &str = "wealthytui/0.1 (local Path of Exile wealth viewer)";

const POE1_EXCHANGE: &[&str] = &[
    "Currency",
    "Fragment",
    "Runegraft",
    "AllflameEmber",
    "Tattoo",
    "Omen",
    "DjinnCoin",
    "Ducat",
    "EnshroudingCrystal",
    "DivinationCard",
    "Artifact",
    "Oil",
    "DeliriumOrb",
    "Scarab",
    "Astrolabe",
    "Fossil",
    "Resonator",
    "Essence",
];
const POE1_ITEMS: &[&str] = &[
    "Wombgift",
    "Corpse",
    "Incubator",
    "UniqueWeapon",
    "UniqueArmour",
    "UniqueAccessory",
    "UniqueFlask",
    "UniqueJewel",
    "ForbiddenJewel",
    "ShrineBelt",
    "UniqueTincture",
    "UniqueRelic",
    "SkillGem",
    "ImbuedGem",
    "ClusterJewel",
    "Map",
    "BlightedMap",
    "BlightRavagedMap",
    "UniqueMap",
    "ValdoMap",
    "Invitation",
    "Memory",
    "IncursionTemple",
    "ScryingOrb",
    "BaseType",
    "Flask",
    "Beast",
    "Vial",
];
/// The docs expose a stash-based currency overview for Path of Exile 1 only.
const POE1_STASH_CURRENCY: &[&str] = &["Currency", "Fragment"];
const POE2_EXCHANGE: &[&str] = &[
    "Currency",
    "Fragments",
    "Abyss",
    "UncutGems",
    "LineageSupportGems",
    "Essences",
    "SoulCores",
    "Idols",
    "Runes",
    "Ritual",
    "Expedition",
    "Delirium",
    "Breach",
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
        let base_url = std::env::var("WEALTHYTUI_POENINJA_BASE_URL")
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "https://poe.ninja".to_owned());
        Self {
            game,
            league,
            cache_dir,
            base_url,
        }
    }

    #[cfg(test)]
    pub fn with_base(mut self, base_url: String, cache_dir: PathBuf) -> Self {
        self.base_url = base_url;
        self.cache_dir = cache_dir;
        self
    }

    /// Recover history metadata from the last overview responses on disk.
    ///
    /// This is a compatibility bridge for databases created before history metadata existed: the
    /// app can already have a snapshot and a populated overview cache, but no `price_history_refs`
    /// rows. It reads only local cache files, makes no network requests, and is a no-op when the
    /// cache is missing. A later sync replaces the recovered values with fresh ones.
    pub fn cached_history_refs(&self, items: &[StashItem]) -> BTreeMap<String, PriceHistoryRef> {
        let mut out = BTreeMap::new();
        if items.is_empty() {
            return out;
        }
        let mut wanted = std::collections::BTreeSet::new();
        for item in items {
            wanted.insert(normalise(&item.name));
            let base = item.name.split(" - ").next().unwrap_or(&item.name);
            wanted.insert(normalise(base));
        }
        let Ok(entries) = std::fs::read_dir(&self.cache_dir) else {
            return out;
        };
        let prefix = self.game.as_str();
        let mut files: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| {
                        name.starts_with(prefix)
                            && name.ends_with(".json")
                            && !name.ends_with(".meta.json")
                    })
            })
            .collect();
        // Exchange metadata wins over stash-currency fallback and item lines if the same display
        // name appears in more than one overview.
        files.sort_by_key(|path| {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            if name.contains("-exchange-") {
                0
            } else if name.contains("-stash-currency-") {
                1
            } else {
                2
            }
        });
        for path in files {
            let Some((kind, type_name)) = cached_file_kind(&path, prefix) else {
                continue;
            };
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(value) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            match kind {
                CachedKind::Exchange => {
                    for row in value
                        .get("items")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                    {
                        let Some(name) = row.get("name").and_then(Value::as_str) else {
                            continue;
                        };
                        let Some(details_id) = row.get("detailsId").and_then(Value::as_str) else {
                            continue;
                        };
                        insert_cached_ref(
                            &mut out,
                            &wanted,
                            name,
                            PriceHistoryMarket::Exchange {
                                details_id: details_id.to_owned(),
                                type_name: type_name.clone(),
                            },
                            row.get("image")
                                .and_then(Value::as_str)
                                .and_then(poecdn_url),
                        );
                    }
                }
                CachedKind::StashCurrency => {
                    for row in value
                        .get("lines")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                    {
                        let Some(name) = row.get("currencyTypeName").and_then(Value::as_str) else {
                            continue;
                        };
                        let Some(details_id) = row.get("detailsId").and_then(Value::as_str) else {
                            continue;
                        };
                        insert_cached_ref(
                            &mut out,
                            &wanted,
                            name,
                            PriceHistoryMarket::Exchange {
                                details_id: details_id.to_owned(),
                                type_name: type_name.clone(),
                            },
                            None,
                        );
                    }
                }
                CachedKind::Item => {
                    for line in value
                        .get("lines")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                    {
                        let Some(name) = line.get("name").and_then(Value::as_str) else {
                            continue;
                        };
                        let market =
                            match self.game {
                                Game::Poe1 => line.get("detailsId").and_then(Value::as_str).map(
                                    |details_id| PriceHistoryMarket::Poe1Item {
                                        details_id: details_id.to_owned(),
                                        type_name: type_name.clone(),
                                    },
                                ),
                                Game::Poe2 => line.get("id").and_then(Value::as_i64).map(|id| {
                                    PriceHistoryMarket::Poe2Item {
                                        id,
                                        type_name: type_name.clone(),
                                    }
                                }),
                            };
                        let Some(market) = market else {
                            continue;
                        };
                        insert_cached_ref(
                            &mut out,
                            &wanted,
                            name,
                            market,
                            line.get("icon")
                                .and_then(Value::as_str)
                                .and_then(poecdn_url),
                        );
                    }
                }
            }
            if wanted.iter().all(|name| out.contains_key(name)) {
                break;
            }
        }
        out
    }

    /// Recover one item's metadata from the overview cache. Used by `load_history` when the
    /// database predates `price_history_refs`.
    pub fn cached_history_ref(
        &self,
        request: &crate::history::HistoryRequest,
    ) -> Option<PriceHistoryRef> {
        let item = StashItem {
            name: request.item_name.clone(),
            tab: String::new(),
            category: request.category.clone(),
            quantity: 1,
            unit_price_chaos: request.unit_price_chaos,
            icon_url: None,
        };
        self.cached_history_refs(std::slice::from_ref(&item))
            .into_values()
            .next()
    }

    fn cache(&self) -> Result<HttpCache, ProviderError> {
        HttpCache::new(self.cache_dir.clone(), self.base_url.clone())
    }

    /// The current league ids from poe.ninja's public list. Cached like every other overview.
    pub fn leagues(&self) -> Result<Vec<String>, ProviderError> {
        let cache = self.cache()?;
        let value = cache.fetch(
            &format!("{}-leagues", self.game.as_str()),
            &format!("/{}/api/economy/leagues", self.game.as_str()),
        )?;
        parse_league_ids(&value)
    }

    fn resolve_league(&self, requested: Option<&str>) -> Result<String, ProviderError> {
        if let Some(league) = requested {
            return Ok(league.to_owned());
        }
        if let Some(league) = &self.league {
            return Ok(league.clone());
        }
        self.leagues()?
            .into_iter()
            .next()
            .ok_or_else(|| ProviderError::Malformed {
                provider: "poe.ninja",
                detail: "no leagues".to_owned(),
            })
    }
}

fn parse_league_ids(value: &Value) -> Result<Vec<String>, ProviderError> {
    let rows = value.as_array().ok_or_else(|| ProviderError::Malformed {
        provider: "poe.ninja",
        detail: "leagues response is not a list".to_owned(),
    })?;
    let ids: Vec<String> = rows
        .iter()
        .filter_map(|row| row.get("id").and_then(Value::as_str).map(str::to_owned))
        .collect();
    if ids.is_empty() {
        return Err(ProviderError::Malformed {
            provider: "poe.ninja",
            detail: "no leagues".to_owned(),
        });
    }
    Ok(ids)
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
        let mut history: BTreeMap<String, PriceHistoryRef> = BTreeMap::new();
        let mut categories: BTreeMap<String, String> = BTreeMap::new();
        let mut rate = None;
        let mut item_primary: Option<String> = None;
        for (index, kind) in exchange.iter().enumerate() {
            let path = format!(
                "/{game}/api/economy/exchange/current/overview?league={league_query}&type={kind}"
            );
            let cache_key = format!("{game}-exchange-{index}-{kind}");
            let fetched = if *kind == "Currency" {
                fetch_with_one_retry(&cache, &cache_key, &path)
            } else {
                cache.fetch(&cache_key, &path)
            };
            let value = match fetched {
                Ok(value) => value,
                Err(error) if *kind != "Currency" && category_error_can_skip(&error) => {
                    tracing::warn!(
                        category = %kind,
                        error = %error,
                        "poe.ninja exchange category failed; keeping fallback prices"
                    );
                    continue;
                }
                Err(error) => return Err(error),
            };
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
            let item_details: BTreeMap<String, (String, Option<String>)> = value
                .get("items")
                .and_then(Value::as_array)
                .map(|rows| {
                    rows.iter()
                        .filter_map(|row| {
                            Some((
                                row.get("id")?.as_str()?.to_owned(),
                                (
                                    row.get("detailsId")?.as_str()?.to_owned(),
                                    row.get("image")
                                        .and_then(Value::as_str)
                                        .and_then(poecdn_url),
                                ),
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
                item_primary = primary.map(str::to_owned);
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
                categories
                    .entry(normalise(name))
                    .or_insert_with(|| category_label(kind));
                if let Some((details_id, icon_url)) = item_details.get(id) {
                    history.entry(normalise(name)).or_insert(PriceHistoryRef {
                        market: PriceHistoryMarket::Exchange {
                            details_id: details_id.clone(),
                            type_name: (*kind).to_owned(),
                        },
                        icon_url: icon_url.clone(),
                    });
                }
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
        if self.game == Game::Poe1 {
            for (index, kind) in POE1_STASH_CURRENCY.iter().enumerate() {
                let path = format!(
                    "/poe1/api/economy/stash/current/currency/overview?league={league_query}&type={kind}"
                );
                let value = match cache.fetch(&format!("poe1-stash-currency-{index}-{kind}"), &path)
                {
                    Ok(value) => value,
                    Err(error) if category_error_can_skip(&error) => {
                        tracing::warn!(
                            category = %kind,
                            error = %error,
                            "poe.ninja stash-currency category failed; keeping exchange prices"
                        );
                        continue;
                    }
                    Err(error) => return Err(error),
                };
                let icons: BTreeMap<String, Option<String>> = value
                    .get("currencyDetails")
                    .and_then(Value::as_array)
                    .map(|rows| {
                        rows.iter()
                            .filter_map(|row| {
                                Some((
                                    row.get("name")?.as_str()?.to_owned(),
                                    row.get("icon").and_then(Value::as_str).and_then(poecdn_url),
                                ))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                for line in value
                    .get("lines")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let Some(name) = line.get("currencyTypeName").and_then(Value::as_str) else {
                        continue;
                    };
                    categories
                        .entry(normalise(name))
                        .or_insert_with(|| category_label(kind));
                    if let Some(details_id) = line.get("detailsId").and_then(Value::as_str) {
                        history.entry(normalise(name)).or_insert(PriceHistoryRef {
                            market: PriceHistoryMarket::Exchange {
                                details_id: details_id.to_owned(),
                                type_name: (*kind).to_owned(),
                            },
                            icon_url: icons.get(name).cloned().flatten(),
                        });
                    }
                    let Some(value) = line.get("chaosEquivalent").and_then(Value::as_f64) else {
                        continue;
                    };
                    if value > 0.0 {
                        // Exchange values stay authoritative for the divine rate and known names.
                        // The stash-currency methodology can differ materially (observed 321.5c vs
                        // 411.2c for a Divine Orb), so use it only to fill names the exchange lacks.
                        prices.entry(normalise(name)).or_insert(value);
                    }
                }
            }
        }
        for (index, kind) in items.iter().enumerate() {
            let path = format!(
                "/{game}/api/economy/stash/current/item/overview?league={league_query}&type={kind}"
            );
            let value = match cache.fetch(&format!("{game}-items-{index}-{kind}"), &path) {
                Ok(value) => value,
                Err(error) if category_error_can_skip(&error) => {
                    tracing::warn!(
                        category = %kind,
                        error = %error,
                        "poe.ninja item category failed; keeping fallback prices"
                    );
                    continue;
                }
                Err(error) => return Err(error),
            };
            let lines = value
                .get("lines")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let category_prices: Vec<f64> = lines
                .iter()
                .filter_map(|line| item_chaos_price(line, item_primary.as_deref(), rate))
                .collect();
            let median = median_of(&category_prices);
            for line in lines {
                let Some(name) = line.get("name").and_then(Value::as_str) else {
                    continue;
                };
                categories
                    .entry(normalise(name))
                    .or_insert_with(|| category_label(kind));
                let icon_url = line
                    .get("icon")
                    .and_then(Value::as_str)
                    .and_then(poecdn_url);
                let market = match self.game {
                    Game::Poe1 => line
                        .get("detailsId")
                        .and_then(Value::as_str)
                        .map(|details_id| PriceHistoryMarket::Poe1Item {
                            details_id: details_id.to_owned(),
                            type_name: (*kind).to_owned(),
                        }),
                    Game::Poe2 => line.get("id").and_then(Value::as_i64).map(|id| {
                        PriceHistoryMarket::Poe2Item {
                            id,
                            type_name: (*kind).to_owned(),
                        }
                    }),
                };
                if let Some(market) = market {
                    history
                        .entry(normalise(name))
                        .or_insert(PriceHistoryRef { market, icon_url });
                }
                let price = item_chaos_price(&line, item_primary.as_deref(), rate);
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
            history,
            categories,
        })
    }
}

impl PriceHistoryProvider for PoeNinjaProvider {
    fn name(&self) -> &'static str {
        "poe.ninja"
    }

    fn load_history(&self, request: &HistoryRequest) -> Result<PriceHistory, ProviderError> {
        // New snapshots carry the ref from the sync. An older database may not; recover it from
        // the last overview cache before giving up.
        let recovered = if request.reference.is_none() {
            self.cached_history_ref(request)
        } else {
            None
        };
        let reference =
            recovered
                .as_ref()
                .or(request.reference.as_ref())
                .ok_or(ProviderError::NoHistory {
                    provider: "poe.ninja",
                })?;
        let league_query = url_escape(&request.league);
        let game = request.game.as_str();
        let (path, kind) = match &reference.market {
            PriceHistoryMarket::Exchange {
                details_id,
                type_name,
            } => (
                format!(
                    "/{game}/api/economy/exchange/current/details?league={league_query}&type={}&id={}",
                    url_escape(type_name),
                    url_escape(details_id)
                ),
                "exchange",
            ),
            PriceHistoryMarket::Poe1Item {
                details_id,
                type_name,
            } if request.game == Game::Poe1 => (
                format!(
                    "/poe1/api/economy/stash/current/item/details?league={league_query}&type={}&id={}",
                    url_escape(type_name),
                    url_escape(details_id)
                ),
                "poe1-item",
            ),
            PriceHistoryMarket::Poe2Item { id, type_name } if request.game == Game::Poe2 => (
                format!(
                    "/poe2/api/economy/stash/current/item/history?league={league_query}&type={}&id={id}",
                    url_escape(type_name)
                ),
                "poe2-item",
            ),
            _ => {
                return Err(ProviderError::NoHistory {
                    provider: "poe.ninja",
                });
            }
        };
        let cache = self.cache()?;
        let key = history_cache_key(request, kind);
        let value = match cache.fetch(&key, &path) {
            Ok(value) => value,
            Err(ProviderError::Server { status, .. }) if status == 400 || status == 404 => {
                // A missing item or a string id where PoE 2 expects a number: both mean "no
                // history for this row", not a market outage.
                return Err(ProviderError::NoHistory {
                    provider: "poe.ninja",
                });
            }
            Err(error) => return Err(error),
        };
        let parsed = match &reference.market {
            PriceHistoryMarket::Exchange { .. } => crate::history::parse_exchange_details(
                &value,
                &request.item_name,
                request.chaos_per_divine,
            ),
            PriceHistoryMarket::Poe1Item { .. } => crate::history::parse_poe1_item_details(
                &value,
                &request.item_name,
                request.now,
                request.chaos_per_divine,
            ),
            PriceHistoryMarket::Poe2Item { .. } => crate::history::parse_poe2_item_history(
                &value,
                &request.item_name,
                reference.icon_url.clone(),
                request.now,
                request.chaos_per_divine,
            ),
        };
        parsed.map_err(|error| match error {
            HistoryParseError::NoPoints => ProviderError::NoHistory {
                provider: "poe.ninja",
            },
            HistoryParseError::Malformed(detail) => ProviderError::Malformed {
                provider: "poe.ninja",
                detail,
            },
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CachedKind {
    Exchange,
    StashCurrency,
    Item,
}

/// `poe1-exchange-0-Currency.json` -> `(Exchange, "Currency")`.
fn cached_file_kind(path: &std::path::Path, prefix: &str) -> Option<(CachedKind, String)> {
    let name = path.file_name()?.to_str()?;
    let stem = name
        .strip_prefix(prefix)?
        .strip_prefix('-')?
        .strip_suffix(".json")?;
    let type_name = stem.rsplit('-').next()?.to_owned();
    let kind = if stem.starts_with("exchange-") {
        CachedKind::Exchange
    } else if stem.starts_with("stash-currency-") {
        CachedKind::StashCurrency
    } else if stem.starts_with("items-") {
        CachedKind::Item
    } else {
        return None;
    };
    Some((kind, type_name))
}

fn insert_cached_ref(
    out: &mut BTreeMap<String, PriceHistoryRef>,
    wanted: &std::collections::BTreeSet<String>,
    name: &str,
    market: PriceHistoryMarket,
    icon_url: Option<String>,
) {
    let key = normalise(name);
    if wanted.contains(&key) && !out.contains_key(&key) {
        out.insert(key, PriceHistoryRef { market, icon_url });
    }
}

fn history_cache_key(request: &HistoryRequest, kind: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(kind.as_bytes());
    hasher.update(b"|");
    hasher.update(request.cache_key().as_bytes());
    let digest = hasher.finalize();
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("history-{kind}-{hex}")
}

/// PoE 1 item lines carry `chaosValue` (and `divineValue`); PoE 2 lines carry `primaryValue` in the
/// league's primary reference currency. Only multiply when that primary is divine.
/// The divine rate comes from the Currency exchange. A single transient 5xx there would otherwise
/// fail the whole sync; retry it once after a short pause. Other categories are skipped instead.
fn fetch_with_one_retry(cache: &HttpCache, key: &str, path: &str) -> Result<Value, ProviderError> {
    match cache.fetch(key, path) {
        Err(ProviderError::Server { status, .. }) if (500..600).contains(&status) => {
            tracing::warn!(status, "poe.ninja currency exchange failed; retrying once");
            std::thread::sleep(Duration::from_millis(250));
            cache.fetch(key, path)
        }
        other => other,
    }
}

/// A single category can be missing/renamed or transiently fail. Keep the rest of the market and
/// let the stash provider's own prices cover the affected items. The Currency exchange is special:
/// without it there is no divine rate, so its errors stay fatal.
fn category_error_can_skip(error: &ProviderError) -> bool {
    matches!(
        error,
        ProviderError::Server { .. }
            | ProviderError::RateLimited { .. }
            | ProviderError::Timeout { .. }
            | ProviderError::Malformed { .. }
            | ProviderError::Empty { .. }
            | ProviderError::NoTrackedTabs { .. }
            | ProviderError::Unavailable { .. }
    )
}

fn item_chaos_price(
    line: &Value,
    primary: Option<&str>,
    chaos_per_divine: Option<f64>,
) -> Option<f64> {
    if let Some(chaos) = line.get("chaosValue").and_then(Value::as_f64) {
        return Some(chaos);
    }
    if let Some(divine) = line.get("divineValue").and_then(Value::as_f64)
        && let Some(rate) = chaos_per_divine
    {
        return Some(divine * rate);
    }
    let value = line.get("primaryValue").and_then(Value::as_f64)?;
    match primary {
        Some("divine") => Some(value * chaos_per_divine.unwrap_or(1.0)),
        _ => Some(value),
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
    crate::model::normalise_name(name)
}

/// Human-readable economy category for a poe.ninja overview `type` key.
pub fn category_label(kind: &str) -> String {
    match kind {
        "Currency" => "Currency",
        "Fragment" | "Fragments" => "Fragments",
        "Runegraft" | "Runegrafts" => "Runegrafts",
        "AllflameEmber" => "Allflame Embers",
        "Tattoo" | "Tattoos" => "Tattoos",
        "Omen" | "Omens" => "Omens",
        "DjinnCoin" => "Djinn Coins",
        "Ducat" => "Ducats",
        "EnshroudingCrystal" => "Enshrouding Crystals",
        "DivinationCard" | "DivinationCards" => "Divination Cards",
        "Artifact" | "Artifacts" => "Artifacts",
        "Oil" | "Oils" => "Oils",
        "DeliriumOrb" | "Delirium" => "Delirium Orbs",
        "Scarab" | "Scarabs" => "Scarabs",
        "Astrolabe" | "Astrolabes" => "Astrolabes",
        "Fossil" | "Fossils" => "Fossils",
        "Resonator" | "Resonators" => "Resonators",
        "Essence" | "Essences" => "Essences",
        "Abyss" => "Abyss",
        "UncutGems" => "Uncut Gems",
        "LineageSupportGems" => "Lineage Support Gems",
        "SoulCores" => "Soul Cores",
        "Idols" => "Idols",
        "Runes" => "Runes",
        "Ritual" => "Ritual",
        "Expedition" => "Expedition",
        "Breach" => "Breach",
        "Verisium" => "Verisium",
        "Wombgift" => "Wombgifts",
        "Corpse" | "Corpses" => "Corpses",
        "Incubator" | "Incubators" => "Incubators",
        "UniqueWeapon" | "UniqueWeapons" => "Unique Weapons",
        "UniqueArmour" | "UniqueArmours" => "Unique Armours",
        "UniqueAccessory" | "UniqueAccessories" => "Unique Accessories",
        "UniqueFlask" | "UniqueFlasks" => "Unique Flasks",
        "UniqueJewel" | "UniqueJewels" => "Unique Jewels",
        "UniqueCharm" | "UniqueCharms" => "Unique Charms",
        "ForbiddenJewel" | "ForbiddenJewels" => "Forbidden Jewels",
        "ShrineBelt" | "ShrineBelts" => "Shrine Belts",
        "UniqueTincture" | "UniqueTinctures" => "Unique Tinctures",
        "UniqueRelic" | "UniqueRelics" => "Unique Relics",
        "SkillGem" | "SkillGems" => "Skill Gems",
        "ImbuedGem" | "ImbuedGems" => "Imbued Gems",
        "ClusterJewel" | "ClusterJewels" => "Cluster Jewels",
        "Map" | "Maps" => "Maps",
        "BlightedMap" | "BlightedMaps" => "Blighted Maps",
        "BlightRavagedMap" => "Blight-Ravaged Maps",
        "UniqueMap" | "UniqueMaps" => "Unique Maps",
        "ValdoMap" => "Valdo's Maps",
        "Invitation" | "Invitations" => "Invitations",
        "Memory" | "Memories" => "Memories",
        "IncursionTemple" | "IncursionTemples" => "Incursion Temples",
        "ScryingOrb" | "ScryingOrbs" => "Scrying Orbs",
        "BaseType" | "BaseTypes" => "Base Types",
        "Flask" | "Flasks" => "Flasks",
        "Beast" | "Beasts" => "Beasts",
        "Vial" | "Vials" => "Vials",
        "UniqueSanctumRelics" => "Unique Sanctum Relics",
        "UniqueTablets" => "Unique Tablets",
        "PrecursorTablets" => "Precursor Tablets",
        other => other,
    }
    .to_owned()
}

/// poe.ninja returns item images as absolute URLs and exchange images as `/gen/image/...`.
fn poecdn_url(value: &str) -> Option<String> {
    if value.starts_with("https://") {
        Some(value.to_owned())
    } else if value.starts_with('/') {
        Some(format!("https://web.poecdn.com{value}"))
    } else if value.is_empty() {
        None
    } else {
        Some(value.to_owned())
    }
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
    use wiremock::{Request, ResponseTemplate};

    #[test]
    fn names_are_normalised_like_the_stash_provider() {
        assert_eq!(normalise("Divine Orb"), "divine-orb");
        assert_eq!(normalise("Rogue's Marker"), "rogue-s-marker");
        assert_eq!(normalise("Thunderstorm - 20/0"), "thunderstorm-20-0");
    }

    #[test]
    fn league_ids_are_read_from_the_public_list() {
        let value = serde_json::json!([
            {"id": "Forbidden Rites", "name": "Forbidden Rites"},
            {"id": "Standard", "name": "Standard"}
        ]);
        assert_eq!(
            parse_league_ids(&value).unwrap(),
            vec!["Forbidden Rites".to_owned(), "Standard".to_owned()]
        );
        assert!(parse_league_ids(&serde_json::json!([])).is_err());
        assert!(parse_league_ids(&serde_json::json!({"id": "x"})).is_err());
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
    fn documented_categories_and_poe1_stash_currency_are_used() {
        use std::sync::{Arc, Mutex};
        use wiremock::matchers::method;
        use wiremock::{Mock, MockServer};

        fn run(game: Game) -> (PriceData, Vec<String>) {
            let dir = tempfile::tempdir().unwrap();
            let requests = Arc::new(Mutex::new(Vec::new()));
            let seen = Arc::clone(&requests);
            let (ready_tx, ready_rx) = std::sync::mpsc::channel();
            let (stop_tx, stop_rx) = std::sync::mpsc::channel();
            let handle = std::thread::spawn(move || {
                let runtime = tokio::runtime::Runtime::new().unwrap();
                let (uri, server) = runtime.block_on(async {
                    let server = MockServer::start().await;
                    Mock::given(method("GET"))
                        .respond_with(move |request: &Request| {
                            let url = request.url.to_string();
                            seen.lock().unwrap().push(url.clone());
                            let path = request.url.path();
                            let query = request.url.query().unwrap_or("");
                            let poe1 = game == Game::Poe1;
                            let body = if path.contains("/exchange/current/overview") {
                                if query.contains("type=Currency") {
                                    if poe1 {
                                        include_str!("../../tests/fixtures/poeninja/exchange_currency_poe1.json")
                                    } else {
                                        include_str!("../../tests/fixtures/poeninja/exchange_currency_poe2.json")
                                    }
                                } else {
                                    "{\"lines\":[]}"
                                }
                            } else if path.contains("/stash/current/currency/overview") {
                                if poe1 && query.contains("type=Currency") {
                                    include_str!("../../tests/fixtures/poeninja/stash_currency_poe1.json")
                                } else {
                                    "{\"lines\":[]}"
                                }
                            } else if path.contains("/stash/current/item/overview") {
                                if poe1 && query.contains("type=UniqueWeapon") {
                                    include_str!("../../tests/fixtures/poeninja/item_unique_weapon_poe1.json")
                                } else if !poe1 && query.contains("type=UniqueWeapons") {
                                    include_str!("../../tests/fixtures/poeninja/item_unique_weapon_poe2.json")
                                } else {
                                    "{\"lines\":[]}"
                                }
                            } else {
                                "[]"
                            };
                            ResponseTemplate::new(200).set_body_string(body)
                        })
                        .mount(&server)
                        .await;
                    (server.uri(), server)
                });
                ready_tx.send(uri).unwrap();
                let _ = stop_rx.recv();
                drop(server);
            });
            let uri = ready_rx.recv().unwrap();
            let provider =
                PoeNinjaProvider::new(game, None).with_base(uri, dir.path().to_path_buf());
            let request = LoadRequest {
                game,
                league: Some("TestLeague".to_owned()),
                seed: 1,
                tabs: None,
            };
            let prices = provider.load_prices(&request).expect("prices");
            let _ = stop_tx.send(());
            handle.join().unwrap();
            let urls = requests.lock().unwrap().clone();
            (prices, urls)
        }

        let (poe1, poe1_urls) = run(Game::Poe1);
        assert_eq!(poe1.chaos_per_divine, 399.0);
        assert_eq!(
            poe1.prices.get("divine-orb"),
            Some(&399.0),
            "exchange stays authoritative for a known currency"
        );
        assert_eq!(
            poe1.prices.get("sacred-orb"),
            Some(&50.0),
            "stash currency fills a name the exchange lacks"
        );
        assert_eq!(poe1.prices.get("doomsower"), Some(&5.0));
        assert_eq!(
            poe1.categories.get("divine-orb").map(String::as_str),
            Some("Currency")
        );
        assert_eq!(
            poe1.categories.get("doomsower").map(String::as_str),
            Some("Unique Weapons"),
            "categories come from the overview type key"
        );
        assert_eq!(
            poe1.history.get("divine-orb").unwrap().market,
            PriceHistoryMarket::Exchange {
                details_id: "divine-orb".to_owned(),
                type_name: "Currency".to_owned(),
            }
        );
        assert_eq!(
            poe1.history.get("doomsower").unwrap().market,
            PriceHistoryMarket::Poe1Item {
                details_id: "doomsower-6l".to_owned(),
                type_name: "UniqueWeapon".to_owned(),
            }
        );
        assert!(poe1_urls.iter().any(|url| url.contains("type=Runegraft")));
        assert!(
            !poe1_urls.iter().any(|url| url.contains("/details")),
            "building history metadata must not add requests"
        );
        assert!(poe1_urls.iter().any(|url| url.contains("type=Wombgift")));
        assert_eq!(
            poe1_urls
                .iter()
                .filter(|url| url.contains("/stash/current/currency/overview"))
                .count(),
            2,
            "PoE1 fetches both documented stash-currency categories"
        );

        let (poe2, poe2_urls) = run(Game::Poe2);
        assert_eq!(poe2.chaos_per_divine, 9.61);
        assert_eq!(poe2.prices.get("divine-orb"), Some(&9.61));
        assert!((poe2.prices.get("thunderstorm-20-0").copied().unwrap() - 4.805).abs() < 1e-9);
        assert_eq!(
            poe2.categories.get("thunderstorm-20-0").map(String::as_str),
            Some("Unique Weapons")
        );
        assert_eq!(
            poe2.history.get("thunderstorm-20-0").unwrap().market,
            PriceHistoryMarket::Poe2Item {
                id: 1,
                type_name: "UniqueWeapons".to_owned(),
            }
        );
        assert!(poe2_urls.iter().any(|url| url.contains("type=Abyss")));
        assert!(
            poe2_urls
                .iter()
                .any(|url| url.contains("type=UniqueWeapons"))
        );
        assert!(
            !poe2_urls
                .iter()
                .any(|url| url.contains("/stash/current/currency/overview")),
            "the docs expose stash currency for PoE1 only"
        );
    }

    fn history_request(
        game: Game,
        league: &str,
        market: PriceHistoryMarket,
        now: i64,
    ) -> crate::history::HistoryRequest {
        crate::history::HistoryRequest {
            game,
            league: league.to_owned(),
            item_name: "Test Item".to_owned(),
            category: "Currency".to_owned(),
            unit_price_chaos: 1.0,
            chaos_per_divine: if game == Game::Poe1 { 394.0 } else { 16.6 },
            now,
            reference: Some(PriceHistoryRef {
                market,
                icon_url: None,
            }),
        }
    }

    fn run_history(
        request: crate::history::HistoryRequest,
        responder: impl Fn(&Request) -> ResponseTemplate + Send + Sync + 'static,
    ) -> (
        Result<PriceHistory, ProviderError>,
        Vec<String>,
        tempfile::TempDir,
    ) {
        use std::sync::{Arc, Mutex};
        use wiremock::matchers::method;
        use wiremock::{Mock, MockServer};

        let dir = tempfile::tempdir().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&requests);
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let server = runtime.block_on(async {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .respond_with(move |request: &Request| {
                    seen.lock().unwrap().push(request.url.to_string());
                    responder(request)
                })
                .mount(&server)
                .await;
            server
        });
        let uri = server.uri();
        let provider =
            PoeNinjaProvider::new(request.game, None).with_base(uri, dir.path().to_path_buf());
        let result = runtime.block_on(async move {
            tokio::task::spawn_blocking(move || provider.load_history(&request))
                .await
                .unwrap()
        });
        let urls = requests.lock().unwrap().clone();
        (result, urls, dir)
    }

    #[test]
    fn history_metadata_is_recovered_from_the_overview_cache() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("poe1-exchange-0-Currency.json"),
            r#"{"items":[{"name":"Chaos Orb","detailsId":"chaos-orb","image":"/gen/image/chaos.png"},{"name":"Divine Orb","detailsId":"divine-orb"}]}"#,
        )
        .unwrap();
        std::fs::write(
            dir.path().join("poe1-exchange-0-Currency.meta.json"),
            r#"{"fetched_at_ms":0}"#,
        )
        .unwrap();
        std::fs::write(
            dir.path().join("poe1-items-0-UniqueWeapon.json"),
            r#"{"lines":[{"name":"Doomsower","detailsId":"doomsower-6l","icon":"https://example.invalid/doomsower.png"}]}"#,
        )
        .unwrap();
        std::fs::write(
            dir.path().join("poe1-stash-currency-0-Currency.json"),
            r#"{"lines":[{"currencyTypeName":"Chaos Orb","detailsId":"wrong-stash-ref"}]}"#,
        )
        .unwrap();
        let provider = PoeNinjaProvider::new(Game::Poe1, None)
            .with_base("https://poe.ninja".to_owned(), dir.path().to_path_buf());
        let items = vec![
            StashItem {
                name: "Chaos Orb".to_owned(),
                tab: "$$$".to_owned(),
                category: "Currency".to_owned(),
                quantity: 1,
                unit_price_chaos: 1.0,
                icon_url: None,
            },
            StashItem {
                name: "Doomsower".to_owned(),
                tab: "$$$".to_owned(),
                category: "Unique Items".to_owned(),
                quantity: 1,
                unit_price_chaos: 5.0,
                icon_url: None,
            },
            StashItem {
                name: "Not On Poe Ninja".to_owned(),
                tab: "$$$".to_owned(),
                category: "Items".to_owned(),
                quantity: 1,
                unit_price_chaos: 1.0,
                icon_url: None,
            },
        ];
        let refs = provider.cached_history_refs(&items);
        assert_eq!(
            refs.get("chaos-orb").unwrap().market,
            PriceHistoryMarket::Exchange {
                details_id: "chaos-orb".to_owned(),
                type_name: "Currency".to_owned(),
            },
            "exchange metadata wins over the stash-currency fallback"
        );
        assert_eq!(
            refs.get("doomsower").unwrap().market,
            PriceHistoryMarket::Poe1Item {
                details_id: "doomsower-6l".to_owned(),
                type_name: "UniqueWeapon".to_owned(),
            }
        );
        assert!(!refs.contains_key("not-on-poe-ninja"));
    }

    #[test]
    fn poe2_cache_recovery_keeps_the_numeric_id() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("poe2-items-0-UniqueWeapons.json"),
            r#"{"lines":[{"id":753,"name":"Winter's Bite"}]}"#,
        )
        .unwrap();
        let provider = PoeNinjaProvider::new(Game::Poe2, None)
            .with_base("https://poe.ninja".to_owned(), dir.path().to_path_buf());
        let items = vec![StashItem {
            name: "Winter's Bite".to_owned(),
            tab: "$$$".to_owned(),
            category: "Unique Items".to_owned(),
            quantity: 1,
            unit_price_chaos: 1.0,
            icon_url: None,
        }];
        let refs = provider.cached_history_refs(&items);
        assert_eq!(
            refs.get("winter-s-bite").unwrap().market,
            PriceHistoryMarket::Poe2Item {
                id: 753,
                type_name: "UniqueWeapons".to_owned(),
            }
        );
        let request = crate::history::HistoryRequest {
            game: Game::Poe2,
            league: "Forbidden Rites".to_owned(),
            item_name: "Winter's Bite".to_owned(),
            category: "Unique Items".to_owned(),
            unit_price_chaos: 1.0,
            chaos_per_divine: 16.6,
            now: 1_800_000_000_000,
            reference: None,
        };
        assert!(provider.cached_history_ref(&request).is_some());
    }

    #[test]
    fn history_requests_use_the_exact_four_routes() {
        let fixture = |request: &Request| {
            let path = request.url.path();
            if path.contains("/exchange/current/details") {
                let body = if request.url.query().unwrap_or("").contains("Forbidden")
                    || path.starts_with("/poe2")
                {
                    include_str!("../../tests/fixtures/history/poe2-exchange-chaos-orb.json")
                } else {
                    include_str!("../../tests/fixtures/history/poe1-exchange-chaos-orb.json")
                };
                ResponseTemplate::new(200).set_body_string(body)
            } else if path.contains("/item/details") {
                ResponseTemplate::new(200).set_body_string(include_str!(
                    "../../tests/fixtures/history/poe1-item-thunderstorm.json"
                ))
            } else if path.contains("/item/history") {
                ResponseTemplate::new(200).set_body_string(include_str!(
                    "../../tests/fixtures/history/poe2-item-winters-bite.json"
                ))
            } else {
                ResponseTemplate::new(404)
            }
        };

        let now = 1_800_000_000_000;
        let (exchange, urls, _dir) = run_history(
            history_request(
                Game::Poe1,
                "Covens",
                PriceHistoryMarket::Exchange {
                    details_id: "chaos-orb".to_owned(),
                    type_name: "Currency".to_owned(),
                },
                now,
            ),
            fixture,
        );
        let exchange = exchange.expect("poe1 exchange history");
        assert_eq!(exchange.points.len(), 15);
        assert!(urls[0].contains("/poe1/api/economy/exchange/current/details"));
        assert!(urls[0].contains("league=Covens"));
        assert!(urls[0].contains("type=Currency"));
        assert!(urls[0].contains("id=chaos-orb"));

        let (item, urls, _dir) = run_history(
            history_request(
                Game::Poe1,
                "Covens",
                PriceHistoryMarket::Poe1Item {
                    details_id: "thunderstorm-20-20".to_owned(),
                    type_name: "SkillGem".to_owned(),
                },
                now,
            ),
            fixture,
        );
        assert_eq!(item.expect("poe1 item history").points.len(), 14);
        assert!(urls[0].contains("/poe1/api/economy/stash/current/item/details"));
        assert!(urls[0].contains("id=thunderstorm-20-20"));

        let (poe2_exchange, urls, _dir) = run_history(
            history_request(
                Game::Poe2,
                "Forbidden Rites",
                PriceHistoryMarket::Exchange {
                    details_id: "chaos-orb".to_owned(),
                    type_name: "Currency".to_owned(),
                },
                now,
            ),
            fixture,
        );
        assert!(poe2_exchange.expect("poe2 exchange history").points.len() > 2);
        assert!(urls[0].contains("/poe2/api/economy/exchange/current/details"));
        assert!(urls[0].contains("league=Forbidden%20Rites"));

        let (poe2_item, urls, _dir) = run_history(
            history_request(
                Game::Poe2,
                "Forbidden Rites",
                PriceHistoryMarket::Poe2Item {
                    id: 753,
                    type_name: "UniqueWeapons".to_owned(),
                },
                now,
            ),
            fixture,
        );
        assert_eq!(poe2_item.expect("poe2 item history").points.len(), 55);
        assert!(urls[0].contains("/poe2/api/economy/stash/current/item/history"));
        assert!(urls[0].contains("id=753"));
    }

    #[test]
    fn history_failures_are_typed_and_cache_is_reused() {
        use wiremock::Request;
        use wiremock::ResponseTemplate;

        let request = || {
            history_request(
                Game::Poe1,
                "Covens",
                PriceHistoryMarket::Exchange {
                    details_id: "chaos-orb".to_owned(),
                    type_name: "Currency".to_owned(),
                },
                1_800_000_000_000,
            )
        };

        let (missing, _, _dir) =
            run_history(request(), |_request: &Request| ResponseTemplate::new(404));
        assert_eq!(
            missing.unwrap_err(),
            ProviderError::NoHistory {
                provider: "poe.ninja"
            }
        );

        let (bad_request, _, _dir) =
            run_history(request(), |_request: &Request| ResponseTemplate::new(400));
        assert_eq!(
            bad_request.unwrap_err(),
            ProviderError::NoHistory {
                provider: "poe.ninja"
            }
        );

        let (server_error, _, _dir) =
            run_history(request(), |_request: &Request| ResponseTemplate::new(500));
        assert_eq!(
            server_error.unwrap_err(),
            ProviderError::Server {
                provider: "poe.ninja",
                status: 500
            }
        );

        let (malformed, _, _dir) = run_history(request(), |_request: &Request| {
            ResponseTemplate::new(200).set_body_string("{}")
        });
        assert!(matches!(malformed, Err(ProviderError::Malformed { .. })));

        let (limited, _, _dir) = run_history(request(), |_request: &Request| {
            ResponseTemplate::new(429).insert_header("retry-after", "7")
        });
        assert_eq!(
            limited.unwrap_err(),
            ProviderError::RateLimited {
                provider: "poe.ninja",
                retry_after_secs: 7
            }
        );

        let temp = tempfile::tempdir().unwrap();
        let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = std::sync::Arc::clone(&requests);
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let server = runtime.block_on(async {
            let server = wiremock::MockServer::start().await;
            wiremock::Mock::given(wiremock::matchers::method("GET"))
                .respond_with(move |_request: &Request| {
                    seen.lock().unwrap().push(());
                    ResponseTemplate::new(200).set_body_string(include_str!(
                        "../../tests/fixtures/history/poe1-exchange-chaos-orb.json"
                    ))
                })
                .mount(&server)
                .await;
            server
        });
        let provider = PoeNinjaProvider::new(Game::Poe1, None)
            .with_base(server.uri(), temp.path().to_path_buf());
        runtime
            .block_on(async {
                tokio::task::spawn_blocking(move || {
                    provider.load_history(&request()).unwrap();
                    provider.load_history(&request()).unwrap();
                })
                .await
            })
            .unwrap();
        assert_eq!(requests.lock().unwrap().len(), 1);
    }

    #[test]
    #[ignore = "real poe.ninja network; run with make live-smoke"]
    fn real_poe1_price_history_matches_the_public_contract() {
        let dir = tempfile::tempdir().unwrap();
        let provider = PoeNinjaProvider::new(Game::Poe1, None)
            .with_base("https://poe.ninja".to_owned(), dir.path().to_path_buf());
        let request = crate::history::HistoryRequest {
            game: Game::Poe1,
            league: "Covens".to_owned(),
            item_name: "Chaos Orb".to_owned(),
            category: "Currency".to_owned(),
            unit_price_chaos: 1.0,
            chaos_per_divine: 394.0,
            now: 1_800_000_000_000,
            reference: Some(PriceHistoryRef {
                market: PriceHistoryMarket::Exchange {
                    details_id: "chaos-orb".to_owned(),
                    type_name: "Currency".to_owned(),
                },
                icon_url: None,
            }),
        };
        let history = provider.load_history(&request).expect("real poe1 history");
        println!(
            "real poe1 history: points={} exchange={:?} volume={:?}",
            history.points.len(),
            history.format_exchange(),
            history.format_volume()
        );
        assert!(history.points.len() >= 10);
        assert!(history.last_value().unwrap_or(0.0) > 0.0);
        assert!(history.exchange.is_some());

        let item_request = crate::history::HistoryRequest {
            game: Game::Poe1,
            league: "Covens".to_owned(),
            item_name: "Thunderstorm".to_owned(),
            category: "Skill Gems".to_owned(),
            unit_price_chaos: 8.0,
            chaos_per_divine: 394.0,
            now: 1_800_000_000_000,
            reference: Some(PriceHistoryRef {
                market: PriceHistoryMarket::Poe1Item {
                    details_id: "thunderstorm-20-20".to_owned(),
                    type_name: "SkillGem".to_owned(),
                },
                icon_url: None,
            }),
        };
        let item = provider
            .load_history(&item_request)
            .expect("real poe1 item history");
        println!("real poe1 item history: points={}", item.points.len());
        assert!(item.points.len() >= 2);
    }

    #[test]
    #[ignore = "real poe.ninja network; run with make live-smoke"]
    fn real_poe2_price_history_matches_the_public_contract() {
        let dir = tempfile::tempdir().unwrap();
        let provider = PoeNinjaProvider::new(Game::Poe2, None)
            .with_base("https://poe.ninja".to_owned(), dir.path().to_path_buf());
        let request = crate::history::HistoryRequest {
            game: Game::Poe2,
            league: "Forbidden Rites".to_owned(),
            item_name: "Chaos Orb".to_owned(),
            category: "Currency".to_owned(),
            unit_price_chaos: 1.0,
            chaos_per_divine: 16.6,
            now: 1_800_000_000_000,
            reference: Some(PriceHistoryRef {
                market: PriceHistoryMarket::Exchange {
                    details_id: "chaos-orb".to_owned(),
                    type_name: "Currency".to_owned(),
                },
                icon_url: None,
            }),
        };
        let history = provider.load_history(&request).expect("real poe2 history");
        println!(
            "real poe2 history: points={} exchange={:?}",
            history.points.len(),
            history.format_exchange()
        );
        assert!(history.points.len() >= 2);
        assert!(history.last_value().unwrap_or(0.0) > 0.0);
    }

    #[test]
    #[ignore = "real poe.ninja network; run with make live-smoke"]
    fn real_poe1_market_returns_prices() {
        let dir = tempfile::tempdir().unwrap();
        let provider = PoeNinjaProvider::new(Game::Poe1, None)
            .with_base("https://poe.ninja".to_owned(), dir.path().to_path_buf());
        let request = LoadRequest {
            game: Game::Poe1,
            league: Some("Standard".to_owned()),
            seed: 1,
            tabs: None,
        };
        let started = std::time::Instant::now();
        let prices = provider.load_prices(&request).expect("real PoE1 prices");
        println!(
            "real poe1: chaos_per_divine={} names={} in {:?}",
            prices.chaos_per_divine,
            prices.prices.len(),
            started.elapsed()
        );
        assert!(prices.chaos_per_divine > 0.0);
        assert!(
            prices.prices.len() > 1_000,
            "only {} names",
            prices.prices.len()
        );
        assert!(prices.prices.contains_key("divine-orb"));
    }

    #[test]
    #[ignore = "real poe.ninja network; run with make live-smoke"]
    fn real_poe2_market_returns_prices() {
        let dir = tempfile::tempdir().unwrap();
        let provider = PoeNinjaProvider::new(Game::Poe2, None)
            .with_base("https://poe.ninja".to_owned(), dir.path().to_path_buf());
        let request = LoadRequest {
            game: Game::Poe2,
            league: Some("Forbidden Rites".to_owned()),
            seed: 1,
            tabs: None,
        };
        let started = std::time::Instant::now();
        let prices = provider.load_prices(&request).expect("real PoE2 prices");
        println!(
            "real poe2: chaos_per_divine={} names={} in {:?}",
            prices.chaos_per_divine,
            prices.prices.len(),
            started.elapsed()
        );
        assert!(prices.chaos_per_divine > 0.0);
        assert!(
            prices.prices.len() > 100,
            "only {} names",
            prices.prices.len()
        );
        assert!(prices.prices.contains_key("divine-orb"));
    }

    #[test]
    fn item_prices_use_the_game_specific_value_fields() {
        let poe1 = serde_json::json!({"divineValue": 2.0});
        assert_eq!(
            item_chaos_price(&poe1, Some("chaos"), Some(400.0)),
            Some(800.0)
        );
        let poe2_divine = serde_json::json!({"primaryValue": 0.5});
        assert_eq!(
            item_chaos_price(&poe2_divine, Some("divine"), Some(10.0)),
            Some(5.0)
        );
        let poe2_chaos = serde_json::json!({"primaryValue": 0.5});
        assert_eq!(
            item_chaos_price(&poe2_chaos, Some("chaos"), Some(10.0)),
            Some(0.5)
        );
    }

    #[test]
    fn a_failed_market_category_does_not_fail_the_sync() {
        use wiremock::matchers::method;
        use wiremock::{Mock, MockServer};

        let dir = tempfile::tempdir().unwrap();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            let runtime = tokio::runtime::Runtime::new().unwrap();
            let (uri, server) = runtime.block_on(async {
                let server = MockServer::start().await;
                Mock::given(method("GET"))
                    .respond_with(|request: &Request| {
                        let path = request.url.path();
                        let query = request.url.query().unwrap_or("");
                        if path.contains("/exchange/current/overview")
                            && query.contains("type=Currency")
                        {
                            ResponseTemplate::new(200).set_body_string(include_str!(
                                "../../tests/fixtures/poeninja/exchange_currency_poe1.json"
                            ))
                        } else {
                            ResponseTemplate::new(500).set_body_string("upstream broke")
                        }
                    })
                    .mount(&server)
                    .await;
                (server.uri(), server)
            });
            ready_tx.send(uri).unwrap();
            let _ = stop_rx.recv();
            drop(server);
        });
        let uri = ready_rx.recv().unwrap();
        let provider =
            PoeNinjaProvider::new(Game::Poe1, None).with_base(uri, dir.path().to_path_buf());
        let request = LoadRequest {
            game: Game::Poe1,
            league: Some("TestLeague".to_owned()),
            seed: 1,
            tabs: None,
        };
        let prices = provider
            .load_prices(&request)
            .expect("partial prices survive");
        assert_eq!(prices.chaos_per_divine, 399.0);
        assert_eq!(prices.prices.get("divine-orb"), Some(&399.0));
        assert_eq!(prices.prices.get("chaos-orb"), Some(&1.0));
        let _ = stop_tx.send(());
        handle.join().unwrap();
    }

    #[test]
    fn a_transient_currency_500_is_retried_once() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use wiremock::matchers::method;
        use wiremock::{Mock, MockServer};

        let dir = tempfile::tempdir().unwrap();
        let attempts = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&attempts);
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            let runtime = tokio::runtime::Runtime::new().unwrap();
            let (uri, server) = runtime.block_on(async {
                let server = MockServer::start().await;
                Mock::given(method("GET"))
                    .respond_with(move |request: &Request| {
                        let currency = request
                            .url
                            .query()
                            .is_some_and(|query| query.contains("type=Currency"))
                            && request.url.path().contains("/exchange/current/overview");
                        if currency && seen.fetch_add(1, Ordering::SeqCst) == 0 {
                            ResponseTemplate::new(500).set_body_string("first attempt")
                        } else if currency {
                            ResponseTemplate::new(200).set_body_string(include_str!(
                                "../../tests/fixtures/poeninja/exchange_currency_poe1.json"
                            ))
                        } else {
                            ResponseTemplate::new(500).set_body_string("category down")
                        }
                    })
                    .mount(&server)
                    .await;
                (server.uri(), server)
            });
            ready_tx.send(uri).unwrap();
            let _ = stop_rx.recv();
            drop(server);
        });
        let uri = ready_rx.recv().unwrap();
        let provider =
            PoeNinjaProvider::new(Game::Poe1, None).with_base(uri, dir.path().to_path_buf());
        let request = LoadRequest {
            game: Game::Poe1,
            league: Some("TestLeague".to_owned()),
            seed: 1,
            tabs: None,
        };
        let prices = provider.load_prices(&request).expect("retry succeeds");
        assert_eq!(prices.chaos_per_divine, 399.0);
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
        let _ = stop_tx.send(());
        handle.join().unwrap();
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
                        ResponseTemplate::new(200).set_body_string("[{\"id\":\"Standard\"}]"),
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
