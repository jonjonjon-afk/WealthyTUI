//! Client-side sliding-window rate limiter for the official Path of Exile API.
//!
//! GGG publishes its limits in `X-Rate-Limit-{rule}` as a comma-separated list of
//! `max:period:restriction` triples and reports the current budget in `X-Rate-Limit-{rule}-State`.
//! Live behaviour (see `docs/evidence/M9-rate-limits.md`):
//!
//! - the state counter counts hits inside the current window;
//! - the request at `max` is accepted, the request at `max + 1` is refused with `429` and
//!   `Retry-After` equal to the restriction;
//! - `Retry-After` can be shorter than another rule's restriction (60 s vs 300 s), so both must be
//!   honoured.
//!
//! Sending one request per window and waiting for `current == max` therefore earns a penalty every
//! window. This limiter instead records the time of every request it made and, before sending,
//! waits until each window can hold one more hit. A ten-tab sync is never delayed; a 300-tab read
//! is paced to the server's budget without any 429s.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use reqwest::header::HeaderMap;

/// One `X-Rate-Limit-{rule}` / `-State` pair, as reported by the server.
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

impl RateRule {
    /// The rule key used to match server rules with local windows (the rule name is
    /// case-insensitive).
    pub fn key(&self) -> String {
        self.name.to_ascii_lowercase()
    }
}

/// Parse every `X-Rate-Limit-*` policy the server reported. Malformed values are ignored.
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
        for (limit, state) in parse_triples(limit).into_iter().zip(parse_triples(state)) {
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

/// One window with a maximum number of hits in a rolling period.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    pub key: String,
    pub max_hits: usize,
    pub period: Duration,
    /// When each of our recent hits was sent, oldest first.
    pub hits: VecDeque<Instant>,
}

impl Window {
    fn prune(&mut self, now: Instant) {
        while let Some(oldest) = self.hits.front() {
            if now.saturating_duration_since(*oldest) >= self.period {
                self.hits.pop_front();
            } else {
                break;
            }
        }
    }

    /// How long to wait before this window can accept another hit.
    pub fn wait(&self, now: Instant) -> Duration {
        if self.max_hits == 0 {
            return Duration::ZERO;
        }
        let mut hits = self.hits.clone();
        let mut window = Self {
            key: self.key.clone(),
            max_hits: self.max_hits,
            period: self.period,
            hits: std::mem::take(&mut hits),
        };
        window.prune(now);
        let excess = window
            .hits
            .len()
            .saturating_sub(self.max_hits.saturating_sub(1));
        if excess == 0 {
            return Duration::ZERO;
        }
        match window.hits.get(excess - 1) {
            Some(sent) => self
                .period
                .saturating_sub(now.saturating_duration_since(*sent)),
            None => Duration::ZERO,
        }
    }

    pub fn can_send(&self, now: Instant) -> bool {
        self.wait(now).is_zero()
    }

    pub fn record(&mut self, at: Instant) {
        self.hits.push_back(at);
        // Keep the queue bounded even if the server reduces a limit mid-run.
        let keep = self.max_hits.saturating_add(1).max(1);
        while self.hits.len() > keep {
            self.hits.pop_front();
        }
    }
}

/// The limiter state shared by every request of one provider instance.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RateLimiter {
    windows: Vec<Window>,
    /// The latest `max(hits, active restriction)` reported by the server, and when it was seen.
    penalty: Option<(Duration, Instant)>,
}

impl RateLimiter {
    pub fn windows(&self) -> &[Window] {
        &self.windows
    }

    /// Wait time before the next request may be sent.
    pub fn wait(&self, now: Instant) -> Duration {
        let mut wait = Duration::ZERO;
        for window in &self.windows {
            wait = wait.max(window.wait(now));
        }
        if let Some((until, at)) = self.penalty {
            wait = wait.max(until.saturating_sub(now.saturating_duration_since(at)));
        }
        wait
    }

