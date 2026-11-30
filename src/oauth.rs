//! Path of Exile OAuth 2.1 (Authorization Code + PKCE) for the official stash API.
//!
//! This is deliberately separate from the Wealthy Exile cookie flow. It only knows how to obtain,
//! refresh and store a public-client token; the provider in [`crate::providers::ggg`] uses it.
//!
//! Security rules:
//! - the token file is written atomically with mode `0600`;
//! - access and refresh tokens never appear in `Debug`, errors or logs;
//! - the callback state is generated per login and checked before the code is exchanged;
//! - the PKCE verifier is 32 random bytes, never reused.

use std::ffi::OsStr;
use std::fmt;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::clock::Clock;
use crate::model::Timestamp;
use crate::private_file::{self, CredentialError};

pub const DEFAULT_CLIENT_ID: &str = "archpoe2currencytracker";
pub const DEFAULT_AUTHORIZATION_URL: &str = "https://www.pathofexile.com/oauth/authorize";
pub const DEFAULT_TOKEN_URL: &str = "https://www.pathofexile.com/oauth/token";
pub const DEFAULT_REDIRECT_URI: &str = "http://localhost:8080";
pub const DEFAULT_SCOPES: &[&str] = &["account:stashes", "account:leagues"];
/// Project contact compiled into the app for GGG's required User-Agent header. A project URL is
/// accepted by GGG's Developer Guidelines and keeps a personal address out of the published app.
/// `--oauth-contact` / `GGG_API_CONTACT` and the saved contact file override it.
pub const DEFAULT_CONTACT: &str = "https://github.com/jonjonjon-afk/WealthyTUI";
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(300);
/// Refresh this long before the access token actually expires, so a sync never races the clock.
pub const REFRESH_SKEW_MS: i64 = 60_000;
/// Public clients get a 10-hour access token. Used only when the response omits `expires_in`.
pub const FALLBACK_ACCESS_TOKEN_MS: i64 = 10 * 60 * 60 * 1_000;
const MAX_TOKEN_BODY_BYTES: usize = 1024 * 1024;
const MAX_CALLBACK_BYTES: usize = 16 * 1024;
const USER_AGENT_SUFFIX: &str = "wealthytui";

#[derive(Debug, Clone)]
pub struct OAuthConfig {
    pub authorization_url: String,
    pub token_url: String,
    pub client_id: String,
    pub redirect_uri: String,
    pub scopes: Vec<String>,
    /// Contact string required by GGG's User-Agent policy.
    pub contact: String,
}

impl OAuthConfig {
    pub fn new(contact: impl Into<String>) -> Self {
        Self {
            authorization_url: DEFAULT_AUTHORIZATION_URL.to_owned(),
            token_url: DEFAULT_TOKEN_URL.to_owned(),
            client_id: DEFAULT_CLIENT_ID.to_owned(),
            redirect_uri: DEFAULT_REDIRECT_URI.to_owned(),
            scopes: DEFAULT_SCOPES
                .iter()
                .map(|scope| (*scope).to_owned())
                .collect(),
            contact: contact.into(),
        }
    }

    pub fn scope_string(&self) -> String {
        self.scopes.join(" ")
    }

    pub fn user_agent(&self) -> String {
        format!(
            "OAuth {}/{} (contact: {}) {}",
            self.client_id,
            env!("CARGO_PKG_VERSION"),
            self.contact,
            USER_AGENT_SUFFIX
        )
    }

    /// Validate the values that GGG will reject or that could corrupt the User-Agent header.
    pub fn validate(&self) -> Result<(), OAuthError> {
        if self.client_id.trim().is_empty() {
            return Err(OAuthError::Config(
                "the OAuth client id is empty".to_owned(),
            ));
        }
        if !self.client_id.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.')
        }) {
            return Err(OAuthError::Config(
                "the OAuth client id contains unsupported characters".to_owned(),
            ));
        }
        let contact = self.contact.trim();
        if contact.is_empty() {
            return Err(OAuthError::Config(
                "a contact is required; pass --oauth-contact <email>".to_owned(),
            ));
        }
        if contact.len() > 200 || contact.chars().any(char::is_control) {
            return Err(OAuthError::Config(
                "the OAuth contact must be one printable line, at most 200 characters".to_owned(),
            ));
        }
        if self.scopes.is_empty() {
            return Err(OAuthError::Config(
                "no OAuth scopes were requested".to_owned(),
            ));
        }
        if !self.redirect_uri.starts_with("http://localhost:")
            && !self.redirect_uri.starts_with("http://127.0.0.1:")
        {
            return Err(OAuthError::Config(
                "the redirect URI must be a local http:// URI".to_owned(),
            ));
        }
        Ok(())
    }
}

impl Default for OAuthConfig {
    fn default() -> Self {
        Self::new("")
    }
}

#[derive(Debug, thiserror::Error)]
pub enum OAuthError {
    #[error("OAuth configuration: {0}")]
    Config(String),
    #[error("no Path of Exile OAuth token is saved; run `wealthytui auth oauth login`")]
    Missing,
    #[error("the Path of Exile OAuth token has expired; run `wealthytui auth oauth login`")]
    Expired,
    #[error("the Path of Exile OAuth token was rejected: {0}")]
    Rejected(String),
    #[error("the authorization request was rejected: {0}")]
    Authorization(String),
    #[error("the authorization callback state did not match; start the login again")]
    StateMismatch,
    #[error("the authorization callback did not include a code")]
    MissingCode,
    #[error("the authorization callback did not arrive within {0:?}")]
    Timeout(Duration),
    #[error("could not listen for the authorization callback: {0}")]
    Listen(String),
    #[error("could not read or write the OAuth token file: {0}")]
    Io(String),
    #[error("the OAuth token file {path} is accessible by other users; chmod 600 it")]
    InsecurePermissions { path: PathBuf },
    #[error("could not obtain secure random bytes: {0}")]
    Random(String),
    #[error("the OAuth token response was malformed: {0}")]
    Malformed(String),
}

impl From<CredentialError> for OAuthError {
    fn from(error: CredentialError) -> Self {
        match error {
            CredentialError::InsecurePermissions { path } => Self::InsecurePermissions { path },
            other => Self::Io(other.to_string()),
        }
    }
}

/// Tokens saved on disk. The `Debug` implementation never prints either token.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredTokens {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    /// Absolute Unix milliseconds. The token is refreshed before this time.
    pub expires_at: Timestamp,
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub username: Option<String>,
    pub client_id: String,
    pub contact: String,
    #[serde(default)]
    pub token_type: Option<String>,
}

impl fmt::Debug for StoredTokens {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StoredTokens")
            .field("access_token", &"[redacted]")
            .field(
                "refresh_token",
                &self.refresh_token.as_ref().map(|_| "[redacted]"),
            )
            .field("expires_at", &self.expires_at)
            .field("scope", &self.scope)
            .field("username", &self.username)
            .field("client_id", &self.client_id)
            .field("contact", &self.contact)
            .field("token_type", &self.token_type)
            .finish()
    }
}

impl StoredTokens {
    pub fn has_scope(&self, scope: &str) -> bool {
        self.scope
            .split_whitespace()
            .any(|granted| granted == scope)
    }

    pub fn needs_refresh(&self, now: Timestamp) -> bool {
        self.expires_at <= now.saturating_add(REFRESH_SKEW_MS)
    }

    pub fn user_agent(&self) -> String {
        format!(
            "OAuth {}/{} (contact: {}) {}",
            self.client_id,
            env!("CARGO_PKG_VERSION"),
            self.contact,
            USER_AGENT_SUFFIX
        )
    }
}

#[derive(Debug, Clone)]
pub struct LoginResult {
    pub tokens: StoredTokens,
    pub saved_path: PathBuf,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<u64>,
    #[serde(default)]
    scope: Option<String>,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    token_type: Option<String>,
}

