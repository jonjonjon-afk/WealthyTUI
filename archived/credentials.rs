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
use std::fs;
use std::io::Write;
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
    #[error("could not save credential file {path}: {source}")]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("no credential path is available; set XDG_CONFIG_HOME or HOME")]
    NoPath,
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

/// The login flow only needs to save or clear the preferred credential file. The trait keeps the
/// browser/cookie code independent of the on-disk format and makes the flow testable with a temp
/// file.
pub trait CredentialStore: Send + Sync {
    fn save_header(&self, header: &Secret) -> Result<PathBuf, CredentialError>;
    fn clear(&self) -> Result<(), CredentialError>;
}

/// The real `0600` credential file under the platform config directory.
#[derive(Debug, Clone)]
pub struct FileCredentialStore {
    path: PathBuf,
}

impl FileCredentialStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn default_store() -> Result<Self, CredentialError> {
        default_cookie_path()
            .map(Self::new)
            .ok_or(CredentialError::NoPath)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl CredentialStore for FileCredentialStore {
    fn save_header(&self, header: &Secret) -> Result<PathBuf, CredentialError> {
        save_cookie_header(&self.path, header.expose())?;
        Ok(self.path.clone())
    }

    fn clear(&self) -> Result<(), CredentialError> {
        clear_cookie_file(&self.path)
    }
}

/// Atomically write a complete Cookie header to `path` with mode `0600`.
///
/// The old file is never removed first: a temporary file is written in the same directory and
/// renamed over the destination, so a failure leaves the previous valid session intact.
pub fn save_cookie_header(path: &Path, header: &str) -> Result<(), CredentialError> {
    let header = header.trim();
    if header.is_empty() {
        return Err(CredentialError::MalformedCookie {
            path: path.to_path_buf(),
            reason: "the header is empty",
        });
    }
    if header.len() > 16 * 1024 {
        return Err(CredentialError::MalformedCookie {
            path: path.to_path_buf(),
            reason: "the header is too long",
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
    save_private_file(path, header)
}

/// Read a `0600` file, returning `Ok(None)` only when it does not exist.
///
/// Used for the OAuth token file as well as the cookie header. `InsecurePermissions` is never
/// downgraded to a warning: a token that other users can read must be replaced, not used.
pub fn read_private_file(path: &Path) -> Result<Option<String>, CredentialError> {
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
    std::fs::read_to_string(path)
        .map(Some)
        .map_err(|source| CredentialError::Io {
            path: path.to_path_buf(),
            source,
        })
}

/// Atomically write a private (`0600`) file. The previous file survives any failure.
pub fn save_private_file(path: &Path, contents: &str) -> Result<(), CredentialError> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    if let Some(parent) = parent {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder
            .create(parent)
            .map_err(|source| CredentialError::Write {
                path: parent.to_path_buf(),
                source,
            })?;
    }

    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "wealthy-exile.cookie".to_owned());
    let directory = parent.unwrap_or_else(|| Path::new("."));
    let temp = match write_private_temp(directory, &file_name, contents) {
        Ok(temp) => temp,
        Err(source) => {
            return Err(CredentialError::Write {
                path: path.to_path_buf(),
                source,
            });
        }
    };

    if let Err(source) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(CredentialError::Write {
            path: path.to_path_buf(),
            source,
        });
    }
    Ok(())
}

fn write_private_temp(
    directory: &Path,
    file_name: &str,
    contents: &str,
) -> std::io::Result<PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    for _ in 0..32 {
        let temp = directory.join(format!(
            ".{file_name}.tmp-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = match options.open(&temp) {
            Ok(file) => file,
            Err(source) if source.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(source) => return Err(source),
        };
        let result = (|| -> std::io::Result<()> {
            file.write_all(contents.as_bytes())?;
            file.write_all(b"\n")?;
            file.sync_all()?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(fs::Permissions::from_mode(0o600))?;
            }
            Ok(())
        })();
        if let Err(source) = result {
            let _ = fs::remove_file(&temp);
            return Err(source);
        }
        return Ok(temp);
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "could not create a unique temporary credential file",
    ))
}

