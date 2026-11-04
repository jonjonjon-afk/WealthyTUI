//! `stash-tui auth check`: exactly one `GET /stash`, no database, no POST.
//!
//! The output is intentionally small and script-friendly:
//! `OK lastSynced=... tabs=N items=N`, `EXPIRED`, `NO_CREDENTIAL`, or `UNEXPECTED reason`.

use crate::clock::Clock;
use crate::credentials::CredentialError;
use crate::model::Timestamp;
use crate::providers::ProviderError;
use crate::providers::wealthy::WealthyExileProvider;
use crate::timefmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthCheck {
    Ok {
        last_synced: Timestamp,
        tabs: usize,
        items: usize,
    },
    Expired,
    NoCredential,
    Unexpected(String),
}

impl AuthCheck {
    pub fn is_ok(&self) -> bool {
        matches!(self, Self::Ok { .. })
    }

    /// Exactly one line, never containing a cookie value.
    pub fn line(&self) -> String {
        match self {
            Self::Ok {
                last_synced,
                tabs,
                items,
            } => format!(
                "OK lastSynced={} tabs={tabs} items={items}",
                timefmt::format_iso8601(*last_synced)
            ),
            Self::Expired => "EXPIRED".to_owned(),
            Self::NoCredential => "NO_CREDENTIAL".to_owned(),
            Self::Unexpected(reason) => format!("UNEXPECTED {reason}"),
        }
    }
}

/// Map a credential-loading failure without touching the network.
pub fn credential_failure(error: &CredentialError) -> AuthCheck {
    match error {
        CredentialError::Missing => AuthCheck::NoCredential,
        // Never include the path or the underlying error text: they are not secrets, but the
        // output should stay stable for scripts and the user only needs the class.
        _ => AuthCheck::Unexpected("credential_file".to_owned()),
    }
}

/// One read through the real provider client. The caller owns the provider, so tests can point it at
/// a wiremock server; the CLI always constructs the real `https://wealthyexile.com` base URL.
pub fn check(provider: &WealthyExileProvider, clock: &dyn Clock) -> AuthCheck {
    if let Err(error) = provider.load_credential() {
        return credential_failure(&error);
    }
    match provider.read_once(clock) {
        Ok(data) => AuthCheck::Ok {
            last_synced: data.synced_at,
            tabs: data.tabs.len(),
            items: data.items.len(),
        },
        Err(ProviderError::SessionExpired { .. }) => AuthCheck::Expired,
        Err(ProviderError::RateLimited { .. }) => AuthCheck::Unexpected("status=429".to_owned()),
        Err(ProviderError::Server { status, .. }) => {
            AuthCheck::Unexpected(format!("status={status}"))
        }
        Err(ProviderError::Timeout { .. }) => AuthCheck::Unexpected("timeout".to_owned()),
        Err(ProviderError::Malformed { .. }) => AuthCheck::Unexpected("malformed".to_owned()),
        Err(ProviderError::Empty { .. }) => AuthCheck::Unexpected("empty".to_owned()),
        Err(ProviderError::Unavailable { .. }) | Err(ProviderError::NotImplemented { .. }) => {
            AuthCheck::Unexpected("unavailable".to_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::{CookieForm, CredentialOrigin, Credentials, Secret};
    use crate::model::Game;
    use crate::providers::wealthy::WealthyConfig;

    struct MockSpec {
        status: u16,
        body: &'static str,
        location: Option<&'static str>,
    }

    fn check_against<F>(spec: MockSpec, verify: F)
    where
        F: FnOnce(AuthCheck),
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
                if let Some(location) = spec.location {
                    response = response.insert_header("location", location);
                }
                Mock::given(method("GET"))
                    .and(path("/stash"))
                    .respond_with(response)
                    .expect(1)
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
        let provider = WealthyExileProvider::new(WealthyConfig {
            game: Game::Poe1,
            allow_sync_post: false,
            base_url: uri,
            timeout: std::time::Duration::from_secs(2),
        })
        .unwrap()
        .with_cookie_header(Secret::new("alpha=fake; beta=fake"));
        let clock = crate::FakeClock::new(1_800_000_000_000);
        verify(check(&provider, &clock));
        let _ = stop_tx.send(());
        handle.join().unwrap();
    }

    #[test]
    fn ok_reports_last_sync_tabs_and_items() {
        check_against(
            MockSpec {
                status: 200,
                body: include_str!("../tests/fixtures/wealthy/stash.html"),
                location: None,
            },
            |result| {
                assert_eq!(
                    result.line(),
                    "OK lastSynced=2026-11-04T22:09:17Z tabs=3 items=4"
                );
            },
        );
    }

    #[test]
    fn auth_and_login_pages_are_expired() {
        check_against(
            MockSpec {
                status: 401,
                body: "",
                location: None,
            },
            |result| assert_eq!(result.line(), "EXPIRED"),
        );
        check_against(
            MockSpec {
                status: 307,
                body: "",
                location: Some("/login"),
            },
            |result| assert_eq!(result.line(), "EXPIRED"),
        );
        check_against(
            MockSpec {
                status: 200,
                body: include_str!("../tests/fixtures/wealthy/login.html"),
                location: None,
            },
            |result| assert_eq!(result.line(), "EXPIRED"),
        );
    }

    #[test]
    fn other_failures_are_unexpected_without_secrets() {
        check_against(
            MockSpec {
                status: 500,
                body: "boom",
                location: None,
            },
            |result| {
                assert_eq!(result.line(), "UNEXPECTED status=500");
                assert!(!result.line().contains("fake"));
            },
        );
        check_against(
            MockSpec {
                status: 200,
                body: "<html>garbage</html>",
                location: None,
            },
            |result| assert_eq!(result.line(), "EXPIRED"),
        );
    }

    #[test]
    fn missing_credentials_are_reported_without_a_request() {
        assert_eq!(
            credential_failure(&CredentialError::Missing).line(),
            "NO_CREDENTIAL"
        );
        let insecure = CredentialError::InsecurePermissions {
            path: "/tmp/fake".into(),
        };
        assert_eq!(
            credential_failure(&insecure).line(),
            "UNEXPECTED credential_file"
        );
    }

    #[test]
    fn injected_header_keeps_its_form() {
        let credentials = Credentials {
            cookie: Secret::new("alpha=one; beta=two"),
            form: CookieForm::Header,
            origin: CredentialOrigin::Injected,
        };
        assert_eq!(credentials.header_value("session"), "alpha=one; beta=two");
    }
}
