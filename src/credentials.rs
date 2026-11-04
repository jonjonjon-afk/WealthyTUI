//! Credentials: env var or a 0600 config file, re-read on every sync. No credential CLI flags.
//!
//! `Secret` never prints its value through Debug/Display, so it is safe to include in tracing fields
//! and error formatting.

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

#[derive(Debug, thiserror::Error)]
pub enum CredentialError {
    #[error("no Wealthy Exile cookie in WEALTHY_EXILE_COOKIE or the config file")]
    Missing,
    #[error("credential file {path} is accessible by other users; chmod 600 it")]
    InsecurePermissions { path: PathBuf },
    #[error("could not read credential file {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

#[derive(Debug, Clone)]
pub struct Credentials {
    pub cookie: Secret,
}

/// Default config path: `<config>/stash-tui/credentials`.
pub fn default_config_path() -> Option<PathBuf> {
    ProjectDirs::from("", "", "stash-tui").map(|dirs| dirs.config_dir().join("credentials"))
}

/// Load the cookie, reading the source fresh every time (env first, then the file).
pub fn load_default() -> Result<Credentials, CredentialError> {
    let path = default_config_path();
    load(|name| std::env::var(name).ok(), path.as_deref())
}

/// Testable loader. `env` and `path` are injected; no global state.
pub fn load(
    env: impl Fn(&str) -> Option<String>,
    path: Option<&Path>,
) -> Result<Credentials, CredentialError> {
    for name in ["WEALTHY_EXILE_COOKIE", "WEALTHY_EXILE_TOKEN"] {
        if let Some(value) = env(name)
            && !value.trim().is_empty()
        {
            return Ok(Credentials {
                cookie: Secret::new(value.trim()),
            });
        }
    }
    let Some(path) = path else {
        return Err(CredentialError::Missing);
    };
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
        std::fs::write(&path, "cookie=first\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        let first = load(|_| None, Some(&path)).unwrap();
        assert_eq!(first.cookie.expose(), "first");

        std::fs::write(&path, "cookie=second\n").unwrap();
        let second = load(|_| None, Some(&path)).unwrap();
        assert_eq!(second.cookie.expose(), "second");
    }

    #[test]
    fn env_wins_and_aliases_work() {
        let from_primary = load(
            |name| (name == "WEALTHY_EXILE_COOKIE").then(|| "env-cookie".to_owned()),
            None,
        )
        .unwrap();
        assert_eq!(from_primary.cookie.expose(), "env-cookie");
        let from_alias = load(
            |name| (name == "WEALTHY_EXILE_TOKEN").then(|| "token".to_owned()),
            None,
        )
        .unwrap();
        assert_eq!(from_alias.cookie.expose(), "token");
    }

    #[cfg(unix)]
    #[test]
    fn a_world_readable_file_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("credentials");
        std::fs::write(&path, "cookie=x\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let error = load(|_| None, Some(&path)).unwrap_err();
        assert!(matches!(error, CredentialError::InsecurePermissions { .. }));
    }

    #[test]
    fn credential_cli_flags_are_not_accepted() {
        use clap::Parser;
        assert!(crate::cli::Cli::try_parse_from(["stash-tui", "--cookie", "x"]).is_err());
        assert!(crate::cli::Cli::try_parse_from(["stash-tui", "--token", "x"]).is_err());
    }
}
