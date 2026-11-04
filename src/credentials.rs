//! Credentials: env var, the `wealthy-exile.cookie` header file, or the legacy config file.
//!
//! Precedence (first non-empty wins):
//! 1. `WEALTHY_EXILE_COOKIE_HEADER` — a complete `name=value; name2=value2` Cookie header.
//! 2. `WEALTHY_EXILE_COOKIE` — a complete header when it contains `;` (or starts with `Cookie:`),
//!    otherwise a cookie value used with `WEALTHY_EXILE_COOKIE_NAME` (default `session`).
//! 3. `WEALTHY_EXILE_TOKEN` — a cookie value (legacy alias).
//! 4. `<config>/stash-tui/wealthy-exile.cookie` — a complete Cookie header, mode 0600.
//! 5. `<config>/stash-tui/credentials` — the older `COOKIE=value`/`cookie=value` file.
//!
//! Files are re-read on every sync; a cookie file that exists but is unreadable or world-readable is
//! an error, never a silent fallback. `Secret` never prints its value through Debug/Display, so it is
//! safe to include in tracing fields and error formatting.

use std::fmt;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;

#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Secret([redacted])")
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("[redacted]")
    }
}

/// Whether [`Credentials::cookie`] already is a complete Cookie header or a bare value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CookieForm {
    /// `name=value; name2=value2` — send verbatim in the `Cookie` header.
    Header,
    /// A single value — send as `<WEALTHY_EXILE_COOKIE_NAME>=value`.
    Value,
}

/// Where the credential came from. Never includes the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialOrigin {
    Env,
    CookieFile,
    LegacyFile,
    /// Injected by a test; never used by the real CLI.
    Injected,
}

#[derive(Debug, Clone)]
pub struct Credentials {
    pub cookie: Secret,
    pub form: CookieForm,
    pub origin: CredentialOrigin,
}

impl Credentials {
    /// The exact `Cookie` header value. `default_name` is only used for a bare value.
    pub fn header_value(&self, default_name: &str) -> String {
        match self.form {
            CookieForm::Header => self.cookie.expose().to_owned(),
            CookieForm::Value => format!("{default_name}={}", self.cookie.expose()),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CredentialError {
    #[error(
        "no Wealthy Exile cookie in WEALTHY_EXILE_COOKIE_HEADER, WEALTHY_EXILE_COOKIE, \
         the wealthy-exile.cookie file or the legacy credentials file"
    )]
    Missing,
    #[error("credential file {path} is accessible by other users; chmod 600 it")]
    InsecurePermissions { path: PathBuf },
    #[error("could not read credential file {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("credential file {path} is malformed: {reason}")]
    MalformedCookie { path: PathBuf, reason: &'static str },
}

fn config_dir() -> Option<PathBuf> {
    ProjectDirs::from("", "", "stash-tui").map(|dirs| dirs.config_dir().to_path_buf())
}

/// The preferred cookie header file: `<config>/stash-tui/wealthy-exile.cookie`.
pub fn default_cookie_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("wealthy-exile.cookie"))
}

/// The legacy config file: `<config>/stash-tui/credentials`.
pub fn default_config_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("credentials"))
}

/// Load the cookie, reading the source fresh every time.
pub fn load_default() -> Result<Credentials, CredentialError> {
    let cookie_path = default_cookie_path();
    let legacy_path = default_config_path();
    load(
        |name| std::env::var(name).ok(),
        cookie_path.as_deref(),
        legacy_path.as_deref(),
    )
}

/// Testable loader. `env`, `cookie_path` and `legacy_path` are injected; no global state.
pub fn load(
    env: impl Fn(&str) -> Option<String>,
    cookie_path: Option<&Path>,
    legacy_path: Option<&Path>,
) -> Result<Credentials, CredentialError> {
    for name in [
        "WEALTHY_EXILE_COOKIE_HEADER",
        "WEALTHY_EXILE_COOKIE",
        "WEALTHY_EXILE_TOKEN",
    ] {
        if let Some(value) = env(name) {
            let value = value.trim();
            if value.is_empty() {
                continue;
            }
            let form = match name {
                "WEALTHY_EXILE_COOKIE_HEADER" => CookieForm::Header,
                "WEALTHY_EXILE_COOKIE" if looks_like_header(value) => CookieForm::Header,
                _ => CookieForm::Value,
            };
            let cookie = match form {
                CookieForm::Header => strip_cookie_prefix(value),
                CookieForm::Value => value.to_owned(),
            };
            return Ok(Credentials {
                cookie: Secret::new(cookie),
                form,
                origin: CredentialOrigin::Env,
            });
        }
    }

    if let Some(path) = cookie_path
        && let Some(credentials) = load_cookie_file(path)?
    {
        return Ok(credentials);
    }

    let Some(path) = legacy_path else {
        return Err(CredentialError::Missing);
    };
    load_legacy_file(path)
}