    /// Apply the rules and state from one response. Called after every request.
    ///
    /// The server's `-State` hits can include requests from other processes or devices on the
    /// same IP. The state count includes the response's own request (which [`Self::record`]
    /// adds next), so any excess over our local history is seeded as extra hits at `now`. This
    /// is deliberately conservative: the server does not give the timestamps of those hits.
    pub fn observe(&mut self, rules: &[RateRule], now: Instant) {
        for rule in rules {
            let period = Duration::from_secs(rule.period_secs.max(1));
            let max_hits = usize::try_from(rule.max_hits).unwrap_or(usize::MAX);
            // One window per policy triple: the same rule name can carry several limits
            // (`account 10:15:60,30:60:300`).
            let key = format!("{}:{}", rule.key(), rule.period_secs);
            let index = match self.windows.iter().position(|window| window.key == key) {
                Some(index) => {
                    self.windows[index].max_hits = max_hits;
                    self.windows[index].period = period;
                    index
                }
                None => {
                    let index = self.windows.len();
                    self.windows.push(Window {
                        key,
                        max_hits,
                        period,
                        hits: VecDeque::new(),
                    });
                    index
                }
            };
            let window = &mut self.windows[index];
            if rule.active_restriction_secs == 0 {
                let state_hits = usize::try_from(rule.current_hits).unwrap_or(usize::MAX);
                let other_hits = state_hits.saturating_sub(1);
                for _ in window.hits.len()..other_hits {
                    window.hits.push_back(now);
                }
            }
            if rule.active_restriction_secs > 0 {
                let penalty = Duration::from_secs(rule.active_restriction_secs);
                self.penalty = Some(match self.penalty {
                    Some((existing, at)) => (existing.max(penalty), at),
                    None => (penalty, now),
                });
            }
        }
    }

    /// Tell the limiter that a request was refused. `retry_after` is the server's value; it is
    /// what `observe` already recorded as the active restriction, so the maximum of the two wins.
    pub fn penalise(&mut self, retry_after: Duration, now: Instant) {
        let wait = retry_after.max(self.wait(now));
        self.penalty = Some(match self.penalty {
            Some((existing, at)) => (existing.max(wait), at),
            None => (wait, now),
        });
    }

    /// Record that a request was sent now, so the sliding windows count it.
    pub fn record(&mut self, now: Instant) {
        for window in &mut self.windows {
            window.record(now);
        }
    }

