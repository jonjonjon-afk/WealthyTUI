//! Typed sync failures and their user-facing text. No raw bodies, cookies or secrets may appear in
//! the status bar or logs.

use std::time::Duration;

/// Named HTTP client timeouts (used by the real providers in M6).
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
pub const TOTAL_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncError {
    AuthExpired,
    RateLimited {
        retry_after: u64,
    },
    Timeout,
    Server(u16),
    /// The poe.ninja market API failed (the stash read itself may have succeeded).
    Market(u16),
    /// The official Path of Exile API returned HTTP 5xx.
    ApiServer(u16),
    /// The OAuth token is valid but does not grant the requested resource (HTTP 403).
    Forbidden(String),
    Malformed(String),
    Empty,
    /// The official source has no tracked tabs, so nothing was read.
    NoTrackedTabs,
    PartialTabs {
        ok: usize,
        failed: Vec<String>,
    },
    Unavailable,
    /// The source refused or does not expose the requested resource, with the provider's detail
    /// (for example the official API's 404 for the not-yet-enabled PoE2 realm).
    UnavailableDetail(String),
    ThrottledLocal {
        wait: u64,
    },
    /// A result so far below the last snapshot that writing it would create a fake wealth dip.
    Suspicious,
}

impl SyncError {
    /// Replace a failure whose text names the wrong source with the right one.
    ///
    /// Providers map their HTTP failures into the same variants; the official API's 5xx must not
    /// read "Wealthy Exile server error" when the user is on `--source ggg`.
    pub fn in_context(source: &str, error: SyncError) -> SyncError {
        match (source, &error) {
            ("ggg" | "public", SyncError::Server(status)) => SyncError::ApiServer(*status),
            _ => error,
        }
    }

    /// Sample values used by the documentation test. Keep one per variant.
    pub fn all() -> Vec<SyncError> {
        vec![
            SyncError::AuthExpired,
            SyncError::RateLimited { retry_after: 42 },
            SyncError::Timeout,
            SyncError::Server(503),
            SyncError::Market(502),
            SyncError::ApiServer(503),
            SyncError::Forbidden("the token was not granted account:stashes (HTTP 403)".to_owned()),
            SyncError::Malformed("unexpected field".to_owned()),
            SyncError::Empty,
            SyncError::NoTrackedTabs,
            SyncError::PartialTabs {
                ok: 11,
                failed: vec!["Gem Stash".to_owned()],
            },
            SyncError::Unavailable,
            SyncError::UnavailableDetail(
                "Path of Exile 2 is not available on the official API yet (HTTP 404)".to_owned(),
            ),
            SyncError::ThrottledLocal { wait: 42 },
            SyncError::Suspicious,
        ]
    }

