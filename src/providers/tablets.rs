//! Fetches and caches the PoE 2 tablet catalog from poe2.re's public data endpoint.
//!
//! The endpoint is undocumented, so this module is the quarantine boundary described in
//! `docs/api-notes.md` §13. It makes at most one `current.json` request per 24 hours and a
//! versioned catalog request once per patch+commit. The last successful catalog survives a
//! network failure and is returned with `stale: true`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::errors::{CONNECT_TIMEOUT, TOTAL_TIMEOUT};
use crate::model::{Game, Source, Timestamp};
use crate::paths;
use crate::poe1_gems::{GemsCatalog, GemsParseError};
use crate::poe1_maps::{MapCatalog, MapParseError};
use crate::tablets::{TabletCatalog, TabletParseError};

use super::ProviderError;

pub const PROVIDER_NAME: &str = "poe.re";
pub const CACHE_TTL_MS: i64 = 24 * 60 * 60 * 1_000;
const DEFAULT_BASE_URL: &str = "https://data.poe.re";
const TABLET_FILE: &str = "tablet/Generated.Tablet.ENGLISH.min.json";
const WAYSTONE_FILE: &str = "waystone/Generated.Waystone.ENGLISH.min.json";
const GEMS_FILE: &str = "gems/Generated.Gems.ENGLISH.min.json";
const MAPS_FILE: &str = "mapmods/Generated.Map.ENGLISH.min.json";
const MAX_BODY_BYTES: u64 = 4 * 1024 * 1024;
const USER_AGENT: &str = "wealthytui/0.1 (local Path of Exile wealth viewer)";

/// The catalogs for one game. The unused side is `None`, so a PoE 1 load cannot accidentally show
/// PoE 2 tablets and vice versa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegexLoad {
    pub tablets: Option<TabletCatalog>,
    pub waystones: Option<TabletCatalog>,
    pub gems: Option<GemsCatalog>,
    pub maps: Option<MapCatalog>,
    pub stale: bool,
    /// True when the data came from a local folder or the bundled synthetic fixture.
    pub local: bool,
}

impl RegexLoad {
    fn poe2(tablets: TabletCatalog, waystones: TabletCatalog, stale: bool, local: bool) -> Self {
        Self {
            tablets: Some(tablets),
            waystones: Some(waystones),
            gems: None,
            maps: None,
            stale,
            local,
        }
    }

    fn poe1(gems: GemsCatalog, maps: MapCatalog, stale: bool, local: bool) -> Self {
        Self {
            tablets: None,
            waystones: None,
            gems: Some(gems),
            maps: Some(maps),
            stale,
            local,
        }
    }
}

/// Anything that can supply the regex catalogs. The UI only sees this trait.
pub trait RegexSource: Send + Sync {
    /// Cache-first load: no network when the catalogs are already on disk.
    fn load(&self, now: Timestamp) -> Result<RegexLoad, ProviderError>;
    /// Force a refresh. The default is a normal load for offline sources.
    fn refresh(&self, now: Timestamp) -> Result<RegexLoad, ProviderError> {
        self.load(now)
    }
}

/// The real source: `data.poe.re/current.json` then the patch-pinned tablet and waystone JSON.
pub struct LiveRegexSource {
    game: Game,
    base_url: String,
    cache_dir: PathBuf,
    client: reqwest::blocking::Client,
}