    /// Clear an expired penalty so an old 429 does not block forever.
    pub fn prune(&mut self, now: Instant) {
        if let Some((until, at)) = self.penalty
            && now.saturating_duration_since(at) >= until
        {
            self.penalty = None;
        }
        for window in &mut self.windows {
            window.prune(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderValue;

    fn headers(state_15: &'static str, state_60: &'static str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("x-rate-limit-rules", HeaderValue::from_static("Account"));
        headers.insert(
            "x-rate-limit-account",
            HeaderValue::from_static("10:15:60,30:60:300"),
        );
        headers.insert(
            "x-rate-limit-account-state",
            HeaderValue::from_static(state_15),
        );
        headers.insert(
            "x-rate-limit-account-state",
            HeaderValue::from_static(state_60),
        );
        headers
    }

    fn rules() -> Vec<RateRule> {
        let mut headers = HeaderMap::new();
        headers.insert("x-rate-limit-rules", HeaderValue::from_static("Account"));
        headers.append(
            "x-rate-limit-account",
            HeaderValue::from_static("10:15:60,30:60:300"),
        );
        headers.append(
            "x-rate-limit-account-state",
            HeaderValue::from_static("1:15:0,1:60:0"),
        );
        parse_rate_limits(&headers)
    }

    fn trade2_headers(policy: &'static str, limit: &'static str, state: &'static str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("x-rate-limit-policy", HeaderValue::from_static(policy));
        headers.insert("x-rate-limit-rules", HeaderValue::from_static("Ip"));
        headers.insert("x-rate-limit-ip", HeaderValue::from_static(limit));
        headers.insert("x-rate-limit-ip-state", HeaderValue::from_static(state));
        headers
    }

    #[test]
    fn the_live_header_shape_parses_into_two_windows() {
        let rules = rules();
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0].name, "account");
        assert_eq!((rules[0].max_hits, rules[0].period_secs), (10, 15));
        assert_eq!((rules[1].max_hits, rules[1].period_secs), (30, 60));
        assert_eq!(rules[0].restricted_secs, 60);
        assert_eq!(rules[1].restricted_secs, 300);
        let _ = headers; // header case/duplicates are covered below
    }

    #[test]
    fn rule_names_are_case_insensitive() {
        let mut headers = HeaderMap::new();
        headers.insert("x-rate-limit-rules", HeaderValue::from_static("Ip,Client"));
        headers.insert("x-rate-limit-ip", HeaderValue::from_static("10:5:10"));
        headers.insert("x-rate-limit-ip-state", HeaderValue::from_static("1:5:0"));
        headers.insert("x-rate-limit-client", HeaderValue::from_static("2:60:120"));
        headers.insert(
            "x-rate-limit-client-state",
            HeaderValue::from_static("2:60:7"),
        );
        let parsed = parse_rate_limits(&headers);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].key(), "ip");
        assert_eq!(parsed[1].key(), "client");
        assert_eq!(parsed[1].active_restriction_secs, 7);
    }

    #[test]
    fn a_single_request_never_waits() {
        let now = Instant::now();
        let mut limiter = RateLimiter::default();
        limiter.observe(&rules(), now);
        assert!(limiter.wait(now).is_zero());
        limiter.record(now);
        assert!(limiter.wait(now).is_zero(), "1/10 and 1/30");
    }

    #[test]
    fn the_tenth_request_is_allowed_and_the_eleventh_waits_for_the_window() {
        let start = Instant::now();
        let mut limiter = RateLimiter::default();
        limiter.observe(&rules(), start);
        for index in 0..10 {
            let now = start + Duration::from_millis(index * 100);
            assert!(limiter.wait(now).is_zero(), "request {index} must not wait");
            limiter.record(now);
        }
        let now = start + Duration::from_secs(1);
        assert!(
            limiter.wait(now) >= Duration::from_secs(14),
            "the 11th request waits until the oldest hit leaves the 15 s window: {:?}",
            limiter.wait(now)
        );
        assert!(
            limiter.wait(start + Duration::from_secs(16)).is_zero(),
            "after the window rolls over it is free again"
        );
    }

    #[test]
    fn the_sixty_second_window_paces_a_long_read() {
        let start = Instant::now();
        let mut limiter = RateLimiter::default();
        limiter.observe(&rules(), start);
        // 30 hits over 30 s: the 15 s window allows 10; the 60 s window allows 30.
        for index in 0..30 {
            let mut now = start + Duration::from_secs(index);
            let wait = limiter.wait(now);
            now += wait;
            limiter.record(now);
        }
        // 31st hit must wait for the first of the 30 hits to leave the 60 s window.
        let now = start + Duration::from_secs(29);
        let wait = limiter.wait(now);
        assert!(
            wait >= Duration::from_secs(30) && wait <= Duration::from_secs(61),
            "unexpected wait {wait:?}"
        );
    }

    #[test]
    fn an_active_restriction_and_retry_after_are_both_honoured() {
        let start = Instant::now();
        let mut limiter = RateLimiter::default();
        let mut rule = rules();
        rule[0].active_restriction_secs = 60;
        limiter.observe(&rule, start);
        assert_eq!(limiter.wait(start), Duration::from_secs(60));

        limiter.penalise(Duration::from_secs(300), start);
        assert_eq!(limiter.wait(start), Duration::from_secs(300));
        limiter.prune(start + Duration::from_secs(301));
        assert!(limiter.wait(start + Duration::from_secs(301)).is_zero());
    }

    #[test]
    fn the_live_account_policy_is_two_separate_windows() {
        let start = Instant::now();
        let mut limiter = RateLimiter::default();
        limiter.observe(&rules(), start);
        assert_eq!(limiter.windows().len(), 2, "10:15:60 and 30:60:300");
        assert_eq!(limiter.windows()[0].max_hits, 10);
        assert_eq!(limiter.windows()[0].period, Duration::from_secs(15));
        assert_eq!(limiter.windows()[1].max_hits, 30);
        assert_eq!(limiter.windows()[1].period, Duration::from_secs(60));
    }

    #[test]
    fn the_live_trade2_search_policy_is_four_windows() {
        // docs/api-notes.md §15.2 `[LIVE 2026-12-21]`
        let headers = trade2_headers(
            "trade-search-request-limit",
            "5:10:60,15:60:300,30:300:1800,600:21600:3600",
            "1:10:0,2:60:0,5:300:0,15:21600:0",
        );
        let parsed = parse_rate_limits(&headers);
        assert_eq!(parsed.len(), 4);
        assert_eq!(parsed[0].name, "ip");
        assert_eq!(
            (
                parsed[0].max_hits,
                parsed[0].period_secs,
                parsed[0].restricted_secs
            ),
            (5, 10, 60)
        );
        assert_eq!(
            (
                parsed[1].max_hits,
                parsed[1].period_secs,
                parsed[1].restricted_secs
            ),
            (15, 60, 300)
        );
        assert_eq!(
            (
                parsed[2].max_hits,
                parsed[2].period_secs,
                parsed[2].restricted_secs
            ),
            (30, 300, 1800)
        );
        assert_eq!(
            (
                parsed[3].max_hits,
                parsed[3].period_secs,
                parsed[3].restricted_secs
            ),
            (600, 21600, 3600)
        );
        assert_eq!(
            (
                parsed[0].current_hits,
                parsed[0].state_period_secs,
                parsed[0].active_restriction_secs
            ),
            (1, 10, 0)
        );

        let start = Instant::now();
        let mut limiter = RateLimiter::default();
        limiter.observe(&parsed, start);
        let windows = limiter.windows();
        assert_eq!(windows.len(), 4);
        let shapes: Vec<(usize, u64)> = windows
            .iter()
            .map(|window| (window.max_hits, window.period.as_secs()))
            .collect();
        assert_eq!(shapes, vec![(5, 10), (15, 60), (30, 300), (600, 21600)]);
    }

    #[test]
    fn the_live_trade2_fetch_policy_is_four_windows() {
        // docs/api-notes.md §15.2 `[LIVE 2026-12-21]`
        let headers = trade2_headers(
            "trade-fetch-request-limit",
            "12:4:10,16:12:300,50:300:300,1000:21600:1800",
            "1:4:0,1:12:0,2:300:0,20:21600:0",
        );
        let parsed = parse_rate_limits(&headers);
        assert_eq!(parsed.len(), 4);
        assert_eq!(
            (
                parsed[0].max_hits,
                parsed[0].period_secs,
                parsed[0].restricted_secs
            ),
            (12, 4, 10)
        );
        assert_eq!(
            (
                parsed[1].max_hits,
                parsed[1].period_secs,
                parsed[1].restricted_secs
            ),
            (16, 12, 300)
        );
        assert_eq!(
            (
                parsed[2].max_hits,
                parsed[2].period_secs,
                parsed[2].restricted_secs
            ),
            (50, 300, 300)
        );
        assert_eq!(
            (
                parsed[3].max_hits,
                parsed[3].period_secs,
                parsed[3].restricted_secs
            ),
            (1000, 21600, 1800)
        );

        let start = Instant::now();
        let mut limiter = RateLimiter::default();
        limiter.observe(&parsed, start);
        let windows = limiter.windows();
        assert_eq!(windows.len(), 4);
        let shapes: Vec<(usize, u64)> = windows
            .iter()
            .map(|window| (window.max_hits, window.period.as_secs()))
            .collect();
        assert_eq!(shapes, vec![(12, 4), (16, 12), (50, 300), (1000, 21600)]);
    }

    #[test]
    fn server_state_hits_from_other_requests_are_counted() {
        // Live >100-listing scan: the server's state already had one other hit in the 10 s
        // window, so the fifth request was refused. The response state includes the current
        // request; excess over our local history must be carried into the limiter.
        let headers = trade2_headers(
            "trade-search-request-limit",
            "5:10:60,15:60:300,30:300:1800,600:21600:3600",
            "4:10:0,4:60:0,4:300:0,40:21600:0",
        );
        let parsed = parse_rate_limits(&headers);
        let start = Instant::now();
        let mut limiter = RateLimiter::default();
        limiter.observe(&parsed, start);
        limiter.record(start);
        assert_eq!(
            limiter.windows()[0].hits.len(),
            4,
            "three server-side hits plus this request"
        );
        assert!(limiter.wait(start).is_zero(), "one hit still fits");
        limiter.record(start);
        let wait = limiter.wait(start);
        assert!(
            wait >= Duration::from_secs(9) && wait <= Duration::from_secs(10),
            "the sixth hit waits for the 10 s window: {wait:?}"
        );
    }

    #[test]
    fn the_live_trade2_policies_pace_requests_at_their_window_limits() {
        // Search: the 6th request in 10 s waits for the oldest of 5 hits to leave the 10 s window.
        let headers = trade2_headers(
            "trade-search-request-limit",
            "5:10:60,15:60:300,30:300:1800,600:21600:3600",
            "1:10:0,2:60:0,5:300:0,15:21600:0",
        );
        let parsed = parse_rate_limits(&headers);
        let start = Instant::now();
        let mut search = RateLimiter::default();
        search.observe(&parsed, start);
        for index in 0..5 {
            let now = start + Duration::from_secs(index);
            assert!(search.wait(now).is_zero(), "search hit {index}");
            search.record(now);
        }
        let wait = search.wait(start + Duration::from_secs(5));
        assert!(
            wait >= Duration::from_secs(4) && wait <= Duration::from_secs(5),
            "unexpected 6th-search wait {wait:?}"
        );

        // Fetch: the 13th request in 4 s waits for the first hit to leave the 4 s window.
        let headers = trade2_headers(
            "trade-fetch-request-limit",
            "12:4:10,16:12:300,50:300:300,1000:21600:1800",
            "1:4:0,1:12:0,2:300:0,20:21600:0",
        );
        let parsed = parse_rate_limits(&headers);
        let start = Instant::now();
        let mut fetch = RateLimiter::default();
        fetch.observe(&parsed, start);
        for index in 0..12 {
            let now = start + Duration::from_millis(index);
            assert!(fetch.wait(now).is_zero(), "fetch hit {index}");
            fetch.record(now);
        }
        let wait = fetch.wait(start + Duration::from_secs(1));
        assert!(
            wait >= Duration::from_secs(2) && wait <= Duration::from_secs(3),
            "unexpected 13th-fetch wait {wait:?}"
        );
    }
}