    pub fn variant_name(&self) -> &'static str {
        match self {
            Self::AuthExpired => "AuthExpired",
            Self::RateLimited { .. } => "RateLimited",
            Self::Timeout => "Timeout",
            Self::Server(_) => "Server",
            Self::Market(_) => "Market",
            Self::ApiServer(_) => "ApiServer",
            Self::Forbidden(_) => "Forbidden",
            Self::Malformed(_) => "Malformed",
            Self::Empty => "Empty",
            Self::NoTrackedTabs => "NoTrackedTabs",
            Self::PartialTabs { .. } => "PartialTabs",
            Self::Unavailable => "Unavailable",
            Self::UnavailableDetail(_) => "UnavailableDetail",
            Self::ThrottledLocal { .. } => "ThrottledLocal",
            Self::Suspicious => "Suspicious",
        }
    }

    /// Exactly one readable status-bar line. Never includes a response body.
    pub fn status_text(&self) -> String {
        match self {
            Self::AuthExpired => "Session expired — press L for login help".to_owned(),
            Self::RateLimited { retry_after } => {
                format!("Rate limited — retrying in {retry_after}s")
            }
            Self::Timeout => "Sync timed out — try again".to_owned(),
            Self::Server(status) => format!("Wealthy Exile server error (HTTP {status})"),
            Self::Market(status) => format!("poe.ninja market error (HTTP {status})"),
            Self::ApiServer(status) => {
                format!("Path of Exile API server error (HTTP {status})")
            }
            Self::Forbidden(reason) => {
                format!(
                    "Path of Exile refused the request: {}",
                    sanitize_detail(reason)
                )
            }
            Self::Malformed(reason) => {
                format!("Could not read stash data: {}", sanitize_detail(reason))
            }
            Self::Empty => "Empty stash returned — snapshot ignored".to_owned(),
            Self::NoTrackedTabs => {
                "No stash tabs tracked — press T to choose tabs to read".to_owned()
            }
            Self::PartialTabs { ok, failed } => {
                let total = ok + failed.len();
                format!("{ok}/{total} tabs synced ({} stale)", failed.join(", "))
            }
            Self::Unavailable => "Wealthy Exile is unavailable — check your connection".to_owned(),
            Self::UnavailableDetail(detail) => {
                format!("Source unavailable — {}", sanitize_detail(detail))
            }
            Self::ThrottledLocal { wait } => format!("Next sync in {wait}s"),
            Self::Suspicious => {
                "Suspicious sync result ignored — keeping the last good snapshot".to_owned()
            }
        }
    }

    /// What the user should do, for `src/errors.md`.
    pub fn advice(&self) -> &'static str {
        match self {
            Self::AuthExpired => {
                "Press L in the app (or run `wealthytui auth login`), log in, save the cookie with scripts/we_cookie.py, then retry."
            }
            Self::RateLimited { .. } => {
                "Wait for the retry delay; the next sync is blocked until then."
            }
            Self::Timeout => "Check the connection and press Sync again.",
            Self::Server(_) => "Wait and retry; the server or upstream is failing.",
            Self::Market(_) => {
                "Wait and retry; the poe.ninja market API is failing. The stash read is unchanged."
            }
            Self::ApiServer(_) => "Wait and retry; the official Path of Exile API is failing.",
            Self::Forbidden(_) => {
                "Re-run `wealthytui auth oauth login` and make sure `account:stashes` was granted."
            }
            Self::Malformed(_) => {
                "Update the app or report the parser failure; no snapshot was written."
            }
            Self::Empty => "Check the Wealthy Exile stash sync; no snapshot was written.",
            Self::NoTrackedTabs => {
                "Open the tab tracker (T) and tick up to 10 tabs; no snapshot was written."
            }
            Self::PartialTabs { .. } => {
                "The stale tabs kept their previous items; sync again later."
            }
            Self::Unavailable => "Start the source or check the network; no snapshot was written.",
            Self::UnavailableDetail(_) => {
                "Read the detail; check the network, the league, or whether the API exposes this game yet. No snapshot was written."
            }
            Self::ThrottledLocal { .. } => "Wait for the countdown shown in the status bar.",
            Self::Suspicious => "No snapshot was written; verify the source and sync again.",
        }
    }
}