impl LiveRegexSource {
    pub fn new(game: Game) -> Result<Self, ProviderError> {
        let cache_dir = paths::data_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("cache")
            .join(match game {
                Game::Poe1 => "poe1re",
                Game::Poe2 => "poe2re",
            });
        let client = reqwest::blocking::Client::builder()
            .timeout(TOTAL_TIMEOUT)
            .connect_timeout(CONNECT_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(USER_AGENT)
            .build()
            .map_err(|error| ProviderError::Unavailable {
                provider: PROVIDER_NAME,
                detail: error.to_string(),
            })?;
        Ok(Self {
            game,
            base_url: DEFAULT_BASE_URL.to_owned(),
            cache_dir,
            client,
        })
    }

    #[cfg(test)]
    pub fn with_base(mut self, base_url: String, cache_dir: PathBuf) -> Self {
        self.base_url = base_url;
        self.cache_dir = cache_dir;
        self
    }

    fn current_paths(&self) -> (PathBuf, PathBuf) {
        (
            self.cache_dir.join("current.json"),
            self.cache_dir.join("current.meta.json"),
        )
    }

    fn catalog_path(&self, patch: &str, commit: &str, kind: &str) -> PathBuf {
        let safe = |value: &str| value.replace(['/', '\\', ':'], "_");
        self.cache_dir
            .join(format!("{kind}-{}-{}.json", safe(patch), safe(commit)))
    }

    fn ensure_cache_dir(&self) -> Result<(), ProviderError> {
        std::fs::create_dir_all(&self.cache_dir).map_err(|error| ProviderError::Unavailable {
            provider: PROVIDER_NAME,
            detail: format!("cache directory: {error}"),
        })
    }

    /// Current patch/commit. `force` skips the 24-hour shortcut for a manual refresh; both paths
    /// fall back to a stale copy when the network fails.
    fn current(
        &self,
        now: Timestamp,
        force: bool,
    ) -> Result<(String, String, bool), ProviderError> {
        let (body_path, meta_path) = self.current_paths();
        let meta: CacheMeta = std::fs::read_to_string(&meta_path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        let cached = std::fs::read_to_string(&body_path).ok();
        if !force
            && let Some(body) = &cached
            && now.saturating_sub(meta.fetched_at_ms) < CACHE_TTL_MS
        {
            return parse_current(body, self.game).map(|(patch, commit)| (patch, commit, false));
        }

        let url = format!("{}/current.json", self.base_url);
        let mut request = self.client.get(&url);
        if let Some(etag) = &meta.etag {
            request = request.header(reqwest::header::IF_NONE_MATCH, etag);
        }
        if let Some(modified) = &meta.last_modified {
            request = request.header(reqwest::header::IF_MODIFIED_SINCE, modified);
        }
        let response = match request.send() {
            Ok(response) => response,
            Err(error) => {
                if let Some(body) = &cached {
                    return parse_current(body, self.game)
                        .map(|(patch, commit)| (patch, commit, true));
                }
                return Err(map_reqwest(error, &url));
            }
        };
        let status = response.status().as_u16();
        if status == 304
            && let Some(body) = &cached
        {
            let mut updated = meta;
            updated.fetched_at_ms = now;
            self.write_meta(&updated);
            return parse_current(body, self.game).map(|(patch, commit)| (patch, commit, false));
        }
        if status == 429 {
            let retry = response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse().ok())
                .unwrap_or(60);
            return Err(ProviderError::RateLimited {
                provider: PROVIDER_NAME,
                retry_after_secs: retry,
            });
        }
        if !(200..300).contains(&status) {
            if let Some(body) = &cached {
                return parse_current(body, self.game).map(|(patch, commit)| (patch, commit, true));
            }
            return Err(ProviderError::Server {
                provider: PROVIDER_NAME,
                status,
            });
        }
        let etag = header_string(&response, reqwest::header::ETAG);
        let last_modified = header_string(&response, reqwest::header::LAST_MODIFIED);
        let body = read_limited(response, &url)?;
        let (patch, commit) = parse_current(&body, self.game)?;
        self.ensure_cache_dir()?;
        if let Err(error) = std::fs::write(&body_path, &body) {
            tracing::warn!(%error, "could not cache poe2.re current.json");
        }
        self.write_meta(&CacheMeta {
            etag,
            last_modified,
            fetched_at_ms: now,
        });
        Ok((patch, commit, false))
    }

    fn write_meta(&self, meta: &CacheMeta) {
        let (_, meta_path) = self.current_paths();
        let _ = std::fs::write(meta_path, serde_json::to_vec(meta).unwrap_or_default());
    }

    fn cached_catalog(&self, patch: &str, commit: &str, kind: &str) -> Option<String> {
        std::fs::read_to_string(self.catalog_path(patch, commit, kind))
            .ok()
            .filter(|text| !text.trim().is_empty())
    }

    fn download_catalog(
        &self,
        patch: &str,
        commit: &str,
        file: &str,
    ) -> Result<String, ProviderError> {
        let url = format!(
            "{}/generated/{}/{patch}/{file}?v={commit}",
            self.base_url,
            self.game.as_str()
        );
        let response = self
            .client
            .get(&url)
            .send()
            .map_err(|error| map_reqwest(error, &url))?;
        let status = response.status().as_u16();
        if status == 429 {
            let retry = response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse().ok())
                .unwrap_or(60);
            return Err(ProviderError::RateLimited {
                provider: PROVIDER_NAME,
                retry_after_secs: retry,
            });
        }
        if !(200..300).contains(&status) {
            return Err(ProviderError::Server {
                provider: PROVIDER_NAME,
                status,
            });
        }
        read_limited(response, &url)
    }

    fn catalog_body(
        &self,
        patch: &str,
        commit: &str,
        file: &str,
        kind: &str,
        force: bool,
    ) -> Result<String, ProviderError> {
        let cached = self.cached_catalog(patch, commit, kind);
        if !force && let Some(text) = &cached {
            return Ok(text.clone());
        }
        match self.download_catalog(patch, commit, file) {
            Ok(body) => {
                self.ensure_cache_dir()?;
                if let Err(error) = std::fs::write(self.catalog_path(patch, commit, kind), &body) {
                    tracing::warn!(%error, "could not cache the poe2.re regex catalog");
                }
                Ok(body)
            }
            Err(error) => {
                if let Some(text) = cached {
                    tracing::warn!(%error, "using the cached poe2.re catalog");
                    Ok(text)
                } else {
                    Err(error)
                }
            }
        }
    }
}

impl LiveRegexSource {
    fn cached_catalog_required(
        &self,
        patch: &str,
        commit: &str,
        kind: &str,
    ) -> Result<String, ProviderError> {
        self.cached_catalog(patch, commit, kind)
            .ok_or_else(|| ProviderError::Unavailable {
                provider: PROVIDER_NAME,
                detail: format!("the cached {kind} catalog is missing"),
            })
    }