fn looks_like_header(value: &str) -> bool {
    value.contains(';') || value.to_ascii_lowercase().starts_with("cookie:")
}

fn strip_cookie_prefix(value: &str) -> String {
    let trimmed = value.trim();
    let lower = trimmed.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("cookie:") {
        return trimmed[trimmed.len() - rest.len()..].trim().to_owned();
    }
    trimmed.to_owned()
}

/// Read the complete-header cookie file. `Ok(None)` only when it does not exist.
fn load_cookie_file(path: &Path) -> Result<Option<Credentials>, CredentialError> {
    match std::fs::metadata(path) {
        Ok(_) => {}
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(CredentialError::Io {
                path: path.to_path_buf(),
                source,
            });
        }
    }
    check_permissions(path)?;
    let content = std::fs::read_to_string(path).map_err(|source| CredentialError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let header = strip_cookie_prefix(&content);
    if header.is_empty() {
        return Err(CredentialError::MalformedCookie {
            path: path.to_path_buf(),
            reason: "the file is empty",
        });
    }
    if header.chars().any(char::is_control) {
        return Err(CredentialError::MalformedCookie {
            path: path.to_path_buf(),
            reason: "expected a single Cookie header line",
        });
    }
    if !header.contains('=') {
        return Err(CredentialError::MalformedCookie {
            path: path.to_path_buf(),
            reason: "expected name=value; name2=value2",
        });
    }
    Ok(Some(Credentials {
        cookie: Secret::new(header),
        form: CookieForm::Header,
        origin: CredentialOrigin::CookieFile,
    }))
}

/// The older `COOKIE=value` / `cookie=value` file. The value keeps its historical meaning.
fn load_legacy_file(path: &Path) -> Result<Credentials, CredentialError> {
    match std::fs::metadata(path) {
        Ok(_) => {}
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
            return Err(CredentialError::Missing);
        }
        Err(source) => {
            return Err(CredentialError::Io {
                path: path.to_path_buf(),
                source,
            });
        }
    }
    check_permissions(path)?;
    let content = std::fs::read_to_string(path).map_err(|source| CredentialError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line.split_once('=').unwrap_or(("cookie", line));
        if matches!(
            key.trim().to_ascii_uppercase().as_str(),
            "WEALTHY_EXILE_COOKIE" | "WEALTHY_EXILE_TOKEN" | "COOKIE"
        ) && !value.trim().is_empty()
        {
            return Ok(Credentials {
                cookie: Secret::new(value.trim()),
                form: CookieForm::Value,
                origin: CredentialOrigin::LegacyFile,
            });
        }
    }
    Err(CredentialError::Missing)
}