/// Remove line breaks and cap the length so a parser detail cannot leak a body into the UI/logs.
fn sanitize_detail(reason: &str) -> String {
    let one_line: String = reason
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .take(200)
        .collect();
    let redacted: Vec<String> = one_line
        .split_whitespace()
        .map(|token| {
            let lower = token.to_ascii_lowercase();
            if lower.contains("cookie=")
                || lower.contains("session=")
                || lower.contains("authorization")
                || lower.contains("bearer")
            {
                "[redacted]".to_owned()
            } else {
                token.to_owned()
            }
        })
        .collect();
    redacted
        .join(" ")
        .chars()
        .take(80)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Wealthy Exile redirects an expired session to `/login`. This behaviour was observed in M0 for an
/// unauthenticated request but is **UNVERIFIED for expired authenticated sessions**; keep the rule
/// here so it is a one-line change after a real capture.
pub fn redirect_to_login(location: Option<&str>) -> bool {
    location.is_some_and(|value| value.contains("/login"))
}

/// Map an HTTP response shape to a typed error.
///
/// `retry_after` is the server's `Retry-After` in seconds, when present.
pub fn classify_http(
    status: u16,
    location: Option<&str>,
    retry_after: Option<u64>,
) -> Option<SyncError> {
    if status == 401 || (300..400).contains(&status) && redirect_to_login(location) {
        return Some(SyncError::AuthExpired);
    }
    if status == 429 {
        return Some(SyncError::RateLimited {
            retry_after: retry_after.unwrap_or(60),
        });
    }
    if (500..600).contains(&status) {
        return Some(SyncError::Server(status));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_variant_has_a_documented_row() {
        let docs = include_str!("errors.md");
        for error in &SyncError::all() {
            assert!(
                docs.contains(error.variant_name()),
                "missing row for {}",
                error.variant_name()
            );
            assert!(
                docs.contains(&error.status_text()),
                "missing status text for {}: {}",
                error.variant_name(),
                error.status_text()
            );
            assert!(!error.advice().is_empty());
        }
    }

    #[test]
    fn official_api_errors_are_named_after_the_official_api() {
        // A 5xx from the official source must not read "Wealthy Exile server error".
        let text = SyncError::in_context("ggg", SyncError::Server(502)).status_text();
        assert_eq!(text, "Path of Exile API server error (HTTP 502)");
        assert_eq!(
            SyncError::in_context("public", SyncError::Server(502)).status_text(),
            "Path of Exile API server error (HTTP 502)"
        );
        assert_eq!(
            SyncError::in_context("live", SyncError::Server(502)).status_text(),
            "Wealthy Exile server error (HTTP 502)"
        );
        assert_eq!(
            SyncError::in_context("ggg", SyncError::Timeout).status_text(),
            SyncError::Timeout.status_text(),
            "other variants are unchanged"
        );
    }

    #[test]
    fn auth_expired_covers_401_and_the_login_redirect() {
        assert_eq!(classify_http(401, None, None), Some(SyncError::AuthExpired));
        assert_eq!(
            classify_http(307, Some("/login"), None),
            Some(SyncError::AuthExpired)
        );
        assert_eq!(
            classify_http(
                302,
                Some("https://wealthyexile.com/login?next=/stash"),
                None
            ),
            Some(SyncError::AuthExpired)
        );
        assert_eq!(classify_http(302, Some("/stash"), None), None);
        assert!(redirect_to_login(Some("/login")));
        assert!(!redirect_to_login(Some("/stash")));
        assert!(!redirect_to_login(None));
    }

    #[test]
    fn rate_limit_and_server_status_map_to_typed_errors() {
        assert_eq!(
            classify_http(429, None, Some(17)),
            Some(SyncError::RateLimited { retry_after: 17 })
        );
        assert_eq!(
            classify_http(429, None, None),
            Some(SyncError::RateLimited { retry_after: 60 })
        );
        assert_eq!(classify_http(503, None, None), Some(SyncError::Server(503)));
        assert_eq!(classify_http(404, None, None), None);
    }

    #[test]
    fn malformed_details_are_single_line_and_capped() {
        let error = SyncError::Malformed("cookie=secret\nvalue".to_owned());
        let text = error.status_text();
        assert!(!text.contains('\n'));
        assert!(text.len() < 120);
        let long = SyncError::Malformed("x".repeat(500));
        assert!(long.status_text().len() < 130);
        let secret = SyncError::Malformed("cookie=super-secret session=abcdef".to_owned());
        assert!(!secret.status_text().contains("super-secret"));
        assert!(!secret.status_text().contains("abcdef"));
    }

    #[test]
    fn timeout_constants_are_named() {
        assert_eq!(CONNECT_TIMEOUT, Duration::from_secs(10));
        assert_eq!(TOTAL_TIMEOUT, Duration::from_secs(30));
    }
}