    fn cached(&self) -> Result<RegexLoad, ProviderError> {
        let (body_path, _) = self.current_paths();
        let body =
            std::fs::read_to_string(body_path).map_err(|error| ProviderError::Unavailable {
                provider: PROVIDER_NAME,
                detail: format!("no cached current.json: {error}"),
            })?;
        let (patch, commit) = parse_current(&body, self.game)?;
        match self.game {
            Game::Poe2 => {
                let tablets = self.cached_catalog_required(&patch, &commit, "tablet")?;
                let waystones = self.cached_catalog_required(&patch, &commit, "waystone")?;
                Ok(RegexLoad::poe2(
                    TabletCatalog::from_json(&patch, &commit, &tablets).map_err(tablet_error)?,
                    TabletCatalog::from_json(&patch, &commit, &waystones).map_err(tablet_error)?,
                    false,
                    false,
                ))
            }
            Game::Poe1 => {
                let gems = self.cached_catalog_required(&patch, &commit, "gems")?;
                let maps = self.cached_catalog_required(&patch, &commit, "maps")?;
                Ok(RegexLoad::poe1(
                    GemsCatalog::from_json(&patch, &commit, &gems).map_err(gems_error)?,
                    MapCatalog::from_json(&patch, &commit, &maps).map_err(maps_error)?,
                    false,
                    false,
                ))
            }
        }
    }

    fn fetch(&self, now: Timestamp) -> Result<RegexLoad, ProviderError> {
        let (patch, commit, stale) = self.current(now, true)?;
        match self.game {
            Game::Poe2 => {
                let tablets = self.catalog_body(&patch, &commit, TABLET_FILE, "tablet", true)?;
                let waystones =
                    self.catalog_body(&patch, &commit, WAYSTONE_FILE, "waystone", true)?;
                Ok(RegexLoad::poe2(
                    TabletCatalog::from_json(&patch, &commit, &tablets).map_err(tablet_error)?,
                    TabletCatalog::from_json(&patch, &commit, &waystones).map_err(tablet_error)?,
                    stale,
                    false,
                ))
            }
            Game::Poe1 => {
                let gems = self.catalog_body(&patch, &commit, GEMS_FILE, "gems", true)?;
                let maps = self.catalog_body(&patch, &commit, MAPS_FILE, "maps", true)?;
                Ok(RegexLoad::poe1(
                    GemsCatalog::from_json(&patch, &commit, &gems).map_err(gems_error)?,
                    MapCatalog::from_json(&patch, &commit, &maps).map_err(maps_error)?,
                    stale,
                    false,
                ))
            }
        }
    }
}

impl RegexSource for LiveRegexSource {
    fn load(&self, now: Timestamp) -> Result<RegexLoad, ProviderError> {
        self.cached().or_else(|_| self.fetch(now))
    }

    fn refresh(&self, now: Timestamp) -> Result<RegexLoad, ProviderError> {
        self.fetch(now)
    }
}

/// Offline/demo source. The fixtures are synthetic and bundled with the app.
pub struct SyntheticRegexSource {
    game: Game,
}

impl SyntheticRegexSource {
    pub fn new(game: Game) -> Self {
        Self { game }
    }
}

impl RegexSource for SyntheticRegexSource {
    fn load(&self, _now: Timestamp) -> Result<RegexLoad, ProviderError> {
        match self.game {
            Game::Poe2 => {
                let tablets = TabletCatalog::from_json(
                    "synthetic",
                    "fixture",
                    include_str!("../../tests/fixtures/tablets/poe2re_tablets_synthetic.json"),
                )
                .map_err(tablet_error)?;
                let waystones = TabletCatalog::from_json(
                    "synthetic",
                    "fixture",
                    include_str!("../../tests/fixtures/tablets/poe2re_waystones_synthetic.json"),
                )
                .map_err(tablet_error)?;
                Ok(RegexLoad::poe2(tablets, waystones, false, false))
            }
            Game::Poe1 => {
                let gems = GemsCatalog::from_json(
                    "synthetic",
                    "fixture",
                    include_str!("../../tests/fixtures/tablets/poe1re_gems_synthetic.json"),
                )
                .map_err(gems_error)?;
                let maps = MapCatalog::from_json(
                    "synthetic",
                    "fixture",
                    include_str!("../../tests/fixtures/tablets/poe1re_maps_synthetic.json"),
                )
                .map_err(maps_error)?;
                Ok(RegexLoad::poe1(gems, maps, false, false))
            }
        }
    }
}

/// Read the catalogs from a user-provided local folder. This is the fully offline path.
pub struct LocalRegexSource {
    dir: PathBuf,
    game: Game,
}

impl LocalRegexSource {
    pub fn new(dir: PathBuf, game: Game) -> Self {
        Self { dir, game }
    }