#[cfg(unix)]
fn check_permissions(path: &Path) -> Result<(), CredentialError> {
    use std::os::unix::fs::PermissionsExt;
    let metadata = std::fs::metadata(path).map_err(|source| CredentialError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    if metadata.permissions().mode() & 0o077 != 0 {
        return Err(CredentialError::InsecurePermissions {
            path: path.to_path_buf(),
        });
    }
    Ok(())
}

#[cfg(not(unix))]
fn check_permissions(_path: &Path) -> Result<(), CredentialError> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn write_private(path: &Path, text: &str) {
        std::fs::write(path, text).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
    }

    #[test]
    fn secret_debug_and_display_are_redacted() {
        let secret = Secret::new("super-secret-cookie");
        let rendered = format!("{secret:?} {secret}");
        assert!(!rendered.contains("super-secret-cookie"));
        assert!(rendered.contains("[redacted]"));
    }

    #[test]
    fn credentials_are_re_read_on_every_call() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("credentials");
        write_private(&path, "cookie=first\n");
        let first = load(|_| None, None, Some(&path)).unwrap();
        assert_eq!(first.cookie.expose(), "first");
        assert_eq!(first.form, CookieForm::Value);

        write_private(&path, "cookie=second\n");
        let second = load(|_| None, None, Some(&path)).unwrap();
        assert_eq!(second.cookie.expose(), "second");
    }

    #[test]
    fn the_cookie_header_file_is_read_verbatim_and_wins_over_legacy() {
        let dir = TempDir::new().unwrap();
        let header_path = dir.path().join("wealthy-exile.cookie");
        let legacy_path = dir.path().join("credentials");
        write_private(&header_path, "Cookie: alpha=one; beta=two\n");
        write_private(&legacy_path, "cookie=legacy\n");

        let credentials = load(|_| None, Some(&header_path), Some(&legacy_path)).unwrap();
        assert_eq!(credentials.cookie.expose(), "alpha=one; beta=two");
        assert_eq!(credentials.form, CookieForm::Header);
        assert_eq!(credentials.origin, CredentialOrigin::CookieFile);
        assert_eq!(
            credentials.header_value("session"),
            "alpha=one; beta=two",
            "a header must not gain a name= prefix"
        );
    }

    #[test]
    fn env_wins_over_the_cookie_file() {
        let dir = TempDir::new().unwrap();
        let header_path = dir.path().join("wealthy-exile.cookie");
        write_private(&header_path, "alpha=one\n");
        let credentials = load(
            |name| (name == "WEALTHY_EXILE_COOKIE_HEADER").then(|| "env=one; x=y".to_owned()),
            Some(&header_path),
            None,
        )
        .unwrap();
        assert_eq!(credentials.cookie.expose(), "env=one; x=y");
        assert_eq!(credentials.form, CookieForm::Header);
        assert_eq!(credentials.origin, CredentialOrigin::Env);
    }

    #[test]
    fn env_cookie_aliases_and_forms_work() {
        let from_value = load(
            |name| (name == "WEALTHY_EXILE_COOKIE").then(|| "env-cookie".to_owned()),
            None,
            None,
        )
        .unwrap();
        assert_eq!(from_value.form, CookieForm::Value);
        assert_eq!(from_value.header_value("session"), "session=env-cookie");

        let from_header = load(
            |name| (name == "WEALTHY_EXILE_COOKIE").then(|| "session=a; other=b".to_owned()),
            None,
            None,
        )
        .unwrap();
        assert_eq!(from_header.form, CookieForm::Header);
        assert_eq!(from_header.header_value("session"), "session=a; other=b");

        let from_alias = load(
            |name| (name == "WEALTHY_EXILE_TOKEN").then(|| "token".to_owned()),
            None,
            None,
        )
        .unwrap();
        assert_eq!(from_alias.form, CookieForm::Value);
    }

    #[test]
    fn a_malformed_header_file_is_refused() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("wealthy-exile.cookie");
        for text in ["", "not-a-cookie\n", "a=1\nb=2\n"] {
            write_private(&path, text);
            let error = load(|_| None, Some(&path), None).unwrap_err();
            assert!(
                matches!(error, CredentialError::MalformedCookie { .. }),
                "{text:?} -> {error:?}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_world_readable_file_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new().unwrap();
        for name in ["wealthy-exile.cookie", "credentials"] {
            let path = dir.path().join(name);
            std::fs::write(&path, "cookie=x\n").unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
            let error = load(|_| None, Some(&path), Some(&path)).unwrap_err();
            assert!(matches!(error, CredentialError::InsecurePermissions { .. }));
        }
    }

    #[test]
    fn the_default_paths_end_with_the_documented_names() {
        if let Some(path) = default_cookie_path() {
            assert!(path.ends_with("stash-tui/wealthy-exile.cookie"), "{path:?}");
        }
        if let Some(path) = default_config_path() {
            assert!(path.ends_with("stash-tui/credentials"), "{path:?}");
        }
    }

    #[test]
    fn credential_cli_flags_are_not_accepted() {
        use clap::Parser;
        assert!(crate::cli::Cli::try_parse_from(["stash-tui", "--cookie", "x"]).is_err());
        assert!(crate::cli::Cli::try_parse_from(["stash-tui", "--token", "x"]).is_err());
    }
}