/// Remove a saved credential file. A missing file is not an error.
pub fn clear_cookie_file(path: &Path) -> Result<(), CredentialError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(CredentialError::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClearedCredentials {
    pub removed: Vec<PathBuf>,
    /// Environment variables that still hold a credential. They cannot be unset for the process.
    pub env_vars: Vec<&'static str>,
}

/// Remove both the preferred file and the legacy file. Environment credentials are reported but
/// never modified.
pub fn clear_default() -> Result<ClearedCredentials, CredentialError> {
    let mut paths = Vec::new();
    if let Some(path) = default_cookie_path() {
        paths.push(path);
    }
    if let Some(path) = default_config_path() {
        paths.push(path);
    }
    let (removed, env_vars) = clear_paths(&paths);
    Ok(ClearedCredentials { removed, env_vars })
}

/// Testable clear path; no environment reads except the explicit `env` names below.
pub fn clear_paths(paths: &[PathBuf]) -> (Vec<PathBuf>, Vec<&'static str>) {
    let mut removed = Vec::new();
    for path in paths {
        if fs::symlink_metadata(path).is_ok() && clear_cookie_file(path).is_ok() {
            removed.push(path.clone());
        }
    }
    (removed, env_credential_names())
}

/// Environment credential variables that are currently set and non-empty. They take precedence
/// over the saved file, so a successful login cannot override them.
pub fn env_credential_names() -> Vec<&'static str> {
    [
        "WEALTHY_EXILE_COOKIE_HEADER",
        "WEALTHY_EXILE_COOKIE",
        "WEALTHY_EXILE_TOKEN",
    ]
    .into_iter()
    .filter(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
    .collect()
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

    #[test]
    fn saving_a_header_is_private_and_replaces_the_old_value() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("nested/wealthy-exile.cookie");
        save_cookie_header(&path, "session=first").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "session=first\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }

        save_cookie_header(&path, "session=second").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "session=second\n");
    }

    #[test]
    fn an_invalid_header_never_touches_the_old_file() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("wealthy-exile.cookie");
        write_private(&path, "session=old\n");
        for header in ["", "no-equals", "session=one\nsession=two"] {
            let error = save_cookie_header(&path, header).unwrap_err();
            assert!(
                matches!(error, CredentialError::MalformedCookie { .. }),
                "{header:?} -> {error:?}"
            );
            assert_eq!(
                std::fs::read_to_string(&path).unwrap(),
                "session=old\n",
                "the old credential must survive {header:?}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_save_failure_keeps_the_old_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("wealthy-exile.cookie");
        write_private(&path, "session=old\n");
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o500)).unwrap();
        let result = save_cookie_header(&path, "session=new");
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(matches!(result, Err(CredentialError::Write { .. })));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "session=old\n");
        assert_eq!(
            std::fs::read_dir(dir.path()).unwrap().count(),
            1,
            "no temporary file is left behind"
        );
    }

    #[cfg(unix)]
    #[test]
    fn saving_over_a_symlink_replaces_the_link_not_its_target() {
        let dir = TempDir::new().unwrap();
        let target = dir.path().join("target");
        write_private(&target, "do-not-touch");
        let link = dir.path().join("wealthy-exile.cookie");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        save_cookie_header(&link, "session=new").unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "do-not-touch");
        assert_eq!(std::fs::read_to_string(&link).unwrap(), "session=new\n");
        assert!(
            !std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }

    #[test]
    fn the_store_trait_saves_and_clears() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("wealthy-exile.cookie");
        let store = FileCredentialStore::new(path.clone());
        let saved = store.save_header(&Secret::new("session=abc")).unwrap();
        assert_eq!(saved, path);
        assert!(path.is_file());
        store.clear().unwrap();
        assert!(!path.exists());
        store.clear().unwrap();
    }

    #[test]
    fn clearing_reports_removed_files_and_ignores_missing_ones() {
        let dir = TempDir::new().unwrap();
        let first = dir.path().join("wealthy-exile.cookie");
        let second = dir.path().join("credentials");
        write_private(&first, "session=one\n");
        write_private(&second, "COOKIE=two\n");
        let missing = dir.path().join("missing");
        let (removed, _env) = clear_paths(&[first.clone(), second.clone(), missing]);
        assert_eq!(removed, vec![first.clone(), second]);
        assert!(!first.exists());
        assert!(clear_cookie_file(&first).is_ok(), "missing is not an error");
    }
}