    fn read(&self) -> Result<RegexLoad, ProviderError> {
        match self.game {
            Game::Poe2 => {
                let tablets = read_local_file(
                    &self.dir,
                    &[
                        "poe2/tablet.json",
                        "tablet.json",
                        "Generated.Tablet.ENGLISH.min.json",
                    ],
                )?;
                let waystones = read_local_file(
                    &self.dir,
                    &[
                        "poe2/waystone.json",
                        "waystone.json",
                        "Generated.Waystone.ENGLISH.min.json",
                    ],
                )?;
                Ok(RegexLoad::poe2(
                    TabletCatalog::from_json("local", "folder", &tablets).map_err(tablet_error)?,
                    TabletCatalog::from_json("local", "folder", &waystones)
                        .map_err(tablet_error)?,
                    false,
                    true,
                ))
            }
            Game::Poe1 => {
                let gems = read_local_file(
                    &self.dir,
                    &[
                        "poe1/gems.json",
                        "gems.json",
                        "Generated.Gems.ENGLISH.min.json",
                    ],
                )?;
                let maps = read_local_file(
                    &self.dir,
                    &[
                        "poe1/maps.json",
                        "maps.json",
                        "mapmods/Generated.Map.ENGLISH.min.json",
                        "Generated.Map.ENGLISH.min.json",
                    ],
                )?;
                Ok(RegexLoad::poe1(
                    GemsCatalog::from_json("local", "folder", &gems).map_err(gems_error)?,
                    MapCatalog::from_json("local", "folder", &maps).map_err(maps_error)?,
                    false,
                    true,
                ))
            }
        }
    }
}

impl RegexSource for LocalRegexSource {
    fn load(&self, _now: Timestamp) -> Result<RegexLoad, ProviderError> {
        self.read()
    }
}

fn read_local_file(dir: &std::path::Path, names: &[&str]) -> Result<String, ProviderError> {
    for name in names {
        let path = dir.join(name);
        if let Ok(text) = std::fs::read_to_string(&path)
            && !text.trim().is_empty()
        {
            return Ok(text);
        }
    }
    Err(ProviderError::Unavailable {
        provider: PROVIDER_NAME,
        detail: format!(
            "{} has no matching regex data files (looked for {})",
            dir.display(),
            names.join(", ")
        ),
    })
}

/// Pick the source for a `--source` and game. The public PoE 2 source uses the same live regex
/// catalog as the official source.
pub fn for_source(source: Source, game: Game) -> Result<Box<dyn RegexSource>, ProviderError> {
    match source.routed(game) {
        Source::Mock | Source::Poe1 => Ok(Box::new(SyntheticRegexSource::new(game))),
        Source::Ggg | Source::Live | Source::Public => Ok(Box::new(LiveRegexSource::new(game)?)),
    }
}

/// Prefer an explicit local data folder, otherwise the source's normal provider.
pub fn for_source_with_data(
    source: Source,
    game: Game,
    data_dir: Option<&Path>,
) -> Result<Box<dyn RegexSource>, ProviderError> {
    if let Some(dir) = data_dir {
        return Ok(Box::new(LocalRegexSource::new(dir.to_path_buf(), game)));
    }
    for_source(source, game)
}

fn parse_current(body: &str, game: Game) -> Result<(String, String), ProviderError> {
    #[derive(Deserialize)]
    struct Response {
        current: Current,
    }
    #[derive(Deserialize)]
    struct Current {
        poe1: Option<GameEntry>,
        poe2: Option<GameEntry>,
    }
    #[derive(Deserialize)]
    struct GameEntry {
        patch: String,
        commit: String,
    }
    let response: Response =
        serde_json::from_str(body).map_err(|error| ProviderError::Malformed {
            provider: PROVIDER_NAME,
            detail: format!("current.json: {error}"),
        })?;
    let entry = match game {
        Game::Poe1 => response.current.poe1,
        Game::Poe2 => response.current.poe2,
    }
    .ok_or_else(|| ProviderError::Malformed {
        provider: PROVIDER_NAME,
        detail: format!("current.json has no current.{} entry", game.as_str()),
    })?;
    if entry.patch.trim().is_empty() || entry.commit.trim().is_empty() {
        return Err(ProviderError::Malformed {
            provider: PROVIDER_NAME,
            detail: format!(
                "current.json has an empty {} patch or commit",
                game.as_str()
            ),
        });
    }
    Ok((entry.patch, entry.commit))
}

fn tablet_error(error: TabletParseError) -> ProviderError {
    ProviderError::Malformed {
        provider: PROVIDER_NAME,
        detail: error.to_string(),
    }
}

fn gems_error(error: GemsParseError) -> ProviderError {
    ProviderError::Malformed {
        provider: PROVIDER_NAME,
        detail: error.to_string(),
    }
}

fn maps_error(error: MapParseError) -> ProviderError {
    ProviderError::Malformed {
        provider: PROVIDER_NAME,
        detail: error.to_string(),
    }
}