#[derive(Deserialize)]
struct TokenErrorResponse {
    error: String,
    #[serde(default)]
    error_description: Option<String>,
}

/// The platform config file for the official OAuth token.
pub fn default_token_path() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "wealthytui")
        .map(|dirs| dirs.config_dir().join("ggg-oauth.json"))
}

/// The platform file that remembers the GGG User-Agent contact between logins.
pub fn default_contact_path() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "wealthytui")
        .map(|dirs| dirs.config_dir().join("oauth-contact"))
}

pub fn load_contact(path: &Path) -> Result<Option<String>, OAuthError> {
    Ok(private_file::read_private_file(path)?
        .map(|text| text.trim().to_owned())
        .filter(|contact| !contact.is_empty()))
}

/// Save the User-Agent contact as a private (`0600`) file, validating it the same way as
/// [`OAuthConfig::validate`].
pub fn save_contact(path: &Path, contact: &str) -> Result<(), OAuthError> {
    let contact = contact.trim();
    if contact.is_empty() {
        return Err(OAuthError::Config(
            "a contact is required; pass --oauth-contact <email>".to_owned(),
        ));
    }
    if contact.len() > 200 || contact.chars().any(char::is_control) {
        return Err(OAuthError::Config(
            "the OAuth contact must be one printable line, at most 200 characters".to_owned(),
        ));
    }
    private_file::save_private_file(path, contact)?;
    Ok(())
}

/// Pick the User-Agent contact for a login without prompting.
///
/// Order: an explicit `--oauth-contact`/`GGG_API_CONTACT`, the saved contact file, the contact
/// stored with an existing token (even one that has expired), then the compiled-in default. A
/// contact from the flag or token is written to the contact file so it survives
/// `auth oauth logout` and refresh-token expiry. The compiled-in default is not written to disk,
/// so upgrading the app can still change it.
pub fn resolve_contact(
    explicit: Option<String>,
    token_path: &Path,
    contact_path: &Path,
    default_contact: &str,
) -> Result<Option<String>, OAuthError> {
    if let Some(contact) = explicit.filter(|contact| !contact.trim().is_empty()) {
        save_contact(contact_path, &contact)?;
        return Ok(Some(contact.trim().to_owned()));
    }
    if let Some(contact) = load_contact(contact_path)? {
        return Ok(Some(contact));
    }
    // A malformed or insecure token file is not fatal here: the caller already handles that
    // error, and its contact may still be reusable when only the refresh token is dead.
    if let Ok(Some(tokens)) = load_tokens(token_path) {
        let contact = tokens.contact.trim().to_owned();
        if !contact.is_empty() {
            save_contact(contact_path, &contact)?;
            return Ok(Some(contact));
        }
    }
    let default_contact = default_contact.trim();
    Ok((!default_contact.is_empty()).then(|| default_contact.to_owned()))
}

pub fn new_code_verifier() -> Result<String, OAuthError> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| OAuthError::Random(error.to_string()))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

pub fn code_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

pub fn new_state() -> Result<String, OAuthError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| OAuthError::Random(error.to_string()))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub fn authorization_url(
    config: &OAuthConfig,
    code_challenge: &str,
    state: &str,
) -> Result<String, OAuthError> {
    config.validate()?;
    if code_challenge.is_empty() || state.is_empty() {
        return Err(OAuthError::Config(
            "the PKCE challenge and state must not be empty".to_owned(),
        ));
    }
    Ok(format!(
        "{}?client_id={}&response_type=code&scope={}&state={}&redirect_uri={}&code_challenge={}&code_challenge_method=S256",
        config.authorization_url,
        percent_encode(&config.client_id),
        percent_encode(&config.scope_string()),
        percent_encode(state),
        percent_encode(&config.redirect_uri),
        percent_encode(code_challenge),
    ))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CallbackRequest {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
    pub error_description: Option<String>,
}

/// Parse the request target from the browser's callback (`/?code=…&state=…`).
pub fn parse_callback_target(target: &str) -> Option<CallbackRequest> {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if !matches!(path, "" | "/" | "/callback") {
        return None;
    }
    let mut request = CallbackRequest::default();
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let value = percent_decode(value);
        match key {
            "code" => request.code = Some(value),
            "state" => request.state = Some(value),
            "error" => request.error = Some(value),
            "error_description" => request.error_description = Some(value),
            _ => {}
        }
    }
    Some(request)
}

/// Start listening on the local redirect URI. Called before the browser is opened so the callback
/// cannot race the listener.
pub fn bind_callback_listener(redirect_uri: &str) -> Result<Vec<TcpListener>, OAuthError> {
    let (host, port) = parse_bind_address(redirect_uri)?;
    if host == "localhost" {
        // IPv4 is the primary listener. If it cannot bind, fail with the actionable message
        // instead of silently proceeding on IPv6 (the browser may then reach the other program).
        let ipv4 = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let primary = TcpListener::bind(ipv4).map_err(|error| listen_error(ipv4, error))?;
        primary
            .set_nonblocking(true)
            .map_err(|error| OAuthError::Listen(error.to_string()))?;
        let mut listeners = vec![primary];
        // IPv6 is optional; some systems have it disabled. Never fail the login over it.
        let ipv6 = SocketAddr::from((Ipv6Addr::LOCALHOST, port));
        if let Ok(secondary) = TcpListener::bind(ipv6)
            && secondary.set_nonblocking(true).is_ok()
        {
            listeners.push(secondary);
        }
        return Ok(listeners);
    }
    let ip: IpAddr = host.parse().map_err(|_| {
        OAuthError::Config(format!(
            "the redirect URI host {host:?} is not an IP address"
        ))
    })?;
    let address = SocketAddr::new(ip, port);
    let listener = TcpListener::bind(address).map_err(|error| listen_error(address, error))?;
    listener
        .set_nonblocking(true)
        .map_err(|error| OAuthError::Listen(error.to_string()))?;
    Ok(vec![listener])
}

fn listen_error(address: SocketAddr, error: std::io::Error) -> OAuthError {
    let port = address.port();
    if error.kind() == std::io::ErrorKind::AddrInUse {
        OAuthError::Listen(format!(
            "port {port} is already in use ({address}); stop the program listening on it \
             (`ss -ltnp 'sport = :{port}'`) or register another local redirect URI and pass \
             `--oauth-redirect <URL>`"
        ))
    } else {
        OAuthError::Listen(format!("{address}: {error}"))
    }
}

/// Bind and wait for one authorization callback. Used by tests and by [`login`] indirectly.
pub fn wait_for_callback(
    redirect_uri: &str,
    expected_state: &str,
    timeout: Duration,
) -> Result<String, OAuthError> {
    let listeners = bind_callback_listener(redirect_uri)?;
    wait_for_callback_on(&listeners, expected_state, timeout)
}

enum CallbackOutcome {
    Code(String),
    Authorization(String),
    MissingCode,
    Ignored,
}

