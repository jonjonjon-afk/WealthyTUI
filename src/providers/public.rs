//! Blocking client for the public Path of Exile 2 `trade2` API.
//!
//! This is the transport layer for the temporary public-tab source. It does not implement
//! [`StashProvider`] yet (M74/M75 wire that on top): it only reads leagues, runs an account+marker
//! search, fetches listings in batches of at most ten, observes the independent search/fetch
//! `X-Rate-Limit-*` policies and returns typed [`ProviderError`]s.
//!
//! Politeness: descriptive User-Agent, redirects disabled, connect/total timeouts, a response body
//! cap, cancellation-aware rate-limit waits, and no retries on auth/refusal failures.

use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::blocking::{Client, RequestBuilder, Response};
use reqwest::header::{ACCEPT, CONTENT_TYPE};
use reqwest::redirect::Policy;

use crate::errors::{CONNECT_TIMEOUT, TOTAL_TIMEOUT};
use crate::trade2::{
    self, LeagueEntry, Marker, PROVIDER_NAME, ParsedFetch, SearchBody, SearchResult,
};

use super::ProviderError;
use super::ratelimit::{self, RateLimiter, RateRule};

pub const DEFAULT_BASE_URL: &str = "https://www.pathofexile.com";
pub const USER_AGENT: &str = concat!(
    "wealthytui/",
    env!("CARGO_PKG_VERSION"),
    " (local Path of Exile wealth viewer)"
);
pub const MAX_BODY_BYTES: u64 = 16 * 1024 * 1024;
const CANCEL_POLL_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Debug, Clone)]
pub struct PublicConfig {
    pub base_url: String,
    pub timeout: Duration,
    pub cancel: Option<Arc<AtomicBool>>,
}

impl PublicConfig {
    pub fn new() -> Self {
        Self {
            base_url: DEFAULT_BASE_URL.to_owned(),
            timeout: TOTAL_TIMEOUT,
            cancel: None,
        }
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
        let url = trade2::search_url(&self.config.base_url, league);
        let body = trade2::search_body(account, marker);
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
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    use wiremock::matchers::{body_string, header, method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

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
}