fn header_string(
    response: &reqwest::blocking::Response,
    header: reqwest::header::HeaderName,
) -> Option<String> {
    response
        .headers()
        .get(header)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

fn read_limited(response: reqwest::blocking::Response, url: &str) -> Result<String, ProviderError> {
    let body = response.bytes().map_err(|error| map_reqwest(error, url))?;
    if body.len() as u64 > MAX_BODY_BYTES {
        return Err(ProviderError::Malformed {
            provider: PROVIDER_NAME,
            detail: "response is larger than 4 MiB".to_owned(),
        });
    }
    String::from_utf8(body.to_vec()).map_err(|error| ProviderError::Malformed {
        provider: PROVIDER_NAME,
        detail: format!("response is not UTF-8: {error}"),
    })
}

fn map_reqwest(error: reqwest::Error, url: &str) -> ProviderError {
    if error.is_timeout() {
        ProviderError::Timeout {
            provider: PROVIDER_NAME,
        }
    } else {
        ProviderError::Unavailable {
            provider: PROVIDER_NAME,
            detail: format!("{url}: {error}"),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct CacheMeta {
    #[serde(default)]
    etag: Option<String>,
    #[serde(default)]
    last_modified: Option<String>,
    #[serde(default)]
    fetched_at_ms: i64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::Clock;
    use std::sync::{Arc, Mutex};
    use wiremock::matchers::method;
    use wiremock::{Mock, MockServer, Request, ResponseTemplate};

    const CURRENT: &str = r#"{"current":{"poe1":{"patch":"3.30.0.4.3","commit":"17bc109"},"poe2":{"patch":"0.5.5.10","commit":"cd8569b"}}}"#;

    fn tablet_json() -> String {
        include_str!("../../tests/fixtures/tablets/poe2re_tablets_synthetic.json").to_owned()
    }

    fn waystone_json() -> String {
        include_str!("../../tests/fixtures/tablets/poe2re_waystones_synthetic.json").to_owned()
    }

    fn data_for(request: &Request) -> ResponseTemplate {
        let path = request.url.path();
        let body = if path.contains("/waystone/") {
            waystone_json()
        } else {
            tablet_json()
        };
        ResponseTemplate::new(200).set_body_string(body)
    }

    fn server_with(
        responder: impl Fn(&Request) -> ResponseTemplate + Send + Sync + 'static,
    ) -> (tokio::runtime::Runtime, MockServer, Arc<Mutex<Vec<String>>>) {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&requests);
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
        (runtime, server, requests)
    }

    fn load(
        runtime: &tokio::runtime::Runtime,
        provider: LiveRegexSource,
        now: Timestamp,
    ) -> Result<RegexLoad, ProviderError> {
        runtime.block_on(async move {
            tokio::task::spawn_blocking(move || provider.load(now))
                .await
                .unwrap()
        })
    }

    fn refresh(
        runtime: &tokio::runtime::Runtime,
        provider: LiveRegexSource,
        now: Timestamp,
    ) -> Result<RegexLoad, ProviderError> {
        runtime.block_on(async move {
            tokio::task::spawn_blocking(move || provider.refresh(now))
                .await
                .unwrap()
        })
    }

    #[test]
    fn fetch_cache_and_version_pin_work_together() {
        let dir = tempfile::tempdir().unwrap();
        let (runtime, server, requests) = server_with(|request| {
            if request.url.path() == "/current.json" {
                ResponseTemplate::new(200).set_body_string(CURRENT)
            } else {
                data_for(request)
            }
        });
        let provider = LiveRegexSource::new(Game::Poe2)
            .unwrap()
            .with_base(server.uri(), dir.path().to_path_buf());
        let now = 1_000_000;
        let first = load(&runtime, provider, now).unwrap();
        assert_eq!(first.tablets.as_ref().unwrap().patch, "0.5.5.10");
        assert_eq!(first.tablets.as_ref().unwrap().commit, "cd8569b");
        assert_eq!(first.tablets.as_ref().unwrap().tokens.len(), 10);
        assert!(!first.stale);
        assert_eq!(requests.lock().unwrap().len(), 3);
        assert!(requests.lock().unwrap()[0].ends_with("/current.json"));
        assert!(requests.lock().unwrap()[1].contains("/tablet/"));
        assert!(requests.lock().unwrap()[2].contains("/waystone/"));
        assert!(requests.lock().unwrap()[1].ends_with("?v=cd8569b"));
        assert!(requests.lock().unwrap()[2].ends_with("?v=cd8569b"));

        let provider = LiveRegexSource::new(Game::Poe2)
            .unwrap()
            .with_base(server.uri(), dir.path().to_path_buf());
        let second = load(&runtime, provider, now + 1_000).unwrap();
        assert_eq!(second.tablets.as_ref(), first.tablets.as_ref());
        assert_eq!(second.waystones.as_ref(), first.waystones.as_ref());
        assert!(!second.stale);
        assert_eq!(
            requests.lock().unwrap().len(),
            3,
            "cache must avoid requests"
        );
    }

    #[test]
    fn a_stale_current_cache_survives_a_network_failure() {
        let dir = tempfile::tempdir().unwrap();
        let (runtime, server, _) = server_with(|_| ResponseTemplate::new(500));
        let provider = LiveRegexSource::new(Game::Poe2)
            .unwrap()
            .with_base(server.uri(), dir.path().to_path_buf());
        std::fs::create_dir_all(dir.path()).unwrap();
        std::fs::write(dir.path().join("current.json"), CURRENT).unwrap();
        std::fs::write(
            dir.path().join("tablet-0.5.5.10-cd8569b.json"),
            tablet_json(),
        )
        .unwrap();
        std::fs::write(
            dir.path().join("waystone-0.5.5.10-cd8569b.json"),
            waystone_json(),
        )
        .unwrap();
        std::fs::write(
            dir.path().join("current.meta.json"),
            r#"{"fetched_at_ms":1}"#,
        )
        .unwrap();
        let result = refresh(&runtime, provider, 100_000_000).unwrap();
        assert!(result.stale);
        assert_eq!(result.tablets.as_ref().unwrap().patch, "0.5.5.10");
    }

    #[test]
    fn a_304_reuses_the_current_cache_and_refreshes_its_timestamp() {
        let dir = tempfile::tempdir().unwrap();
        let (runtime, server, _) = server_with(|_| ResponseTemplate::new(304));
        std::fs::create_dir_all(dir.path()).unwrap();
        std::fs::write(dir.path().join("current.json"), CURRENT).unwrap();
        std::fs::write(
            dir.path().join("tablet-0.5.5.10-cd8569b.json"),
            tablet_json(),
        )
        .unwrap();
        std::fs::write(
            dir.path().join("waystone-0.5.5.10-cd8569b.json"),
            waystone_json(),
        )
        .unwrap();
        std::fs::write(
            dir.path().join("current.meta.json"),
            r#"{"etag":"\"abc\"","fetched_at_ms":1}"#,
        )
        .unwrap();
        let provider = LiveRegexSource::new(Game::Poe2)
            .unwrap()
            .with_base(server.uri(), dir.path().to_path_buf());
        let result = refresh(&runtime, provider, 100_000_000).unwrap();
        assert!(!result.stale);
        let meta: CacheMeta = serde_json::from_str(
            &std::fs::read_to_string(dir.path().join("current.meta.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(meta.fetched_at_ms, 100_000_000);
    }

    #[test]
    fn a_429_is_rate_limited() {
        let dir = tempfile::tempdir().unwrap();
        let (runtime, server, _) =
            server_with(|_| ResponseTemplate::new(429).insert_header("retry-after", "17"));
        let provider = LiveRegexSource::new(Game::Poe2)
            .unwrap()
            .with_base(server.uri(), dir.path().to_path_buf());
        let error = load(&runtime, provider, 1).unwrap_err();
        assert!(matches!(
            error,
            ProviderError::RateLimited {
                retry_after_secs: 17,
                ..
            }
        ));
    }

    #[test]
    fn no_cache_and_a_server_error_is_typed() {
        let dir = tempfile::tempdir().unwrap();
        let (runtime, server, _) = server_with(|_| ResponseTemplate::new(503));
        let provider = LiveRegexSource::new(Game::Poe2)
            .unwrap()
            .with_base(server.uri(), dir.path().to_path_buf());
        let error = load(&runtime, provider, 1).unwrap_err();
        assert!(matches!(error, ProviderError::Server { status: 503, .. }));
    }

    #[test]
    fn malformed_current_and_empty_tablet_data_are_typed() {
        let dir = tempfile::tempdir().unwrap();
        let (runtime, server, _) =
            server_with(|_| ResponseTemplate::new(200).set_body_string(r#"{"current":{}}"#));
        let provider = LiveRegexSource::new(Game::Poe2)
            .unwrap()
            .with_base(server.uri(), dir.path().to_path_buf());
        assert!(matches!(
            load(&runtime, provider, 1).unwrap_err(),
            ProviderError::Malformed { .. }
        ));

        let dir = tempfile::tempdir().unwrap();
        let (runtime, server, _) = server_with(|request| {
            if request.url.path() == "/current.json" {
                ResponseTemplate::new(200).set_body_string(CURRENT)
            } else {
                ResponseTemplate::new(200).set_body_string(r#"{"tokens":[]}"#)
            }
        });
        let provider = LiveRegexSource::new(Game::Poe2)
            .unwrap()
            .with_base(server.uri(), dir.path().to_path_buf());
        assert!(matches!(
            load(&runtime, provider, 1).unwrap_err(),
            ProviderError::Malformed { .. }
        ));
    }

    #[test]
    fn a_new_patch_fetches_the_new_versioned_file() {
        let dir = tempfile::tempdir().unwrap();
        let (runtime, server, requests) = server_with(|request| {
            if request.url.path() == "/current.json" {
                ResponseTemplate::new(200)
                    .set_body_string(r#"{"current":{"poe2":{"patch":"9.9.9","commit":"new"}}}"#)
            } else {
                data_for(request)
            }
        });
        let provider = LiveRegexSource::new(Game::Poe2)
            .unwrap()
            .with_base(server.uri(), dir.path().to_path_buf());
        let result = load(&runtime, provider, 1).unwrap();
        assert_eq!(result.tablets.as_ref().unwrap().patch, "9.9.9");
        assert_eq!(result.waystones.as_ref().unwrap().patch, "9.9.9");
        assert!(requests.lock().unwrap()[1].contains("9.9.9"));
        assert!(requests.lock().unwrap()[1].ends_with("?v=new"));
    }

    #[test]
    fn the_synthetic_source_is_offline_and_bundled() {
        let source = SyntheticRegexSource::new(Game::Poe2);
        let load = source.load(1).unwrap();
        assert_eq!(load.tablets.as_ref().unwrap().tokens.len(), 10);
        assert_eq!(load.waystones.as_ref().unwrap().tokens.len(), 8);
        assert!(!load.stale);
        assert!(!load.local);
    }

    #[test]
    fn a_cached_catalog_is_used_without_any_request() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("current.json"), CURRENT).unwrap();
        std::fs::write(
            dir.path().join("tablet-0.5.5.10-cd8569b.json"),
            tablet_json(),
        )
        .unwrap();
        std::fs::write(
            dir.path().join("waystone-0.5.5.10-cd8569b.json"),
            waystone_json(),
        )
        .unwrap();
        let (runtime, server, requests) = server_with(|_| ResponseTemplate::new(500));
        let provider = LiveRegexSource::new(Game::Poe2)
            .unwrap()
            .with_base(server.uri(), dir.path().to_path_buf());
        let result = load(&runtime, provider, 100_000_000).unwrap();
        assert!(!result.stale);
        assert!(!result.local);
        assert_eq!(result.tablets.as_ref().unwrap().tokens.len(), 10);
        assert_eq!(result.waystones.as_ref().unwrap().tokens.len(), 8);
        assert!(
            requests.lock().unwrap().is_empty(),
            "cache-first load must not touch the network"
        );
    }

    #[test]
    fn refresh_forces_a_new_request_with_a_cached_catalog() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("current.json"), CURRENT).unwrap();
        std::fs::write(
            dir.path().join("tablet-0.5.5.10-cd8569b.json"),
            tablet_json(),
        )
        .unwrap();
        std::fs::write(
            dir.path().join("waystone-0.5.5.10-cd8569b.json"),
            waystone_json(),
        )
        .unwrap();
        let (runtime, server, requests) = server_with(|request| {
            if request.url.path() == "/current.json" {
                ResponseTemplate::new(200).set_body_string(CURRENT)
            } else {
                data_for(request)
            }
        });
        let provider = LiveRegexSource::new(Game::Poe2)
            .unwrap()
            .with_base(server.uri(), dir.path().to_path_buf());
        let result = refresh(&runtime, provider, 100_000_000).unwrap();
        assert!(!result.stale);
        assert_eq!(requests.lock().unwrap().len(), 3);
    }

    #[test]
    fn a_local_folder_is_fully_offline() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("tablet.json"), tablet_json()).unwrap();
        std::fs::write(dir.path().join("waystone.json"), waystone_json()).unwrap();
        let source = LocalRegexSource::new(dir.path().to_path_buf(), Game::Poe2);
        let load = source.load(1).unwrap();
        assert!(load.local);
        assert!(!load.stale);
        assert_eq!(load.tablets.as_ref().unwrap().patch, "local");
        assert_eq!(load.tablets.as_ref().unwrap().tokens.len(), 10);
        assert_eq!(load.waystones.as_ref().unwrap().tokens.len(), 8);

        let empty = tempfile::tempdir().unwrap();
        let error = LocalRegexSource::new(empty.path().to_path_buf(), Game::Poe2)
            .load(1)
            .unwrap_err();
        assert!(matches!(error, ProviderError::Unavailable { .. }));
    }

    #[test]
    #[ignore = "live network; run with make live-smoke"]
    fn real_poe2re_tablet_catalog_matches_the_public_contract() {
        let dir = tempfile::tempdir().unwrap();
        let source = LiveRegexSource::new(Game::Poe2)
            .unwrap()
            .with_base(DEFAULT_BASE_URL.to_owned(), dir.path().to_path_buf());
        let load = source.load(crate::SystemClock.now()).unwrap();
        assert!(!load.stale);
        assert!(!load.tablets.as_ref().unwrap().patch.is_empty());
        assert!(!load.tablets.as_ref().unwrap().commit.is_empty());
        assert_eq!(load.tablets.as_ref().unwrap().tokens.len(), 86);
        assert_eq!(load.tablets.as_ref().unwrap().tag_count("default"), 24);
        assert_eq!(load.tablets.as_ref().unwrap().tag_count("expedition"), 13);
        assert!(
            load.tablets
                .as_ref()
                .unwrap()
                .tokens
                .iter()
                .any(|token| token.prefix)
        );
        assert!(
            load.tablets
                .as_ref()
                .unwrap()
                .tokens
                .iter()
                .all(|token| !token.regex.is_empty() && !token.display_text().is_empty())
        );
        assert_eq!(load.waystones.as_ref().unwrap().tokens.len(), 32);
        assert_eq!(load.waystones.as_ref().unwrap().tag_count("default"), 6);
        assert!(
            load.waystones
                .as_ref()
                .unwrap()
                .tokens
                .iter()
                .all(|token| !token.regex.is_empty() && !token.display_text().is_empty())
        );
    }
    fn gems_json() -> String {
        include_str!("../../tests/fixtures/tablets/poe1re_gems_synthetic.json").to_owned()
    }

    fn maps_json() -> String {
        include_str!("../../tests/fixtures/tablets/poe1re_maps_synthetic.json").to_owned()
    }

    fn poe1_data_for(request: &Request) -> ResponseTemplate {
        let path = request.url.path();
        let body = if path.contains("/gems/") {
            gems_json()
        } else {
            maps_json()
        };
        ResponseTemplate::new(200).set_body_string(body)
    }

    #[test]
    fn poe1_fetch_cache_and_version_pin_work_together() {
        let dir = tempfile::tempdir().unwrap();
        let (runtime, server, requests) = server_with(|request| {
            if request.url.path() == "/current.json" {
                ResponseTemplate::new(200).set_body_string(CURRENT)
            } else {
                poe1_data_for(request)
            }
        });
        let provider = LiveRegexSource::new(Game::Poe1)
            .unwrap()
            .with_base(server.uri(), dir.path().to_path_buf());
        let now = 1_000_000;
        let first = load(&runtime, provider, now).unwrap();
        let gems = first.gems.as_ref().unwrap();
        let maps = first.maps.as_ref().unwrap();
        assert_eq!(gems.patch, "3.30.0.4.3");
        assert_eq!(gems.commit, "17bc109");
        assert_eq!(gems.tokens.len(), 6);
        assert_eq!(maps.patch, "3.30.0.4.3");
        assert_eq!(maps.tokens.len(), 5);
        assert!(first.tablets.is_none());
        assert!(first.waystones.is_none());
        assert!(!first.stale);
        assert_eq!(requests.lock().unwrap().len(), 3);
        assert!(requests.lock().unwrap()[1].contains("/generated/poe1/3.30.0.4.3/gems/"));
        assert!(requests.lock().unwrap()[2].contains("/generated/poe1/3.30.0.4.3/mapmods/"));
        assert!(requests.lock().unwrap()[1].ends_with("?v=17bc109"));
        assert!(requests.lock().unwrap()[2].ends_with("?v=17bc109"));

        let provider = LiveRegexSource::new(Game::Poe1)
            .unwrap()
            .with_base(server.uri(), dir.path().to_path_buf());
        let second = load(&runtime, provider, now + 1_000).unwrap();
        assert_eq!(second.gems.as_ref(), first.gems.as_ref());
        assert_eq!(second.maps.as_ref(), first.maps.as_ref());
        assert_eq!(
            requests.lock().unwrap().len(),
            3,
            "cache must avoid requests"
        );
    }

    #[test]
    fn poe1_local_folder_is_fully_offline() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("poe1")).unwrap();
        std::fs::write(dir.path().join("poe1/gems.json"), gems_json()).unwrap();
        std::fs::write(dir.path().join("poe1/maps.json"), maps_json()).unwrap();
        let source = LocalRegexSource::new(dir.path().to_path_buf(), Game::Poe1);
        let load = source.load(1).unwrap();
        assert!(load.local);
        assert_eq!(load.gems.as_ref().unwrap().patch, "local");
        assert_eq!(load.gems.as_ref().unwrap().tokens.len(), 6);
        assert_eq!(load.maps.as_ref().unwrap().tokens.len(), 5);
    }

    #[test]
    fn the_poe1_synthetic_source_is_offline_and_bundled() {
        let source = SyntheticRegexSource::new(Game::Poe1);
        let load = source.load(1).unwrap();
        assert_eq!(load.gems.as_ref().unwrap().tokens.len(), 6);
        assert_eq!(load.maps.as_ref().unwrap().tokens.len(), 5);
        assert!(!load.stale);
        assert!(!load.local);
    }

    #[test]
    fn a_poe1_current_entry_is_required_for_a_poe1_load() {
        let dir = tempfile::tempdir().unwrap();
        let (runtime, server, _) = server_with(|_| {
            ResponseTemplate::new(200)
                .set_body_string(r#"{"current":{"poe2":{"patch":"1","commit":"2"}}}"#)
        });
        let provider = LiveRegexSource::new(Game::Poe1)
            .unwrap()
            .with_base(server.uri(), dir.path().to_path_buf());
        assert!(matches!(
            load(&runtime, provider, 1).unwrap_err(),
            ProviderError::Malformed { .. }
        ));
    }
    #[test]
    #[ignore = "live network; run with make live-smoke"]
    fn real_poe1re_gems_and_maps_match_the_public_contract() {
        let dir = tempfile::tempdir().unwrap();
        let source = LiveRegexSource::new(Game::Poe1)
            .unwrap()
            .with_base(DEFAULT_BASE_URL.to_owned(), dir.path().to_path_buf());
        let load = source.load(crate::SystemClock.now()).unwrap();
        let gems = load.gems.as_ref().unwrap();
        let maps = load.maps.as_ref().unwrap();
        assert!(!gems.patch.is_empty());
        assert!(!gems.commit.is_empty());
        assert_eq!(gems.tokens.len(), 686);
        assert_eq!(
            gems.tokens.iter().filter(|token| token.support).count(),
            284
        );
        assert_eq!(maps.tokens.len(), 127);
        assert_eq!(
            maps.tokens.iter().filter(|token| token.nightmare).count(),
            40
        );
        assert!(maps.tokens.iter().any(|token| token.prefix));
        assert!(
            maps.tokens
                .iter()
                .all(|token| !token.regex.is_empty() && !token.raw_text.is_empty())
        );
    }
}