/// Read and answer one local callback connection. Runs on its own thread so a silent client cannot
/// stall the accept loop that is waiting for the real browser callback.
fn handle_callback(mut stream: TcpStream, expected_state: &str) -> CallbackOutcome {
    let Some(target) = read_request_target(&mut stream) else {
        respond(&mut stream, 400, "Bad request");
        return CallbackOutcome::Ignored;
    };
    let Some(callback) = parse_callback_target(&target) else {
        respond(&mut stream, 404, "Not found");
        return CallbackOutcome::Ignored;
    };
    if callback.code.is_none() && callback.error.is_none() {
        // Browsers like to request /favicon.ico before or after the callback.
        respond(&mut stream, 404, "Not found");
        return CallbackOutcome::Ignored;
    }
    // Never honour an error (or a code) from a request that did not prove it knows our state.
    // A stray tab or another local process must not be able to end the login.
    if callback.state.as_deref() != Some(expected_state) {
        respond(
            &mut stream,
            400,
            "Invalid authorization state; still waiting for the login callback.",
        );
        return CallbackOutcome::Ignored;
    }
    if let Some(error) = callback.error.filter(|error| !error.is_empty()) {
        let description = callback
            .error_description
            .map(|text| format!(" ({text})"))
            .unwrap_or_default();
        let text = format!("{error}{description}");
        respond(
            &mut stream,
            200,
            &format!("Path of Exile authorization failed: {text}. You can close this tab."),
        );
        return CallbackOutcome::Authorization(text);
    }
    match callback.code.filter(|code| !code.is_empty()) {
        Some(code) => {
            respond(
                &mut stream,
                200,
                "Path of Exile authorization received. You can close this tab.",
            );
            CallbackOutcome::Code(code)
        }
        None => {
            respond(
                &mut stream,
                400,
                "The authorization callback did not include a code.",
            );
            CallbackOutcome::MissingCode
        }
    }
}

pub fn wait_for_callback_on(
    listeners: &[TcpListener],
    expected_state: &str,
    timeout: Duration,
) -> Result<String, OAuthError> {
    // Bound the number of short-lived reader threads a local client can create.
    const MAX_IN_FLIGHT: usize = 8;
    // Every caller runs this on the main thread before the TUI enters raw mode, so Ctrl+C is
    // still SIGINT and ends the wait immediately. A flood of wrong-state requests can only use
    // up the remaining time until `deadline`; it can never extend the attempt past it.
    let deadline = Instant::now() + timeout;
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut in_flight = 0usize;
    loop {
        if Instant::now() >= deadline {
            return Err(OAuthError::Timeout(timeout));
        }
        for listener in listeners {
            match listener.accept() {
                Ok((stream, _)) => {
                    if in_flight >= MAX_IN_FLIGHT {
                        continue;
                    }
                    in_flight += 1;
                    let sender = sender.clone();
                    let state = expected_state.to_owned();
                    std::thread::spawn(move || {
                        let outcome = handle_callback(stream, &state);
                        let _ = sender.send(outcome);
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(error) => return Err(OAuthError::Listen(error.to_string())),
            }
        }
        // Wait for a reader result while still polling the listeners often enough to notice a
        // browser callback. The deadline is checked again at the top of the loop.
        let wait = deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_millis(50));
        if wait.is_zero() {
            continue;
        }
        match receiver.recv_timeout(wait) {
            Ok(CallbackOutcome::Code(code)) => return Ok(code),
            Ok(CallbackOutcome::Authorization(text)) => {
                return Err(OAuthError::Authorization(text));
            }
            Ok(CallbackOutcome::MissingCode) => return Err(OAuthError::MissingCode),
            Ok(CallbackOutcome::Ignored) => in_flight = in_flight.saturating_sub(1),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return Err(OAuthError::Listen(
                    "the callback reader stopped unexpectedly".to_owned(),
                ));
            }
        }
    }
}

fn read_request_target(stream: &mut TcpStream) -> Option<String> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let read = stream.read(&mut chunk).ok()?;
        if read == 0 {
            break;
        }
        buffer.extend_from_slice(&chunk[..read]);
        if buffer.windows(4).any(|window| window == b"\r\n\r\n")
            || buffer.len() >= MAX_CALLBACK_BYTES
        {
            break;
        }
    }
    let text = String::from_utf8_lossy(&buffer);
    let first = text.lines().next()?;
    first.split_whitespace().nth(1).map(str::to_owned)
}

fn respond(stream: &mut TcpStream, status: u16, message: &str) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        _ => "Not Found",
    };
    let body = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>wealthytui</title></head>\
         <body style=\"font-family:sans-serif;margin:3rem\"><p>{message}</p></body></html>"
    );
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

/// Open the authorization page in the user's default browser.
///
/// Resolution order: `WEALTHYTUI_BROWSER`, the legacy `STASH_TUI_BROWSER`, `BROWSER`, then the
/// platform's default opener (`xdg-open` and friends on Linux, `open` on macOS, `rundll32` on
/// Windows, and `wslview` first under WSL). A failure is not fatal: the caller prints the URL so it
/// can be opened manually.
pub fn open_in_browser(url: &str) -> Result<(), String> {
    let path_var = std::env::var_os("PATH");
    let override_program = configured_browser(|name| std::env::var_os(name));
    let wsl =
        std::env::var_os("WSL_DISTRO_NAME").is_some() || std::env::var_os("WSL_INTEROP").is_some();
    let command = browser_command_with(
        path_var.as_deref(),
        override_program.as_deref(),
        Platform::current(),
        wsl,
    )?;
    spawn_browser(&command, url)
}

/// Explicit browser override. Setting it bypasses the platform's default-browser lookup.
const BROWSER_ENV: &str = "WEALTHYTUI_BROWSER";
/// Name used by earlier builds; still honoured so existing scripts keep working.
const LEGACY_BROWSER_ENV: &str = "STASH_TUI_BROWSER";

fn configured_browser(
    get: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Option<std::ffi::OsString> {
    [BROWSER_ENV, LEGACY_BROWSER_ENV, "BROWSER"]
        .into_iter()
        .find_map(|name| get(name).filter(|value| !value.is_empty()))
}

/// A resolved browser launcher. `prefix_args` are inserted before the URL.
#[derive(Debug)]
struct BrowserCommand {
    program: PathBuf,
    prefix_args: &'static [&'static str],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Platform {
    Linux,
    MacOs,
    Windows,
}

impl Platform {
    fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}

fn browser_command_with(
    path_var: Option<&OsStr>,
    override_program: Option<&OsStr>,
    platform: Platform,
    wsl: bool,
) -> Result<BrowserCommand, String> {
    if let Some(program) = override_program {
        let program = resolve_program(path_var, program).ok_or_else(|| {
            format!(
                "the browser configured in {BROWSER_ENV}, {LEGACY_BROWSER_ENV} or BROWSER was not found: {}",
                program.to_string_lossy()
            )
        })?;
        return Ok(BrowserCommand {
            program,
            prefix_args: &[],
        });
    }
    platform_command(path_var, platform, wsl).ok_or_else(|| {
        "no browser launcher was found; set BROWSER to your browser's command".to_owned()
    })
}

/// The operating system's default opener, or the closest equivalent.
fn platform_command(
    path_var: Option<&OsStr>,
    platform: Platform,
    wsl: bool,
) -> Option<BrowserCommand> {
    match platform {
        Platform::MacOs => find_in_path(path_var, "open").map(|program| BrowserCommand {
            program,
            prefix_args: &[],
        }),
        Platform::Windows => find_in_path(path_var, "rundll32").map(|program| BrowserCommand {
            program,
            prefix_args: &["url.dll,FileProtocolHandler"],
        }),
        Platform::Linux => {
            if wsl && let Some(program) = find_in_path(path_var, "wslview") {
                return Some(BrowserCommand {
                    program,
                    prefix_args: &[],
                });
            }
            for (name, prefix_args) in [
                ("xdg-open", &[] as &[&str]),
                ("gio", &["open"]),
                ("kde-open5", &[]),
                ("sensible-browser", &[]),
                ("x-www-browser", &[]),
            ] {
                if let Some(program) = find_in_path(path_var, name) {
                    return Some(BrowserCommand {
                        program,
                        prefix_args,
                    });
                }
            }
            None
        }
    }
}

/// Resolve an explicit override: a path is used directly, a bare name is looked up on `PATH`.
fn resolve_program(path_var: Option<&OsStr>, program: &OsStr) -> Option<PathBuf> {
    let path = Path::new(program);
    if path.is_absolute() || path.components().count() > 1 {
        return is_executable(path).then(|| path.to_path_buf());
    }
    program
        .to_str()
        .and_then(|name| find_in_path(path_var, name))
}

fn spawn_browser(command: &BrowserCommand, url: &str) -> Result<(), String> {
    let mut child = Command::new(&command.program)
        .args(command.prefix_args)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| error.to_string())?;
    // Reap in the background so a launcher that exits immediately (`xdg-open`, `open`) leaves no
    // zombie; a nonzero exit is logged instead of blocking the login flow.
    std::thread::spawn(move || match child.wait() {
        Ok(status) if !status.success() => {
            tracing::warn!(%status, "the browser launcher exited with an error");
        }
        Ok(_) => {}
        Err(error) => tracing::warn!(%error, "could not wait for the browser launcher"),
    });
    Ok(())
}

fn find_in_path(path_var: Option<&OsStr>, name: &str) -> Option<PathBuf> {
    for directory in std::env::split_paths(path_var?) {
        let candidate = directory.join(name);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_executable(path: &std::path::Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|metadata| metadata.permissions().mode() & 0o111 != 0 && metadata.is_file())
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

/// Run the full authorization-code flow and save the tokens.
pub fn login(
    config: &OAuthConfig,
    token_path: &Path,
    timeout: Duration,
    phase: impl FnMut(&str),
) -> Result<LoginResult, OAuthError> {
    login_with(config, token_path, timeout, open_in_browser, phase)
}

fn login_with(
    config: &OAuthConfig,
    token_path: &Path,
    timeout: Duration,
    open: impl Fn(&str) -> Result<(), String>,
    mut phase: impl FnMut(&str),
) -> Result<LoginResult, OAuthError> {
    config.validate()?;
    let verifier = new_code_verifier()?;
    let challenge = code_challenge(&verifier);
    let state = new_state()?;
    let listeners = bind_callback_listener(&config.redirect_uri)?;
    let url = authorization_url(config, &challenge, &state)?;

    phase(&format!("Authorization URL: {url}"));
    phase("Opening the Path of Exile authorization page…");
    if let Err(error) = open(&url) {
        phase(&format!(
            "Could not open a browser ({error}); open the URL above manually"
        ));
    }
    phase("Waiting for the browser callback on the local redirect URI…");
    let code = wait_for_callback_on(&listeners, &state, timeout)?;
    phase("Exchanging the authorization code…");
    let tokens = exchange_code(config, &code, &verifier, crate::clock::SystemClock.now())?;
    save_tokens(token_path, &tokens)?;
    Ok(LoginResult {
        tokens,
        saved_path: token_path.to_path_buf(),
    })
}

pub fn exchange_code(
    config: &OAuthConfig,
    code: &str,
    verifier: &str,
    now: Timestamp,
) -> Result<StoredTokens, OAuthError> {
    let form = format!(
        "client_id={}&grant_type=authorization_code&code={}&redirect_uri={}&scope={}&code_verifier={}",
        percent_encode(&config.client_id),
        percent_encode(code),
        percent_encode(&config.redirect_uri),
        percent_encode(&config.scope_string()),
        percent_encode(verifier),
    );
    request_tokens(config, &form, now, None)
}

pub fn refresh_tokens(
    config: &OAuthConfig,
    tokens: &StoredTokens,
    now: Timestamp,
) -> Result<StoredTokens, OAuthError> {
    let Some(refresh_token) = tokens.refresh_token.as_deref() else {
        return Err(OAuthError::Expired);
    };
    let form = format!(
        "client_id={}&grant_type=refresh_token&refresh_token={}",
        percent_encode(&config.client_id),
        percent_encode(refresh_token),
    );
    request_tokens(config, &form, now, Some(tokens))
}

fn request_tokens(
    config: &OAuthConfig,
    form: &str,
    now: Timestamp,
    previous: Option<&StoredTokens>,
) -> Result<StoredTokens, OAuthError> {
    let user_agent = previous
        .map(StoredTokens::user_agent)
        .unwrap_or_else(|| config.user_agent());
    let contact = previous
        .map(|tokens| tokens.contact.clone())
        .filter(|contact| !contact.trim().is_empty())
        .unwrap_or_else(|| config.contact.clone());
    let client_id = previous
        .map(|tokens| tokens.client_id.clone())
        .unwrap_or_else(|| config.client_id.clone());
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(crate::errors::CONNECT_TIMEOUT)
        .timeout(crate::errors::TOTAL_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(user_agent)
        .build()
        .map_err(|error| OAuthError::Io(error.to_string()))?;
    let response = client
        .post(&config.token_url)
        .header(
            reqwest::header::CONTENT_TYPE,
            "application/x-www-form-urlencoded",
        )
        .body(form.to_owned())
        .send()
        .map_err(|error| OAuthError::Io(error.to_string()))?;
    let status = response.status().as_u16();
    let body = response
        .bytes()
        .map_err(|error| OAuthError::Io(error.to_string()))?;
    if body.len() > MAX_TOKEN_BODY_BYTES {
        return Err(OAuthError::Malformed(
            "the token response is too large".to_owned(),
        ));
    }
    if !(200..300).contains(&status) {
        if let Ok(error) = serde_json::from_slice::<TokenErrorResponse>(&body) {
            let code = error.error;
            let description = error.error_description.unwrap_or_default();
            if code == "invalid_grant" {
                return Err(OAuthError::Expired);
            }
            let text = if description.is_empty() {
                code
            } else {
                format!("{code}: {description}")
            };
            return Err(OAuthError::Rejected(text));
        }
        return Err(OAuthError::Rejected(format!("HTTP {status}")));
    }
    let parsed: TokenResponse = serde_json::from_slice(&body)
        .map_err(|error| OAuthError::Malformed(format!("token response: {error}")))?;
    if parsed.access_token.is_empty() {
        return Err(OAuthError::Malformed(
            "the token response has no access_token".to_owned(),
        ));
    }
    let expires_in_ms = parsed
        .expires_in
        .map(|seconds| i64::try_from(seconds).unwrap_or(0).saturating_mul(1_000))
        .filter(|millis| *millis > 0)
        .unwrap_or(FALLBACK_ACCESS_TOKEN_MS);
    Ok(StoredTokens {
        access_token: parsed.access_token,
        refresh_token: parsed
            .refresh_token
            .or_else(|| previous.and_then(|tokens| tokens.refresh_token.clone())),
        expires_at: now.saturating_add(expires_in_ms),
        scope: parsed
            .scope
            .or_else(|| previous.map(|tokens| tokens.scope.clone()))
            .unwrap_or_else(|| config.scope_string()),
        username: parsed
            .username
            .or_else(|| previous.and_then(|tokens| tokens.username.clone())),
        client_id,
        contact,
        token_type: parsed.token_type,
    })
}

pub fn load_tokens(path: &Path) -> Result<Option<StoredTokens>, OAuthError> {
    let Some(text) = private_file::read_private_file(path)? else {
        return Ok(None);
    };
    let tokens: StoredTokens = serde_json::from_str(&text)
        .map_err(|error| OAuthError::Malformed(format!("token file: {error}")))?;
    if tokens.access_token.is_empty() {
        return Err(OAuthError::Malformed(
            "the token file has no access token".to_owned(),
        ));
    }
    if tokens.contact.trim().is_empty() {
        return Err(OAuthError::Malformed(
            "the token file has no User-Agent contact; run `wealthytui auth oauth login` again"
                .to_owned(),
        ));
    }
    Ok(Some(tokens))
}

pub fn save_tokens(path: &Path, tokens: &StoredTokens) -> Result<(), OAuthError> {
    let json = serde_json::to_string(tokens)
        .map_err(|error| OAuthError::Malformed(format!("token file: {error}")))?;
    private_file::save_private_file(path, &json)?;
    Ok(())
}

/// Load a token and refresh it if it is close to expiry.
pub fn ensure_access_token(
    config: &OAuthConfig,
    path: &Path,
    now: Timestamp,
) -> Result<StoredTokens, OAuthError> {
    let Some(tokens) = load_tokens(path)? else {
        return Err(OAuthError::Missing);
    };
    if tokens.client_id != config.client_id {
        return Err(OAuthError::Config(format!(
            "the saved token belongs to client {:?}, not {:?}; run `wealthytui auth oauth login`",
            tokens.client_id, config.client_id
        )));
    }
    if !tokens.needs_refresh(now) {
        return Ok(tokens);
    }
    if tokens.refresh_token.is_none() {
        return Err(OAuthError::Expired);
    }
    let refreshed = refresh_tokens(config, &tokens, now)?;
    save_tokens(path, &refreshed)?;
    Ok(refreshed)
}

/// RFC 3986 percent encoding (unreserved characters pass through).
pub fn percent_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                encoded.push(byte as char)
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

pub fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let high = hex_value(bytes[index + 1]);
                let low = hex_value(bytes[index + 2]);
                match (high, low) {
                    (Some(high), Some(low)) => {
                        decoded.push(high * 16 + low);
                        index += 3;
                    }
                    _ => {
                        decoded.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn parse_bind_address(redirect_uri: &str) -> Result<(String, u16), OAuthError> {
    let rest = redirect_uri
        .strip_prefix("http://")
        .ok_or_else(|| OAuthError::Config("the redirect URI must start with http://".to_owned()))?;
    let authority = rest.split('/').next().unwrap_or(rest);
    let (host, port) = authority
        .rsplit_once(':')
        .ok_or_else(|| OAuthError::Config("the redirect URI must include a port".to_owned()))?;
    let port = port
        .parse::<u16>()
        .map_err(|_| OAuthError::Config("the redirect URI port is not a number".to_owned()))?;
    if host.is_empty() {
        return Err(OAuthError::Config(
            "the redirect URI host is empty".to_owned(),
        ));
    }
    Ok((host.to_owned(), port))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpStream;
    use std::sync::{Mutex, mpsc};
    use tempfile::TempDir;

    fn config() -> OAuthConfig {
        let mut config = OAuthConfig::new("someone@example.invalid");
        config.client_id = "test-client".to_owned();
        config
    }

    #[test]
    fn the_rfc7636_example_vector_matches() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            code_challenge(verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn verifiers_and_states_have_the_expected_shape_and_do_not_repeat() {
        let first = new_code_verifier().unwrap();
        let second = new_code_verifier().unwrap();
        assert_eq!(first.len(), 43);
        assert!(
            first
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        );
        assert_ne!(first, second);
        let state = new_state().unwrap();
        assert_eq!(state.len(), 32);
        assert!(state.bytes().all(|byte| byte.is_ascii_hexdigit()));
    }

    #[test]
    fn the_authorization_url_contains_every_required_parameter() {
        let config = config();
        let url = authorization_url(&config, "challenge-value", "state-value").unwrap();
        assert!(url.starts_with(DEFAULT_AUTHORIZATION_URL));
        assert!(url.contains("client_id=test-client"));
        assert!(url.contains("response_type=code"));
        assert!(url.contains("scope=account%3Astashes%20account%3Aleagues"));
        assert!(url.contains("state=state-value"));
        assert!(url.contains("redirect_uri=http%3A%2F%2Flocalhost%3A8080"));
        assert!(url.contains("code_challenge=challenge-value"));
        assert!(url.contains("code_challenge_method=S256"));
    }

    #[test]
    fn a_custom_registered_redirect_uri_is_used_verbatim() {
        let mut config = config();
        config.redirect_uri = "http://localhost:9090".to_owned();
        let url = authorization_url(&config, "challenge", "state").unwrap();
        assert!(
            url.contains("redirect_uri=http%3A%2F%2Flocalhost%3A9090"),
            "{url}"
        );
    }

    #[test]
    fn the_contact_is_required_for_the_user_agent() {
        let mut config = config();
        config.contact.clear();
        assert!(matches!(config.validate(), Err(OAuthError::Config(_))));
        assert!(matches!(
            authorization_url(&config, "challenge", "state"),
            Err(OAuthError::Config(_))
        ));
        config.contact = "a\nb".to_owned();
        assert!(matches!(config.validate(), Err(OAuthError::Config(_))));
    }

    #[test]
    fn callback_targets_are_decoded_and_scoped_to_the_local_redirect() {
        let callback = parse_callback_target(
            "/?code=abc%2Bdef&state=0123&error=&error_description=bad%20thing",
        )
        .unwrap();
        assert_eq!(callback.code.as_deref(), Some("abc+def"));
        assert_eq!(callback.state.as_deref(), Some("0123"));
        assert_eq!(callback.error.as_deref(), Some(""));
        assert_eq!(callback.error_description.as_deref(), Some("bad thing"));
        assert!(parse_callback_target("/favicon.ico").is_none());
        assert!(parse_callback_target("/callback?code=x&state=y").is_some());
    }

    #[test]
    fn percent_encoding_round_trips() {
        for value in ["a b", "account:stashes", "/?code=a+b&x=%", "ü"] {
            assert_eq!(percent_decode(&percent_encode(value)), value);
        }
    }

    #[test]
    fn the_callback_listener_accepts_one_valid_code() {
        let listener = bind_callback_listener("http://localhost:0").unwrap();
        let port = listener[0].local_addr().unwrap().port();
        let (sender, receiver) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            sender
                .send(wait_for_callback_on(
                    &listener,
                    "expected",
                    Duration::from_secs(5),
                ))
                .unwrap();
        });
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .write_all(b"GET /?code=good&state=expected HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(receiver.recv().unwrap().unwrap(), "good");
        thread.join().unwrap();
    }

    #[test]
    fn a_stray_wrong_state_callback_does_not_end_the_login() {
        let listener = bind_callback_listener("http://localhost:0").unwrap();
        let port = listener[0].local_addr().unwrap().port();
        let thread = std::thread::spawn(move || {
            wait_for_callback_on(&listener, "expected", Duration::from_secs(2))
        });

        let mut stray = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stray
            .write_all(b"GET /?code=wrong&state=bad HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let mut stray_response = String::new();
        stray.read_to_string(&mut stray_response).unwrap();
        assert!(stray_response.starts_with("HTTP/1.1 400 Bad Request"));

        let mut valid = TcpStream::connect(("127.0.0.1", port)).unwrap();
        valid
            .write_all(b"GET /?code=good&state=expected HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let mut valid_response = String::new();
        valid.read_to_string(&mut valid_response).unwrap();
        assert!(valid_response.starts_with("HTTP/1.1 200 OK"));

        assert_eq!(thread.join().unwrap().unwrap(), "good");
    }

    #[test]
    fn a_wrong_state_request_alone_times_out_instead_of_failing_the_login() {
        let listener = bind_callback_listener("http://localhost:0").unwrap();
        let port = listener[0].local_addr().unwrap().port();
        let thread = std::thread::spawn(move || {
            wait_for_callback_on(&listener, "expected", Duration::from_millis(200))
        });
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .write_all(b"GET /?code=wrong&state=bad HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let _ = stream.read_to_string(&mut String::new());
        assert!(matches!(
            thread.join().unwrap(),
            Err(OAuthError::Timeout(_))
        ));
    }

    #[test]
    fn a_silent_connection_does_not_block_the_real_callback() {
        let listener = bind_callback_listener("http://localhost:0").unwrap();
        let port = listener[0].local_addr().unwrap().port();
        let thread = std::thread::spawn(move || {
            wait_for_callback_on(&listener, "expected", Duration::from_millis(1_500))
        });
        // Hold a connection open without sending a request. The old single-threaded reader would
        // block for its 2 s read timeout and miss the deadline.
        let _silent = TcpStream::connect(("127.0.0.1", port)).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .write_all(b"GET /?code=good&state=expected HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(thread.join().unwrap().unwrap(), "good");
    }

    #[test]
    fn an_authorization_error_is_surfaced_from_the_callback() {
        let listener = bind_callback_listener("http://localhost:0").unwrap();
        let port = listener[0].local_addr().unwrap().port();
        let thread = std::thread::spawn(move || {
            wait_for_callback_on(&listener, "expected", Duration::from_secs(5))
        });
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .write_all(
                b"GET /?error=invalid_scope&error_description=account%3Astashes%20is%20not%20allowed&state=expected HTTP/1.1\r\nHost: localhost\r\n\r\n",
            )
            .unwrap();
        let mut response = String::new();
        let _ = stream.read_to_string(&mut response);
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert!(response.contains("authorization failed"));
        match thread.join().unwrap() {
            Err(OAuthError::Authorization(text)) => {
                assert!(text.contains("invalid_scope"));
                assert!(text.contains("account:stashes"));
            }
            other => panic!("expected an authorization error, got {other:?}"),
        }
    }

    #[test]
    fn a_busy_callback_port_is_reported_clearly() {
        let occupied = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = occupied.local_addr().unwrap().port();
        let error = bind_callback_listener(&format!("http://localhost:{port}")).unwrap_err();
        let text = error.to_string();
        assert!(text.contains("already in use"), "{text}");
        assert!(text.contains("sport = :"), "{text}");
    }

    #[test]
    fn the_callback_timeout_is_typed() {
        let listener = bind_callback_listener("http://localhost:0").unwrap();
        let result = wait_for_callback_on(&listener, "expected", Duration::from_millis(100));
        assert!(matches!(result, Err(OAuthError::Timeout(_))));
    }

    fn tokens() -> StoredTokens {
        StoredTokens {
            access_token: "access-secret".to_owned(),
            refresh_token: Some("refresh-secret".to_owned()),
            expires_at: 1_800_000_000_000,
            scope: "account:stashes account:leagues".to_owned(),
            username: Some("Tester".to_owned()),
            client_id: "test-client".to_owned(),
            contact: "someone@example.invalid".to_owned(),
            token_type: Some("bearer".to_owned()),
        }
    }

    #[test]
    fn tokens_are_redacted_from_debug() {
        let rendered = format!("{:?}", tokens());
        assert!(!rendered.contains("access-secret"));
        assert!(!rendered.contains("refresh-secret"));
        assert!(rendered.contains("[redacted]"));
        assert!(rendered.contains("account:stashes"));
    }

    #[test]
    fn tokens_are_saved_privately_and_loaded_back() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("nested/ggg-oauth.json");
        save_tokens(&path, &tokens()).unwrap();
        assert_eq!(load_tokens(&path).unwrap().unwrap(), tokens());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        std::fs::remove_file(&path).unwrap();
        assert!(load_tokens(&path).unwrap().is_none());
    }

    #[cfg(unix)]
    #[test]
    fn a_world_readable_token_file_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("ggg-oauth.json");
        save_tokens(&path, &tokens()).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(matches!(
            load_tokens(&path),
            Err(OAuthError::InsecurePermissions { .. })
        ));
    }

    #[test]
    fn the_saved_contact_is_reused_when_the_token_file_is_gone() {
        let dir = TempDir::new().unwrap();
        let token_path = dir.path().join("ggg-oauth.json");
        let contact_path = dir.path().join("oauth-contact");
        save_contact(&contact_path, "me@example.invalid").unwrap();
        assert_eq!(
            resolve_contact(None, &token_path, &contact_path, "")
                .unwrap()
                .as_deref(),
            Some("me@example.invalid")
        );
    }

    #[test]
    fn an_existing_token_contact_is_migrated_to_the_contact_file() {
        let dir = TempDir::new().unwrap();
        let token_path = dir.path().join("ggg-oauth.json");
        let contact_path = dir.path().join("oauth-contact");
        save_tokens(&token_path, &tokens()).unwrap();
        assert_eq!(
            resolve_contact(None, &token_path, &contact_path, "")
                .unwrap()
                .as_deref(),
            Some("someone@example.invalid")
        );
        assert_eq!(
            load_contact(&contact_path).unwrap().as_deref(),
            Some("someone@example.invalid")
        );
        // Logging out deletes the token, but not the remembered contact.
        std::fs::remove_file(&token_path).unwrap();
        assert_eq!(
            resolve_contact(None, &token_path, &contact_path, "")
                .unwrap()
                .as_deref(),
            Some("someone@example.invalid")
        );
    }

    #[test]
    fn an_expired_token_still_supplies_its_contact() {
        let dir = TempDir::new().unwrap();
        let token_path = dir.path().join("ggg-oauth.json");
        let contact_path = dir.path().join("oauth-contact");
        let mut tokens = tokens();
        tokens.expires_at = 1;
        tokens.refresh_token = None;
        save_tokens(&token_path, &tokens).unwrap();
        assert_eq!(
            resolve_contact(None, &token_path, &contact_path, "")
                .unwrap()
                .as_deref(),
            Some("someone@example.invalid")
        );
    }

    #[test]
    fn an_explicit_contact_wins_and_is_saved() {
        let dir = TempDir::new().unwrap();
        let token_path = dir.path().join("ggg-oauth.json");
        let contact_path = dir.path().join("oauth-contact");
        save_contact(&contact_path, "old@example.invalid").unwrap();
        assert_eq!(
            resolve_contact(
                Some("new@example.invalid".to_owned()),
                &token_path,
                &contact_path,
                "default@example.invalid"
            )
            .unwrap()
            .as_deref(),
            Some("new@example.invalid")
        );
        assert_eq!(
            load_contact(&contact_path).unwrap().as_deref(),
            Some("new@example.invalid")
        );
    }

    #[test]
    fn the_saved_contact_wins_over_an_older_token_contact() {
        let dir = TempDir::new().unwrap();
        let token_path = dir.path().join("ggg-oauth.json");
        let contact_path = dir.path().join("oauth-contact");
        save_tokens(&token_path, &tokens()).unwrap();
        save_contact(&contact_path, "newer@example.invalid").unwrap();
        assert_eq!(
            resolve_contact(None, &token_path, &contact_path, "")
                .unwrap()
                .as_deref(),
            Some("newer@example.invalid")
        );
    }

    #[test]
    fn the_built_in_contact_is_used_when_nothing_else_is_saved() {
        let dir = TempDir::new().unwrap();
        let token_path = dir.path().join("ggg-oauth.json");
        let contact_path = dir.path().join("oauth-contact");
        assert_eq!(
            resolve_contact(None, &token_path, &contact_path, DEFAULT_CONTACT)
                .unwrap()
                .as_deref(),
            Some(DEFAULT_CONTACT)
        );
        // The compiled default is not persisted, so a new build can change it.
        assert!(!contact_path.exists());
    }

    #[test]
    fn the_built_in_contact_is_the_project_url_not_a_personal_address() {
        assert_eq!(
            DEFAULT_CONTACT,
            "https://github.com/jonjonjon-afk/WealthyTUI"
        );
        assert!(
            !DEFAULT_CONTACT.contains('@'),
            "the compiled contact must not contain an email address"
        );
    }

    #[test]
    fn the_saved_contact_wins_over_the_built_in_default() {
        let dir = TempDir::new().unwrap();
        let token_path = dir.path().join("ggg-oauth.json");
        let contact_path = dir.path().join("oauth-contact");
        save_contact(&contact_path, "saved@example.invalid").unwrap();
        assert_eq!(
            resolve_contact(None, &token_path, &contact_path, DEFAULT_CONTACT)
                .unwrap()
                .as_deref(),
            Some("saved@example.invalid")
        );
    }

    #[test]
    fn no_contact_anywhere_returns_none_so_the_caller_can_prompt() {
        let dir = TempDir::new().unwrap();
        assert_eq!(
            resolve_contact(
                None,
                &dir.path().join("ggg-oauth.json"),
                &dir.path().join("oauth-contact"),
                "",
            )
            .unwrap(),
            None
        );
    }

    #[test]
    fn a_bad_contact_is_rejected_before_it_is_saved() {
        let dir = TempDir::new().unwrap();
        let contact_path = dir.path().join("oauth-contact");
        assert!(matches!(
            save_contact(&contact_path, "  "),
            Err(OAuthError::Config(_))
        ));
        assert!(matches!(
            save_contact(&contact_path, "a\nb"),
            Err(OAuthError::Config(_))
        ));
        assert!(!contact_path.exists());
    }

    #[cfg(unix)]
    #[test]
    fn the_contact_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new().unwrap();
        let contact_path = dir.path().join("nested/oauth-contact");
        save_contact(&contact_path, "me@example.invalid").unwrap();
        assert_eq!(
            std::fs::metadata(&contact_path)
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }

    #[test]
    fn a_token_that_needs_refresh_is_detected_before_it_expires() {
        let mut tokens = tokens();
        tokens.expires_at = 100_000;
        assert!(tokens.needs_refresh(40_000));
        assert!(!tokens.needs_refresh(39_939));
        assert!(tokens.has_scope("account:stashes"));
        assert!(!tokens.has_scope("account:profile"));
    }

    #[test]
    fn a_missing_token_file_is_reported_as_missing_without_network_io() {
        let dir = TempDir::new().unwrap();
        let result = ensure_access_token(&config(), &dir.path().join("absent.json"), 1);
        assert!(matches!(result, Err(OAuthError::Missing)));
    }

    #[test]
    fn a_token_from_another_client_is_refused() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("ggg-oauth.json");
        save_tokens(&path, &tokens()).unwrap();
        let mut config = config();
        config.client_id = "different-client".to_owned();
        assert!(matches!(
            ensure_access_token(&config, &path, 1),
            Err(OAuthError::Config(_))
        ));
    }

    struct Server {
        runtime: tokio::runtime::Runtime,
        server: wiremock::MockServer,
        uri: String,
    }

    impl Server {
        fn start() -> Self {
            let runtime = tokio::runtime::Runtime::new().unwrap();
            let server = runtime.block_on(wiremock::MockServer::start());
            let uri = server.uri();
            Self {
                runtime,
                server,
                uri,
            }
        }
    }

    #[test]
    fn the_code_exchange_uses_pkce_and_public_client_fields() {
        use wiremock::matchers::{body_string_contains, method, path};
        use wiremock::{Mock, ResponseTemplate};
        let server = Server::start();
        server.runtime.block_on(async {
            Mock::given(method("POST"))
                .and(path("/oauth/token"))
                .and(body_string_contains("client_id=test-client"))
                .and(body_string_contains("grant_type=authorization_code"))
                .and(body_string_contains("code=the-code"))
                .and(body_string_contains("redirect_uri=http%3A%2F%2Flocalhost%3A8080"))
                .and(body_string_contains(
                    "scope=account%3Astashes%20account%3Aleagues",
                ))
                .and(body_string_contains("code_verifier=the-verifier"))
                .respond_with(ResponseTemplate::new(200).set_body_string(
                    r#"{"access_token":"access","refresh_token":"refresh","expires_in":36000,"token_type":"bearer","scope":"account:stashes account:leagues","username":"Tester"}"#,
                ))
                .mount(&server.server)
                .await;
        });
        let mut config = config();
        config.token_url = format!("{}/oauth/token", server.uri);
        let now = 1_800_000_000_000;
        let tokens = exchange_code(&config, "the-code", "the-verifier", now).unwrap();
        assert_eq!(tokens.access_token, "access");
        assert_eq!(tokens.refresh_token.as_deref(), Some("refresh"));
        assert_eq!(tokens.expires_at, now + 36_000_000);
        assert_eq!(tokens.username.as_deref(), Some("Tester"));
        assert!(tokens.has_scope("account:stashes"));
        assert_eq!(tokens.client_id, "test-client");
        assert_eq!(tokens.contact, "someone@example.invalid");

        let requests = server
            .runtime
            .block_on(server.server.received_requests())
            .unwrap();
        assert_eq!(requests.len(), 1);
        let body = String::from_utf8(requests[0].body.clone()).unwrap();
        assert!(!body.contains("client_secret"));
    }

    #[test]
    fn a_refresh_rotates_the_token_and_keeps_the_stored_contact() {
        use wiremock::matchers::{body_string_contains, method, path};
        use wiremock::{Mock, ResponseTemplate};
        let server = Server::start();
        server.runtime.block_on(async {
            Mock::given(method("POST"))
                .and(path("/oauth/token"))
                .and(body_string_contains("grant_type=refresh_token"))
                .and(body_string_contains("refresh_token=refresh-secret"))
                .and(body_string_contains("client_id=test-client"))
                .respond_with(ResponseTemplate::new(200).set_body_string(
                    r#"{"access_token":"new-access","refresh_token":"new-refresh","expires_in":36000,"scope":"account:stashes account:leagues","username":"Tester"}"#,
                ))
                .mount(&server.server)
                .await;
        });
        let mut config = OAuthConfig::new("");
        config.client_id = "test-client".to_owned();
        config.token_url = format!("{}/oauth/token", server.uri);
        let now = 1_800_000_000_000;
        let refreshed = refresh_tokens(&config, &tokens(), now).unwrap();
        assert_eq!(refreshed.access_token, "new-access");
        assert_eq!(refreshed.refresh_token.as_deref(), Some("new-refresh"));
        assert_eq!(
            refreshed.contact, "someone@example.invalid",
            "the stored contact is preserved for the provider's User-Agent"
        );
        assert_eq!(refreshed.expires_at, now + 36_000_000);
    }

    #[test]
    fn the_full_login_flow_saves_tokens_after_the_callback() {
        use wiremock::matchers::{body_string_contains, method, path};
        use wiremock::{Mock, ResponseTemplate};
        let server = Server::start();
        server.runtime.block_on(async {
            Mock::given(method("POST"))
                .and(path("/oauth/token"))
                .and(body_string_contains("grant_type=authorization_code"))
                .and(body_string_contains("code=fake-code"))
                .respond_with(ResponseTemplate::new(200).set_body_string(
                    r#"{"access_token":"login-access","refresh_token":"login-refresh","expires_in":36000,"scope":"account:stashes account:leagues","username":"Tester"}"#,
                ))
                .mount(&server.server)
                .await;
        });
        let free_port = {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        let mut config = config();
        config.redirect_uri = format!("http://localhost:{free_port}");
        config.token_url = format!("{}/oauth/token", server.uri);
        let dir = TempDir::new().unwrap();
        let token_path = dir.path().join("ggg-oauth.json");
        let phases = std::sync::Arc::new(Mutex::new(Vec::new()));
        let phases_for_callback = std::sync::Arc::clone(&phases);
        let result = login_with(
            &config,
            &token_path,
            Duration::from_secs(5),
            move |url| {
                let url = url.to_owned();
                std::thread::spawn(move || {
                    let state = url
                        .split("state=")
                        .nth(1)
                        .and_then(|rest| rest.split('&').next())
                        .unwrap()
                        .to_owned();
                    std::thread::sleep(Duration::from_millis(100));
                    let mut stream = TcpStream::connect(("127.0.0.1", free_port)).unwrap();
                    let request = format!(
                        "GET /?code=fake-code&state={state} HTTP/1.1\r\nHost: localhost\r\n\r\n"
                    );
                    stream.write_all(request.as_bytes()).unwrap();
                    let mut response = String::new();
                    let _ = stream.read_to_string(&mut response);
                });
                Ok(())
            },
            move |phase| {
                phases_for_callback
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(phase.to_owned());
            },
        )
        .unwrap();
        assert_eq!(result.tokens.access_token, "login-access");
        assert_eq!(result.tokens.username.as_deref(), Some("Tester"));
        assert_eq!(result.saved_path, token_path);
        assert_eq!(
            load_tokens(&token_path).unwrap().unwrap().access_token,
            "login-access"
        );
        let phases = phases
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        assert!(
            phases
                .iter()
                .any(|phase| phase.contains("scope=account%3Astashes%20account%3Aleagues")),
            "the authorization URL must request both scopes: {phases:?}"
        );
    }

    #[test]
    fn an_invalid_grant_is_expired_and_never_includes_the_token() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, ResponseTemplate};
        let server = Server::start();
        server.runtime.block_on(async {
            Mock::given(method("POST"))
                .and(path("/oauth/token"))
                .respond_with(ResponseTemplate::new(400).set_body_string(
                    r#"{"error":"invalid_grant","error_description":"refresh-token-secret is gone"}"#,
                ))
                .mount(&server.server)
                .await;
        });
        let mut config = OAuthConfig::new("someone@example.invalid");
        config.client_id = "test-client".to_owned();
        config.token_url = format!("{}/oauth/token", server.uri);
        let error = refresh_tokens(&config, &tokens(), 1_800_000_000_000).unwrap_err();
        assert!(matches!(error, OAuthError::Expired));
        assert!(!error.to_string().contains("refresh-token-secret"));
    }

    fn fake_executable(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, b"#!/bin/sh\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = std::fs::metadata(&path).unwrap().permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(&path, permissions).unwrap();
        }
        path
    }

    fn resolve_default(dir: &Path, platform: Platform, wsl: bool) -> BrowserCommand {
        browser_command_with(Some(dir.as_os_str()), None, platform, wsl).unwrap()
    }

    #[test]
    fn the_default_browser_opener_wins_over_zen() {
        let dir = TempDir::new().unwrap();
        fake_executable(dir.path(), "xdg-open");
        fake_executable(dir.path(), "zen-browser");
        let command = resolve_default(dir.path(), Platform::Linux, false);
        assert_eq!(command.program, dir.path().join("xdg-open"));
        assert!(command.prefix_args.is_empty());
    }

    #[test]
    fn linux_falls_back_to_gio_when_xdg_open_is_missing() {
        let dir = TempDir::new().unwrap();
        fake_executable(dir.path(), "gio");
        let command = resolve_default(dir.path(), Platform::Linux, false);
        assert_eq!(command.program, dir.path().join("gio"));
        assert_eq!(command.prefix_args, ["open"].as_slice());
    }

    #[test]
    fn wsl_prefers_wslview_over_xdg_open() {
        let dir = TempDir::new().unwrap();
        fake_executable(dir.path(), "wslview");
        fake_executable(dir.path(), "xdg-open");
        let command = resolve_default(dir.path(), Platform::Linux, true);
        assert_eq!(command.program, dir.path().join("wslview"));
        assert!(command.prefix_args.is_empty());
    }

    #[test]
    fn macos_uses_open() {
        let dir = TempDir::new().unwrap();
        fake_executable(dir.path(), "xdg-open");
        fake_executable(dir.path(), "open");
        let command = resolve_default(dir.path(), Platform::MacOs, false);
        assert_eq!(command.program, dir.path().join("open"));
        assert!(command.prefix_args.is_empty());
    }

    #[test]
    fn windows_uses_rundll32() {
        let dir = TempDir::new().unwrap();
        fake_executable(dir.path(), "xdg-open");
        fake_executable(dir.path(), "rundll32");
        let command = resolve_default(dir.path(), Platform::Windows, false);
        assert_eq!(command.program, dir.path().join("rundll32"));
        assert_eq!(
            command.prefix_args,
            ["url.dll,FileProtocolHandler"].as_slice()
        );
    }

    #[test]
    fn the_browser_override_prefers_the_new_name_and_accepts_the_legacy_one() {
        let value = |name: &str| match name {
            "WEALTHYTUI_BROWSER" => Some(std::ffi::OsString::from("new")),
            "STASH_TUI_BROWSER" => Some(std::ffi::OsString::from("legacy")),
            "BROWSER" => Some(std::ffi::OsString::from("generic")),
            _ => None,
        };
        assert_eq!(
            configured_browser(value),
            Some(std::ffi::OsString::from("new"))
        );
        let legacy = |name: &str| match name {
            "STASH_TUI_BROWSER" => Some(std::ffi::OsString::from("legacy")),
            "BROWSER" => Some(std::ffi::OsString::from("generic")),
            _ => None,
        };
        assert_eq!(
            configured_browser(legacy),
            Some(std::ffi::OsString::from("legacy"))
        );
        let empty = |_: &str| Some(std::ffi::OsString::new());
        assert_eq!(configured_browser(empty), None);
    }

    #[test]
    fn an_explicit_browser_override_wins() {
        let dir = TempDir::new().unwrap();
        fake_executable(dir.path(), "xdg-open");
        let browser = fake_executable(dir.path(), "my-browser");
        let command = browser_command_with(
            Some(dir.path().as_os_str()),
            Some(browser.as_os_str()),
            Platform::Linux,
            false,
        )
        .unwrap();
        assert_eq!(command.program, browser);
        assert!(command.prefix_args.is_empty());
    }

    #[test]
    fn a_bare_browser_override_is_looked_up_on_path() {
        let dir = TempDir::new().unwrap();
        fake_executable(dir.path(), "my-browser");
        let command = browser_command_with(
            Some(dir.path().as_os_str()),
            Some(OsStr::new("my-browser")),
            Platform::Linux,
            false,
        )
        .unwrap();
        assert_eq!(command.program, dir.path().join("my-browser"));
    }

    #[test]
    fn a_missing_override_is_an_error_not_a_silent_fallback() {
        let dir = TempDir::new().unwrap();
        fake_executable(dir.path(), "xdg-open");
        let error = browser_command_with(
            Some(dir.path().as_os_str()),
            Some(OsStr::new("missing-browser")),
            Platform::Linux,
            false,
        )
        .unwrap_err();
        assert!(error.contains("BROWSER"), "{error}");
        assert!(error.contains("missing-browser"), "{error}");
    }

    #[test]
    fn no_launcher_is_reported_clearly() {
        let dir = TempDir::new().unwrap();
        let error =
            browser_command_with(Some(dir.path().as_os_str()), None, Platform::Linux, false)
                .unwrap_err();
        assert!(error.contains("no browser launcher"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn a_non_executable_file_is_ignored() {
        let dir = TempDir::new().unwrap();
        std::fs::write(dir.path().join("xdg-open"), b"not a program").unwrap();
        assert!(
            browser_command_with(Some(dir.path().as_os_str()), None, Platform::Linux, false)
                .is_err()
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_url_is_passed_as_one_literal_argument() {
        use std::os::unix::fs::PermissionsExt;

        let dir = TempDir::new().unwrap();
        let recorded = dir.path().join("argv.txt");
        let browser = dir.path().join("fake-browser");
        std::fs::write(
            &browser,
            format!("#!/bin/sh\nprintf '%s' \"$1\" > '{}'\n", recorded.display()),
        )
        .unwrap();
        let mut permissions = std::fs::metadata(&browser).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&browser, permissions).unwrap();

        let url =
            "https://www.pathofexile.com/oauth/authorize?client_id=a&scope=x%20y&state=1 2#frag";
        spawn_browser(
            &BrowserCommand {
                program: browser,
                prefix_args: &[],
            },
            url,
        )
        .unwrap();

        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Ok(text) = std::fs::read_to_string(&recorded)
                && !text.is_empty()
            {
                assert_eq!(text, url, "the URL must not be re-split by a shell");
                break;
            }
            assert!(Instant::now() < deadline, "the fake browser did not run");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
