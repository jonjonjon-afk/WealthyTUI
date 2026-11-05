//! Zen Browser login support: find the active profile, read only the Wealthy Exile
//! `session` / `session-*` cookies from a read-only copy of `cookies.sqlite`, and open a login tab.
//!
//! Zen (Firefox) keeps cookie values in plain text, but the live database is locked while the
//! browser runs. We therefore copy `cookies.sqlite` plus its WAL/SHM sidecars into a private
//! temporary directory, query that copy, and delete it immediately.
//!
//! This module never writes to the browser profile, never reads cookies for other hosts, and never
//! prints a cookie value. Values are wrapped in [`Secret`].

use std::collections::BTreeMap;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags};

use crate::SystemClock;
use crate::auth::{SessionValidation, validate_candidate};
use crate::clock::Clock;
use crate::credentials::{CredentialStore, FileCredentialStore, Secret};
use crate::model::{Game, StashData, Timestamp};
use crate::providers::wealthy::{WealthyConfig, WealthyExileProvider};

pub const WEALTHY_HOST: &str = "wealthyexile.com";
pub const DEFAULT_LOGIN_URL: &str = "https://wealthyexile.com/stash";

#[derive(Debug, thiserror::Error)]
pub enum ZenError {
    #[error("Zen Browser profile not found under {root}; set STASH_TUI_ZEN_PROFILE")]
    ProfileNotFound { root: PathBuf },
    #[error("multiple Zen profiles found ({paths}); set STASH_TUI_ZEN_PROFILE")]
    AmbiguousProfile { paths: String },
    #[error("could not read {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("the Zen cookie database could not be read: {detail}")]
    Database { detail: String },
    #[error("could not create a private temporary directory: {0}")]
    TempDir(std::io::Error),
    #[error("Zen Browser was not found; install zen-browser or use manual cookie import")]
    BrowserUnavailable,
    #[error("could not open a Zen tab: {0}")]
    Launch(std::io::Error),
}

/// A Zen profile directory and the paths we inspect inside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZenProfile {
    pub root: PathBuf,
    pub dir: PathBuf,
    pub cookies: PathBuf,
}

impl ZenProfile {
    pub fn display_name(&self) -> String {
        self.dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.dir.display().to_string())
    }

    /// The live database can be missing for a brand-new profile; callers should wait for it.
    pub fn has_cookies_db(&self) -> bool {
        self.cookies.is_file()
    }
}

/// One Wealthy Exile session cookie, with its value redacted in Debug output.
#[derive(Clone)]
pub struct SessionCookie {
    pub name: String,
    pub value: Secret,
    pub path: String,
    pub expires_at: Option<Timestamp>,
}

impl std::fmt::Debug for SessionCookie {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SessionCookie")
            .field("name", &self.name)
            .field("path", &self.path)
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

/// A validated-shape Cookie header built from the session cookies found in Zen.
#[derive(Clone)]
pub struct SessionCandidate {
    pub header: Secret,
    pub names: Vec<String>,
    /// Earliest fixed expiry, or `None` when any selected cookie is session-only.
    pub expires_at: Option<Timestamp>,
}

impl std::fmt::Debug for SessionCandidate {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SessionCandidate")
            .field("header", &self.header)
            .field("names", &self.names)
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

/// Discover the active Zen profile.
///
/// Order: explicit override, the profile whose `lock` symlink points at a live PID, the
/// `installs.ini` default, then the `profiles.ini` default. The user's active profile is normally
/// found through `lock`, which avoids the misleading `Default=1` in a secondary profile section.
pub fn discover_profile(
    root_override: Option<&Path>,
    profile_override: Option<&Path>,
) -> Result<ZenProfile, ZenError> {
    discover_profile_with(root_override, profile_override, pid_is_alive)
}

fn discover_profile_with(
    root_override: Option<&Path>,
    profile_override: Option<&Path>,
    is_alive: impl Fn(u32) -> bool,
) -> Result<ZenProfile, ZenError> {
    let profile_override = profile_override
        .map(Path::to_path_buf)
        .or_else(|| std::env::var_os("STASH_TUI_ZEN_PROFILE").map(PathBuf::from));
    if let Some(profile) = profile_override.as_ref()
        && profile.is_absolute()
    {
        return Ok(ZenProfile {
            root: profile
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("/")),
            cookies: profile.join("cookies.sqlite"),
            dir: profile.clone(),
        });
    }

    let root = match root_override {
        Some(path) => path.to_path_buf(),
        None => candidate_roots()
            .into_iter()
            .find(|path| path.is_dir())
            .ok_or_else(|| ZenError::ProfileNotFound {
                root: PathBuf::from("~/.zen"),
            })?,
    };

    if let Some(profile) = profile_override {
        let dir = root.join(profile);
        return Ok(ZenProfile {
            root: root.clone(),
            cookies: dir.join("cookies.sqlite"),
            dir,
        });
    }

    let profiles_ini = parse_ini(&root.join("profiles.ini"));
    let installs_ini = parse_ini(&root.join("installs.ini"));
    let mut candidates = profile_paths(&root, &profiles_ini);

    // If an install names a default, make sure that profile is present even if profiles.ini is
    // incomplete. `installs.ini` is written by Zen and is the authoritative installation default.
    for section in installs_ini.values() {
        if let Some(default) = section.get("Default") {
            let dir = root.join(default);
            if !candidates.iter().any(|candidate| candidate == &dir) {
                candidates.push(dir);
            }
        }
    }

    if candidates.is_empty() {
        return Err(ZenError::ProfileNotFound { root });
    }

    let active: Vec<PathBuf> = candidates
        .iter()
        .filter(|dir| profile_lock_is_alive(dir, &is_alive))
        .cloned()
        .collect();
    let chosen = match active.as_slice() {
        [only] => Some(only.clone()),
        [] => install_default(&root, &installs_ini)
            .filter(|dir| candidates.contains(dir))
            .or_else(|| profiles_default(&root, &profiles_ini))
            .filter(|dir| candidates.contains(dir))
            .or_else(|| (candidates.len() == 1).then(|| candidates[0].clone())),
        many => {
            let default = install_default(&root, &installs_ini);
            let mut matching = many
                .iter()
                .filter(|dir| default.as_ref() == Some(*dir))
                .cloned();
            match (matching.next(), matching.next()) {
                (Some(only), None) => Some(only),
                _ => None,
            }
        }
    };

    let Some(dir) = chosen else {
        return Err(ZenError::AmbiguousProfile {
            paths: candidates
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
                .join(", "),
        });
    };
    Ok(ZenProfile {
        cookies: dir.join("cookies.sqlite"),
        root,
        dir,
    })
}

fn candidate_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(root) = std::env::var_os("STASH_TUI_ZEN_ROOT") {
        roots.push(PathBuf::from(root));
    }
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        roots.push(home.join(".zen"));
        roots.push(home.join(".var/app/app.zen_browser.zen/.zen"));
        roots.push(home.join(".var/app/io.github.zen_browser.zen/.zen"));
    }
    roots
}

fn parse_ini(path: &Path) -> BTreeMap<String, BTreeMap<String, String>> {
    let Ok(text) = fs::read_to_string(path) else {
        return BTreeMap::new();
    };
    let mut sections = BTreeMap::new();
    let mut current = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            current = name.trim().to_owned();
            sections
                .entry(current.clone())
                .or_insert_with(BTreeMap::new);
        } else if let Some((key, value)) = line.split_once('=') {
            sections
                .entry(current.clone())
                .or_insert_with(BTreeMap::new)
                .insert(key.trim().to_owned(), value.trim().to_owned());
        }
    }
    sections
}

fn profile_paths(
    root: &Path,
    profiles_ini: &BTreeMap<String, BTreeMap<String, String>>,
) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for section in profiles_ini.values() {
        let Some(path) = section.get("Path") else {
            continue;
        };
        let relative = section
            .get("IsRelative")
            .map(|value| value != "0")
            .unwrap_or(true);
        let dir = if relative {
            root.join(path)
        } else {
            PathBuf::from(path)
        };
        if !paths.contains(&dir) {
            paths.push(dir);
        }
    }
    paths
}

fn install_default(
    root: &Path,
    installs_ini: &BTreeMap<String, BTreeMap<String, String>>,
) -> Option<PathBuf> {
    installs_ini
        .values()
        .find_map(|section| section.get("Default"))
        .map(|default| root.join(default))
}

fn profiles_default(
    root: &Path,
    profiles_ini: &BTreeMap<String, BTreeMap<String, String>>,
) -> Option<PathBuf> {
    profiles_ini.values().find_map(|section| {
        if section.get("Default").map(String::as_str) == Some("1") {
            section.get("Path").map(|path| {
                if section.get("IsRelative").map(String::as_str) == Some("0") {
                    PathBuf::from(path)
                } else {
                    root.join(path)
                }
            })
        } else {
            None
        }
    })
}

fn profile_lock_is_alive(dir: &Path, is_alive: &impl Fn(u32) -> bool) -> bool {
    let Ok(target) = fs::read_link(dir.join("lock")) else {
        return false;
    };
    let Some(pid) = lock_pid(&target.to_string_lossy()) else {
        return false;
    };
    is_alive(pid)
}

fn lock_pid(target: &str) -> Option<u32> {
    let (_, pid) = target.rsplit_once('+')?;
    pid.trim().parse().ok()
}

#[cfg(target_os = "linux")]
fn pid_is_alive(pid: u32) -> bool {
    let proc_dir = Path::new("/proc").join(pid.to_string());
    if !proc_dir.exists() {
        return false;
    }
    // A stale lock can point at a reused PID. Only count it when the process is a Zen/Firefox
    // instance; the user's running process is `zen-bin`.
    fs::read_to_string(proc_dir.join("comm"))
        .map(|comm| {
            let comm = comm.to_ascii_lowercase();
            comm.contains("zen") || comm.contains("firefox")
        })
        .unwrap_or(false)
}

#[cfg(not(target_os = "linux"))]
fn pid_is_alive(_pid: u32) -> bool {
    false
}

/// Read the session cookies from a private copy of the profile database.
///
/// `Ok(None)` means no usable session cookie exists yet. The caller should poll again after the
/// browser writes a new cookie.
pub fn read_session_cookies(
    profile: &ZenProfile,
    now: Timestamp,
) -> Result<Option<SessionCandidate>, ZenError> {
    if !profile.has_cookies_db() {
        return Ok(None);
    }
    let temp = PrivateTempDir::create()?;
    let copied = temp.path.join("cookies.sqlite");
    copy_private(&profile.cookies, &copied)?;
    for sidecar in ["cookies.sqlite-wal", "cookies.sqlite-shm"] {
        let source = profile.dir.join(sidecar);
        if source.is_file() {
            copy_private(&source, &temp.path.join(sidecar))?;
        }
    }

    let connection = Connection::open_with_flags(
        &copied,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| ZenError::Database {
        detail: sanitize_db_error(&error.to_string()),
    })?;
    let mut statement = connection
        .prepare(
            "SELECT name, value, path, expiry
             FROM moz_cookies
             WHERE host IN (?1, ?2)
               AND (name = 'session' OR name LIKE 'session-%')
             ORDER BY name, path",
        )
        .map_err(|error| ZenError::Database {
            detail: sanitize_db_error(&error.to_string()),
        })?;
    let rows = statement
        .query_map([WEALTHY_HOST, ".wealthyexile.com"], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })
        .map_err(|error| ZenError::Database {
            detail: sanitize_db_error(&error.to_string()),
        })?;

    let mut cookies: BTreeMap<String, SessionCookie> = BTreeMap::new();
    for row in rows {
        let (name, value, path, expiry) = row.map_err(|error| ZenError::Database {
            detail: sanitize_db_error(&error.to_string()),
        })?;
        if !valid_cookie_name(&name) || !valid_cookie_value(&value) {
            continue;
        }
        if !path_applies_to_stash(&path) {
            continue;
        }
        let expires_at = match expiry {
            0 => None,
            value if value <= now => continue,
            value => Some(value),
        };
        let cookie = SessionCookie {
            name: name.clone(),
            value: Secret::new(value),
            path,
            expires_at,
        };
        // The same name can appear with different paths. Keep the most specific path, then the
        // latest expiry; the browser itself would send both, but one session token is enough.
        match cookies.get(&name) {
            Some(existing) if path_rank(&existing.path) >= path_rank(&cookie.path) => {}
            Some(existing)
                if existing.path == cookie.path
                    && existing.expires_at.unwrap_or(i64::MAX)
                        >= cookie.expires_at.unwrap_or(i64::MAX) => {}
            _ => {
                cookies.insert(name, cookie);
            }
        }
    }

    if cookies.is_empty() {
        return Ok(None);
    }
    let names: Vec<String> = cookies.keys().cloned().collect();
    let header = cookies
        .values()
        .map(|cookie| format!("{}={}", cookie.name, cookie.value.expose()))
        .collect::<Vec<_>>()
        .join("; ");
    let expires_at = cookies
        .values()
        .map(|cookie| cookie.expires_at)
        .try_fold(None, |current: Option<Timestamp>, expiry| {
            let expiry = expiry?;
            Some(Some(match current {
                Some(current) => current.min(expiry),
                None => expiry,
            }))
        })
        .flatten();
    Ok(Some(SessionCandidate {
        header: Secret::new(header),
        names,
        expires_at,
    }))
}

fn valid_cookie_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn valid_cookie_value(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 8192
        && value.bytes().all(|byte| {
            (0x21..=0x7e).contains(&byte) && !matches!(byte, b';' | b',' | b'"' | b'\\')
        })
}

fn path_applies_to_stash(path: &str) -> bool {
    path.is_empty() || path == "/" || path == "/stash"
}

fn path_rank(path: &str) -> usize {
    if path == "/stash" {
        2
    } else if path == "/" {
        1
    } else {
        0
    }
}

fn sanitize_db_error(error: &str) -> String {
    // SQLite messages never contain row values, but keep them short and single-line anyway.
    let one_line: String = error
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .take(160)
        .collect();
    one_line.trim().to_owned()
}

fn copy_private(source: &Path, destination: &Path) -> Result<(), ZenError> {
    fs::copy(source, destination).map_err(|source| ZenError::Io {
        path: destination.to_path_buf(),
        source,
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let permissions = fs::Permissions::from_mode(0o600);
        let _ = fs::set_permissions(destination, permissions);
    }
    Ok(())
}

struct PrivateTempDir {
    path: PathBuf,
}

impl PrivateTempDir {
    fn create() -> Result<Self, ZenError> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let base = std::env::temp_dir();
        for _ in 0..32 {
            let suffix = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = base.join(format!("stash-tui-zen-{}-{suffix}", std::process::id()));
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            match builder.create(&path) {
                Ok(()) => return Ok(Self { path }),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(ZenError::TempDir(error)),
            }
        }
        Err(ZenError::TempDir(std::io::Error::other(
            "could not find a unique temporary directory name",
        )))
    }
}

impl Drop for PrivateTempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Watches a profile's cookie database and returns a candidate only when the database changes and
/// the resulting session header differs from the last one seen.
pub struct CookieWatcher {
    profile: ZenProfile,
    signature: Option<DbSignature>,
    last_header_hash: Option<u64>,
    checked_once: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DbSignature {
    db_len: u64,
    db_modified: u128,
    wal_len: u64,
    wal_modified: u128,
}

impl CookieWatcher {
    pub fn new(profile: ZenProfile) -> Self {
        Self {
            profile,
            signature: None,
            last_header_hash: None,
            checked_once: false,
        }
    }

    pub fn profile(&self) -> &ZenProfile {
        &self.profile
    }

    pub fn poll(&mut self, now: Timestamp) -> Result<Option<SessionCandidate>, ZenError> {
        let signature = database_signature(&self.profile);
        if self.checked_once && signature == self.signature {
            return Ok(None);
        }
        self.signature = signature;
        self.checked_once = true;

        let Some(candidate) = read_session_cookies(&self.profile, now)? else {
            return Ok(None);
        };
        let hash = header_hash(&candidate.header);
        if Some(hash) == self.last_header_hash {
            return Ok(None);
        }
        self.last_header_hash = Some(hash);
        Ok(Some(candidate))
    }
}

fn database_signature(profile: &ZenProfile) -> Option<DbSignature> {
    let db = metadata_signature(&profile.cookies)?;
    let wal = metadata_signature(&profile.dir.join("cookies.sqlite-wal"));
    Some(DbSignature {
        db_len: db.0,
        db_modified: db.1,
        wal_len: wal.map(|value| value.0).unwrap_or(0),
        wal_modified: wal.map(|value| value.1).unwrap_or(0),
    })
}

fn metadata_signature(path: &Path) -> Option<(u64, u128)> {
    let metadata = fs::metadata(path).ok()?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    Some((metadata.len(), modified))
}

fn header_hash(header: &Secret) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    header.expose().hash(&mut hasher);
    hasher.finish()
}

impl CookieWatcher {
    /// Force the next poll to re-read the database even if its mtime did not change.
    pub fn retry_next(&mut self) {
        self.checked_once = false;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BrowserKind {
    Zen,
    XdgOpen,
}

#[derive(Debug, Clone)]
struct BrowserCommand {
    program: PathBuf,
    kind: BrowserKind,
}

/// Open the login page in the user's running Zen Browser.
pub fn open_tab(login_url: &str) -> Result<(), ZenError> {
    open_tab_with(login_url, None)
}

/// Testable launcher. `browser` bypasses discovery and is spawned with `--new-tab` so a fake
/// script can record the invocation.
pub fn open_tab_with(login_url: &str, browser: Option<&Path>) -> Result<(), ZenError> {
    let env_browser = std::env::var_os("STASH_TUI_ZEN_BROWSER").map(PathBuf::from);
    let browser = browser.map(Path::to_path_buf).or(env_browser);
    let path_var = std::env::var_os("PATH");
    let Some(command) = find_browser_with(path_var.as_deref(), browser.as_deref()) else {
        return Err(ZenError::BrowserUnavailable);
    };
    let mut process = Command::new(&command.program);
    match command.kind {
        BrowserKind::Zen => {
            process.arg("--new-tab").arg(login_url);
        }
        BrowserKind::XdgOpen => {
            process.arg(login_url);
        }
    }
    let mut child = process
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(ZenError::Launch)?;
    // `zen-browser --new-tab` forwards to the existing instance and exits. If it is the browser
    // itself (no running instance), reaping in a detached thread keeps the TUI responsive.
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn find_browser_with(
    path_var: Option<&std::ffi::OsStr>,
    override_path: Option<&Path>,
) -> Option<BrowserCommand> {
    if let Some(path) = override_path {
        let program = if path.is_absolute() {
            path.to_path_buf()
        } else {
            find_in_path(path_var, &path.to_string_lossy())?
        };
        return is_executable(&program).then_some(BrowserCommand {
            program,
            kind: BrowserKind::Zen,
        });
    }

    // `zen` is deliberately absent: on this distribution it is the Zen Language Compiler, not Zen
    // Browser. The browser wrapper is `zen-browser`.
    for name in ["zen-browser", "zen-browser-bin"] {
        if let Some(program) = find_in_path(path_var, name) {
            return Some(BrowserCommand {
                program,
                kind: BrowserKind::Zen,
            });
        }
    }
    let packaged = PathBuf::from("/opt/zen-browser-bin/zen-bin");
    if is_executable(&packaged) {
        return Some(BrowserCommand {
            program: packaged,
            kind: BrowserKind::Zen,
        });
    }
    if let Some(program) = find_in_path(path_var, "xdg-open") {
        return Some(BrowserCommand {
            program,
            kind: BrowserKind::XdgOpen,
        });
    }
    None
}

fn find_in_path(path_var: Option<&std::ffi::OsStr>, name: &str) -> Option<PathBuf> {
    for directory in std::env::split_paths(path_var?) {
        let candidate = directory.join(name);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path)
            .map(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

/// A session validator. The production implementation uses the existing Wealthy Exile provider
/// with exactly one `GET /stash`; tests inject a deterministic validator.
pub trait SessionValidator: Send + Sync {
    fn validate(&self, header: &Secret) -> SessionValidation;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct WealthyExileValidator;

impl SessionValidator for WealthyExileValidator {
    fn validate(&self, header: &Secret) -> SessionValidation {
        let provider = match WealthyExileProvider::new(WealthyConfig::new(Game::Poe1, false)) {
            Ok(provider) => provider,
            Err(_) => {
                return SessionValidation::Failed(
                    "could not create the Wealthy Exile client".to_owned(),
                );
            }
        };
        validate_candidate(&provider.with_cookie_header(header.clone()), &SystemClock)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginPhase {
    OpeningBrowser,
    WaitingForLogin { profile: String },
    Validating,
    Retrying(String),
    Expired,
    Saving,
}

impl LoginPhase {
    pub fn status_text(&self) -> String {
        match self {
            Self::OpeningBrowser => "Opening a tab in Zen Browser…".to_owned(),
            Self::WaitingForLogin { profile } => {
                format!("Waiting for login in Zen ({profile})…")
            }
            Self::Validating => "Found a Wealthy Exile session — validating…".to_owned(),
            Self::Retrying(reason) => {
                format!("Could not verify the session yet: {reason}; retrying…")
            }
            Self::Expired => {
                "The existing Zen session is expired. Complete the login in the browser.".to_owned()
            }
            Self::Saving => "Session valid — saving…".to_owned(),
        }
    }
}

#[derive(Debug)]
pub enum LoginOutcome {
    Success {
        data: Option<StashData>,
        expires_at: Option<Timestamp>,
        saved_path: PathBuf,
    },
    Failed(String),
    Cancelled,
    TimedOut,
}

impl LoginOutcome {
    pub fn status_text(&self) -> String {
        match self {
            Self::Success { expires_at, .. } => match expires_at {
                Some(expires) => format!(
                    "Session saved (expires {})",
                    crate::timefmt::format_utc(*expires)
                ),
                None => "Session saved".to_owned(),
            },
            Self::Failed(reason) => format!("Login failed: {reason}"),
            Self::Cancelled => "Login cancelled".to_owned(),
            Self::TimedOut => "Login timed out".to_owned(),
        }
    }
}

#[derive(Debug)]
pub enum LoginEvent {
    Phase(LoginPhase),
    Done(LoginOutcome),
}

/// Everything the background login worker needs. The default validator performs the real
/// `GET /stash`; the default store writes the `0600` credential file.
pub struct ZenLoginConfig {
    pub root: Option<PathBuf>,
    pub profile: Option<PathBuf>,
    pub cookie_path: PathBuf,
    pub login_url: String,
    pub timeout: Duration,
    pub poll_interval: Duration,
    pub validation_retry: Duration,
    pub browser: Option<PathBuf>,
    pub validator: Arc<dyn SessionValidator>,
    pub store: Arc<dyn CredentialStore>,
}

impl Clone for ZenLoginConfig {
    fn clone(&self) -> Self {
        Self {
            root: self.root.clone(),
            profile: self.profile.clone(),
            cookie_path: self.cookie_path.clone(),
            login_url: self.login_url.clone(),
            timeout: self.timeout,
            poll_interval: self.poll_interval,
            validation_retry: self.validation_retry,
            browser: self.browser.clone(),
            validator: Arc::clone(&self.validator),
            store: Arc::clone(&self.store),
        }
    }
}

impl std::fmt::Debug for ZenLoginConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ZenLoginConfig")
            .field("root", &self.root)
            .field("profile", &self.profile)
            .field("cookie_path", &self.cookie_path)
            .field("login_url", &self.login_url)
            .field("timeout", &self.timeout)
            .field("poll_interval", &self.poll_interval)
            .field("validation_retry", &self.validation_retry)
            .field("browser", &self.browser)
            .finish_non_exhaustive()
    }
}

impl ZenLoginConfig {
    pub fn new(cookie_path: PathBuf) -> Self {
        let store = Arc::new(FileCredentialStore::new(cookie_path.clone()));
        Self {
            root: None,
            profile: None,
            cookie_path,
            login_url: DEFAULT_LOGIN_URL.to_owned(),
            timeout: Duration::from_secs(300),
            poll_interval: Duration::from_secs(1),
            // At least the same 60 s read interval as the sync engine. This is also the delay
            // before retrying a transient validation failure.
            validation_retry: Duration::from_secs(60),
            browser: None,
            validator: Arc::new(WealthyExileValidator),
            store,
        }
    }

    pub fn with_root(mut self, root: Option<PathBuf>) -> Self {
        self.root = root;
        self
    }

    pub fn with_profile(mut self, profile: Option<PathBuf>) -> Self {
        self.profile = profile;
        self
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn with_poll_interval(mut self, interval: Duration) -> Self {
        self.poll_interval = interval;
        self
    }

    pub fn with_validation_retry(mut self, retry: Duration) -> Self {
        self.validation_retry = retry;
        self
    }

    pub fn with_browser(mut self, browser: Option<PathBuf>) -> Self {
        self.browser = browser;
        self
    }

    pub fn with_validator(mut self, validator: Arc<dyn SessionValidator>) -> Self {
        self.validator = validator;
        self
    }

    pub fn with_store(mut self, store: Arc<dyn CredentialStore>) -> Self {
        self.store = store;
        self
    }
}

/// A running background login. The UI polls [`Self::try_recv`] and must call
/// [`Self::cancel_and_join`] on quit so no worker outlives the TUI.
pub struct LoginHandle {
    receiver: Receiver<LoginEvent>,
    cancel: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl LoginHandle {
    pub fn try_recv(&self) -> Option<LoginEvent> {
        self.receiver.try_recv().ok()
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    pub fn cancel_and_join(&mut self) {
        self.cancel();
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

pub fn start(config: ZenLoginConfig) -> LoginHandle {
    let (sender, receiver) = channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let thread_cancel = Arc::clone(&cancel);
    let join = thread::spawn(move || {
        let outcome = run_worker(&config, &thread_cancel, &mut |event| {
            let _ = sender.send(event);
        });
        let _ = sender.send(LoginEvent::Done(outcome));
    });
    LoginHandle {
        receiver,
        cancel,
        join: Some(join),
    }
}

/// Blocking variant for `stash-tui auth login`. Phase callbacks print status lines; the outcome is
/// returned to the caller.
pub fn run_blocking(config: ZenLoginConfig, mut on_phase: impl FnMut(LoginPhase)) -> LoginOutcome {
    let cancel = AtomicBool::new(false);
    run_worker(&config, &cancel, &mut |event| {
        if let LoginEvent::Phase(phase) = event {
            on_phase(phase);
        }
    })
}

fn run_worker(
    config: &ZenLoginConfig,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(LoginEvent),
) -> LoginOutcome {
    emit(LoginEvent::Phase(LoginPhase::OpeningBrowser));
    let profile = match discover_profile(config.root.as_deref(), config.profile.as_deref()) {
        Ok(profile) => profile,
        Err(error) => return LoginOutcome::Failed(error.to_string()),
    };
    let profile_name = profile.display_name();
    if let Err(error) = open_tab_with(&config.login_url, config.browser.as_deref()) {
        return LoginOutcome::Failed(error.to_string());
    }
    emit(LoginEvent::Phase(LoginPhase::WaitingForLogin {
        profile: profile_name,
    }));

    let deadline = Instant::now() + config.timeout;
    let mut watcher = CookieWatcher::new(profile);
    let mut pending: Option<SessionCandidate> = None;
    let mut retry_at: Option<Instant> = None;
    let mut last_validation: Option<Instant> = None;

    loop {
        if cancel.load(Ordering::SeqCst) {
            return LoginOutcome::Cancelled;
        }
        if Instant::now() >= deadline {
            return LoginOutcome::TimedOut;
        }
        let now = SystemClock.now();
        match watcher.poll(now) {
            Ok(Some(candidate)) => {
                pending = Some(candidate);
                retry_at = None;
            }
            Ok(None) => {}
            Err(error) => {
                emit(LoginEvent::Phase(LoginPhase::Retrying(error.to_string())));
                watcher.retry_next();
                retry_at = Some(Instant::now() + config.validation_retry);
            }
        }

        let read_interval_ok = last_validation
            .map(|at| at.elapsed() >= config.validation_retry)
            .unwrap_or(true);
        let ready = pending.is_some()
            && read_interval_ok
            && retry_at.map(|at| Instant::now() >= at).unwrap_or(true);
        if ready {
            let candidate = pending.clone().expect("checked above");
            last_validation = Some(Instant::now());
            emit(LoginEvent::Phase(LoginPhase::Validating));
            match config.validator.validate(&candidate.header) {
                SessionValidation::Valid { data } => {
                    if cancel.load(Ordering::SeqCst) {
                        return LoginOutcome::Cancelled;
                    }
                    emit(LoginEvent::Phase(LoginPhase::Saving));
                    return match config.store.save_header(&candidate.header) {
                        Ok(saved_path) => LoginOutcome::Success {
                            data,
                            expires_at: candidate.expires_at,
                            saved_path,
                        },
                        Err(error) => {
                            LoginOutcome::Failed(format!("could not save the session: {error}"))
                        }
                    };
                }
                SessionValidation::Expired => {
                    emit(LoginEvent::Phase(LoginPhase::Expired));
                    pending = None;
                    retry_at = None;
                }
                SessionValidation::Failed(reason) => {
                    emit(LoginEvent::Phase(LoginPhase::Retrying(reason)));
                    retry_at = Some(Instant::now() + config.validation_retry);
                }
            }
        }

        sleep_in_steps(config.poll_interval, cancel);
    }
}

fn sleep_in_steps(total: Duration, cancel: &AtomicBool) {
    let mut remaining = total;
    while !remaining.is_zero() {
        if cancel.load(Ordering::SeqCst) {
            return;
        }
        let step = remaining.min(Duration::from_millis(100));
        thread::sleep(step);
        remaining -= step;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::TempDir;

    const NOW: Timestamp = 1_800_000_000_000;

    fn profile(dir: &Path) -> ZenProfile {
        ZenProfile {
            root: dir.to_path_buf(),
            dir: dir.to_path_buf(),
            cookies: dir.join("cookies.sqlite"),
        }
    }

    fn insert(
        connection: &Connection,
        name: &str,
        value: &str,
        host: &str,
        path: &str,
        expiry: i64,
    ) {
        connection
            .execute(
                "INSERT INTO moz_cookies (name, value, host, path, expiry) VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![name, value, host, path, expiry],
            )
            .unwrap();
    }

    #[test]
    fn reads_only_wealthy_session_cookies() {
        let dir = TempDir::new().unwrap();
        let profile = profile(dir.path());
        let connection = Connection::open(&profile.cookies).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE moz_cookies (
                    name TEXT NOT NULL, value TEXT NOT NULL, host TEXT NOT NULL,
                    path TEXT NOT NULL, expiry INTEGER NOT NULL
                );",
            )
            .unwrap();
        insert(
            &connection,
            "session-Allflame-1",
            "alpha",
            WEALTHY_HOST,
            "/",
            NOW + 1_000,
        );
        insert(&connection, "session", "beta", ".wealthyexile.com", "/", 0);
        insert(&connection, "theme", "dark", WEALTHY_HOST, "/", NOW + 1_000);
        insert(
            &connection,
            "session-evil",
            "nope",
            "evilwealthyexile.com",
            "/",
            NOW + 1_000,
        );
        insert(
            &connection,
            "session-old",
            "old",
            WEALTHY_HOST,
            "/",
            NOW - 1,
        );
        insert(
            &connection,
            "session-otherpath",
            "path",
            WEALTHY_HOST,
            "/foo",
            NOW + 1_000,
        );
        drop(connection);

        let candidate = read_session_cookies(&profile, NOW).unwrap().unwrap();
        assert_eq!(candidate.names, vec!["session", "session-Allflame-1"]);
        assert_eq!(
            candidate.header.expose(),
            "session=beta; session-Allflame-1=alpha"
        );
        assert_eq!(
            candidate.expires_at, None,
            "a session cookie has no fixed expiry"
        );
        let rendered = format!("{candidate:?}");
        assert!(!rendered.contains("alpha"));
        assert!(!rendered.contains("beta"));
        assert!(rendered.contains("[redacted]"));
    }

    #[test]
    fn rejects_values_that_cannot_be_sent_in_a_cookie_header() {
        let dir = TempDir::new().unwrap();
        let profile = profile(dir.path());
        let connection = Connection::open(&profile.cookies).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE moz_cookies (
                    name TEXT NOT NULL, value TEXT NOT NULL, host TEXT NOT NULL,
                    path TEXT NOT NULL, expiry INTEGER NOT NULL
                );",
            )
            .unwrap();
        for (name, value) in [
            ("session", "good"),
            ("session-bad", "bad;value"),
            ("session-newline", "bad\nvalue"),
            ("session-space", "bad value"),
        ] {
            insert(&connection, name, value, WEALTHY_HOST, "/", 0);
        }
        drop(connection);
        let candidate = read_session_cookies(&profile, NOW).unwrap().unwrap();
        assert_eq!(candidate.names, vec!["session"]);
        assert_eq!(candidate.header.expose(), "session=good");
    }

    #[test]
    fn a_locked_wal_database_is_read_from_a_copy() {
        let dir = TempDir::new().unwrap();
        let profile = profile(dir.path());
        let connection = Connection::open(&profile.cookies).unwrap();
        connection
            .execute_batch("PRAGMA journal_mode=WAL;")
            .unwrap();
        connection
            .execute_batch(
                "CREATE TABLE moz_cookies (
                    name TEXT NOT NULL, value TEXT NOT NULL, host TEXT NOT NULL,
                    path TEXT NOT NULL, expiry INTEGER NOT NULL
                );",
            )
            .unwrap();
        insert(
            &connection,
            "session-Allflame-1",
            "locked-but-readable",
            WEALTHY_HOST,
            "/",
            NOW + 1_000,
        );
        // Keep the writer connection open; the copy must include the WAL.
        let candidate = read_session_cookies(&profile, NOW).unwrap().unwrap();
        assert_eq!(
            candidate.header.expose(),
            "session-Allflame-1=locked-but-readable"
        );
        assert!(profile.dir.join("cookies.sqlite-wal").is_file());
        drop(connection);
    }

    #[test]
    fn watcher_returns_a_candidate_only_when_the_header_changes() {
        let dir = TempDir::new().unwrap();
        let profile = profile(dir.path());
        let connection = Connection::open(&profile.cookies).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE moz_cookies (
                    name TEXT NOT NULL, value TEXT NOT NULL, host TEXT NOT NULL,
                    path TEXT NOT NULL, expiry INTEGER NOT NULL
                );",
            )
            .unwrap();
        insert(
            &connection,
            "session-Allflame-1",
            "first",
            WEALTHY_HOST,
            "/",
            NOW + 1_000,
        );
        let mut watcher = CookieWatcher::new(profile.clone());
        let first = watcher.poll(NOW).unwrap().unwrap();
        assert_eq!(first.header.expose(), "session-Allflame-1=first");
        assert!(watcher.poll(NOW).unwrap().is_none());

        connection
            .execute(
                "UPDATE moz_cookies SET value = 'second' WHERE name = 'session-Allflame-1'",
                [],
            )
            .unwrap();
        let second = watcher.poll(NOW).unwrap().unwrap();
        assert_eq!(second.header.expose(), "session-Allflame-1=second");
        assert!(watcher.poll(NOW).unwrap().is_none());
    }

    fn write(path: &Path, text: &str) {
        let mut file = fs::File::create(path).unwrap();
        file.write_all(text.as_bytes()).unwrap();
    }

    #[test]
    fn profile_discovery_prefers_the_live_lock() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("default")).unwrap();
        fs::create_dir_all(root.join("other")).unwrap();
        write(
            &root.join("profiles.ini"),
            "[Profile0]\nPath=default\nIsRelative=1\nDefault=1\n\
             [Profile1]\nPath=other\nIsRelative=1\n",
        );
        write(
            &root.join("installs.ini"),
            "[ABC]\nDefault=default\nLocked=1\n",
        );
        #[cfg(unix)]
        std::os::unix::fs::symlink("192.168.0.14:+4242", root.join("other/lock")).unwrap();

        let discovered = discover_profile_with(Some(root), None, |pid| pid == 4242).unwrap();
        assert_eq!(discovered.dir, root.join("other"));
    }

    #[test]
    fn profile_discovery_falls_back_to_installs_ini() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("default")).unwrap();
        fs::create_dir_all(root.join("other")).unwrap();
        write(
            &root.join("profiles.ini"),
            "[Profile0]\nPath=other\nIsRelative=1\nDefault=1\n\
             [Profile1]\nPath=default\nIsRelative=1\n",
        );
        write(
            &root.join("installs.ini"),
            "[ABC]\nDefault=default\nLocked=1\n",
        );
        let discovered = discover_profile_with(Some(root), None, |_| false).unwrap();
        assert_eq!(discovered.dir, root.join("default"));
    }

    #[test]
    fn an_explicit_profile_wins_and_a_relative_path_joins_the_root() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("chosen")).unwrap();
        let discovered =
            discover_profile_with(Some(root), Some(Path::new("chosen")), |_| false).unwrap();
        assert_eq!(discovered.dir, root.join("chosen"));
        assert_eq!(discovered.cookies, root.join("chosen/cookies.sqlite"));
    }

    #[test]
    fn an_absolute_profile_override_does_not_need_a_root() {
        let dir = TempDir::new().unwrap();
        let profile = dir.path().join("chosen");
        fs::create_dir_all(&profile).unwrap();
        let discovered = discover_profile_with(
            Some(Path::new("/definitely/not/zen")),
            Some(&profile),
            |_| false,
        )
        .unwrap();
        assert_eq!(discovered.dir, profile);
        assert_eq!(discovered.cookies, profile.join("cookies.sqlite"));
    }

    #[test]
    fn ambiguous_profiles_are_reported_without_reading_cookies() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("one")).unwrap();
        fs::create_dir_all(root.join("two")).unwrap();
        write(
            &root.join("profiles.ini"),
            "[A]\nPath=one\nIsRelative=1\n[B]\nPath=two\nIsRelative=1\n",
        );
        let error = discover_profile_with(Some(root), None, |_| false).unwrap_err();
        assert!(matches!(error, ZenError::AmbiguousProfile { .. }));
    }

    #[test]
    fn lock_pid_parses_the_observed_format() {
        assert_eq!(lock_pid("192.168.0.14:+4014"), Some(4014));
        assert_eq!(lock_pid("localhost:+12"), Some(12));
        assert_eq!(lock_pid("garbage"), None);
    }

    #[test]
    fn missing_database_means_no_candidate() {
        let dir = TempDir::new().unwrap();
        let profile = profile(dir.path());
        assert!(read_session_cookies(&profile, NOW).unwrap().is_none());
    }

    struct FixedValidator {
        result: SessionValidation,
        seen: std::sync::Mutex<Option<String>>,
    }

    impl FixedValidator {
        fn new(result: SessionValidation) -> Self {
            Self {
                result,
                seen: std::sync::Mutex::new(None),
            }
        }
    }

    impl SessionValidator for FixedValidator {
        fn validate(&self, header: &Secret) -> SessionValidation {
            *self.seen.lock().unwrap() = Some(header.expose().to_owned());
            self.result.clone()
        }
    }

    struct SequenceValidator {
        results: std::sync::Mutex<std::collections::VecDeque<SessionValidation>>,
    }

    impl SequenceValidator {
        fn new(results: Vec<SessionValidation>) -> Self {
            Self {
                results: std::sync::Mutex::new(results.into()),
            }
        }
    }

    impl SessionValidator for SequenceValidator {
        fn validate(&self, _header: &Secret) -> SessionValidation {
            self.results
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(SessionValidation::Expired)
        }
    }

    struct MemoryStore {
        saved: std::sync::Mutex<Option<String>>,
        fail: bool,
    }

    impl MemoryStore {
        fn new(fail: bool) -> Self {
            Self {
                saved: std::sync::Mutex::new(None),
                fail,
            }
        }
    }

    impl CredentialStore for MemoryStore {
        fn save_header(
            &self,
            header: &Secret,
        ) -> Result<PathBuf, crate::credentials::CredentialError> {
            if self.fail {
                return Err(crate::credentials::CredentialError::Write {
                    path: PathBuf::from("/tmp/failing-store"),
                    source: std::io::Error::other("test failure"),
                });
            }
            *self.saved.lock().unwrap() = Some(header.expose().to_owned());
            Ok(PathBuf::from("/tmp/saved.cookie"))
        }

        fn clear(&self) -> Result<(), crate::credentials::CredentialError> {
            Ok(())
        }
    }

    fn profile_with_session(root: &Path) -> PathBuf {
        let dir = root.join("profile");
        fs::create_dir_all(&dir).unwrap();
        write(
            &root.join("profiles.ini"),
            "[Profile0]\nName=Test\nPath=profile\nIsRelative=1\nDefault=1\n",
        );
        let connection = Connection::open(dir.join("cookies.sqlite")).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE moz_cookies (
                    name TEXT NOT NULL, value TEXT NOT NULL, host TEXT NOT NULL,
                    path TEXT NOT NULL, expiry INTEGER NOT NULL
                );",
            )
            .unwrap();
        insert(
            &connection,
            "session-Allflame-1",
            "worker-token",
            WEALTHY_HOST,
            "/",
            0,
        );
        dir
    }

    fn login_config(
        root: &Path,
        validator: Arc<dyn SessionValidator>,
        store: Arc<dyn CredentialStore>,
    ) -> ZenLoginConfig {
        ZenLoginConfig::new(root.join("saved.cookie"))
            .with_root(Some(root.to_path_buf()))
            .with_browser(Some(PathBuf::from("/bin/true")))
            .with_timeout(Duration::from_millis(500))
            .with_poll_interval(Duration::from_millis(20))
            .with_validation_retry(Duration::from_millis(20))
            .with_validator(validator)
            .with_store(store)
    }

    #[test]
    fn the_default_validation_interval_is_sixty_seconds() {
        let config = ZenLoginConfig::new(PathBuf::from("/tmp/example.cookie"));
        assert_eq!(config.validation_retry, Duration::from_secs(60));
        assert_eq!(config.timeout, Duration::from_secs(300));
        assert_eq!(config.login_url, DEFAULT_LOGIN_URL);
    }

    #[test]
    fn worker_saves_a_valid_session_and_reports_phases() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        profile_with_session(root);
        let validator = Arc::new(FixedValidator::new(SessionValidation::Valid { data: None }));
        let store = Arc::new(MemoryStore::new(false));
        let mut phases = Vec::new();
        let outcome = run_blocking(
            login_config(root, validator.clone(), store.clone()),
            |phase| {
                phases.push(phase);
            },
        );
        match outcome {
            LoginOutcome::Success {
                data, saved_path, ..
            } => {
                assert!(data.is_none());
                assert_eq!(saved_path, PathBuf::from("/tmp/saved.cookie"));
            }
            other => panic!("expected success, got {other:?}"),
        }
        assert!(phases.contains(&LoginPhase::OpeningBrowser));
        assert!(
            phases
                .iter()
                .any(|phase| matches!(phase, LoginPhase::WaitingForLogin { .. }))
        );
        assert!(phases.contains(&LoginPhase::Validating));
        assert!(phases.contains(&LoginPhase::Saving));
        assert_eq!(
            store.saved.lock().unwrap().as_deref(),
            Some("session-Allflame-1=worker-token")
        );
        assert_eq!(
            validator.seen.lock().unwrap().as_deref(),
            Some("session-Allflame-1=worker-token")
        );
    }

    #[test]
    fn worker_keeps_waiting_after_an_expired_session() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        profile_with_session(root);
        let validator = Arc::new(FixedValidator::new(SessionValidation::Expired));
        let store = Arc::new(MemoryStore::new(false));
        let mut phases = Vec::new();
        let mut config = login_config(root, validator, store.clone());
        config.timeout = Duration::from_millis(150);
        let outcome = run_blocking(config, |phase| phases.push(phase));
        assert!(matches!(outcome, LoginOutcome::TimedOut), "{outcome:?}");
        assert!(phases.contains(&LoginPhase::Expired));
        assert!(store.saved.lock().unwrap().is_none());
    }

    #[test]
    fn worker_retries_a_transient_validation_failure() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        profile_with_session(root);
        let validator = Arc::new(SequenceValidator::new(vec![
            SessionValidation::Failed("temporary network error".to_owned()),
            SessionValidation::Valid { data: None },
        ]));
        let store = Arc::new(MemoryStore::new(false));
        let mut phases = Vec::new();
        let outcome = run_blocking(login_config(root, validator, store.clone()), |phase| {
            phases.push(phase);
        });
        assert!(
            matches!(outcome, LoginOutcome::Success { .. }),
            "{outcome:?}"
        );
        assert!(
            phases
                .iter()
                .any(|phase| matches!(phase, LoginPhase::Retrying(_)))
        );
        assert_eq!(
            store.saved.lock().unwrap().as_deref(),
            Some("session-Allflame-1=worker-token")
        );
    }

    #[test]
    fn worker_reports_a_save_failure_without_leaking_the_header() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        profile_with_session(root);
        let validator = Arc::new(FixedValidator::new(SessionValidation::Valid { data: None }));
        let store = Arc::new(MemoryStore::new(true));
        let outcome = run_blocking(login_config(root, validator, store), |_| {});
        match outcome {
            LoginOutcome::Failed(reason) => {
                assert!(reason.contains("could not save the session"));
                assert!(!reason.contains("worker-token"));
            }
            other => panic!("expected a save failure, got {other:?}"),
        }
    }

    #[test]
    fn worker_times_out_without_a_cookie() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("profile")).unwrap();
        write(
            &root.join("profiles.ini"),
            "[Profile0]\nPath=profile\nIsRelative=1\nDefault=1\n",
        );
        let validator = Arc::new(FixedValidator::new(SessionValidation::Expired));
        let store = Arc::new(MemoryStore::new(false));
        let mut config = login_config(root, validator, store);
        config.timeout = Duration::from_millis(120);
        let outcome = run_blocking(config, |_| {});
        assert!(matches!(outcome, LoginOutcome::TimedOut), "{outcome:?}");
    }

    #[test]
    fn worker_can_be_cancelled() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("profile")).unwrap();
        write(
            &root.join("profiles.ini"),
            "[Profile0]\nPath=profile\nIsRelative=1\nDefault=1\n",
        );
        let validator = Arc::new(FixedValidator::new(SessionValidation::Expired));
        let store = Arc::new(MemoryStore::new(false));
        let mut config = login_config(root, validator, store);
        config.timeout = Duration::from_secs(5);
        let handle = start(config);
        thread::sleep(Duration::from_millis(60));
        handle.cancel();
        // `try_recv` does not block, so poll the channel directly via the public handle.
        let mut outcome = None;
        for _ in 0..100 {
            match handle.try_recv() {
                Some(LoginEvent::Done(done)) => {
                    outcome = Some(done);
                    break;
                }
                Some(LoginEvent::Phase(_)) => {}
                None => thread::sleep(Duration::from_millis(20)),
            }
        }
        let outcome = outcome.expect("worker should finish after cancellation");
        assert!(matches!(outcome, LoginOutcome::Cancelled), "{outcome:?}");
    }

    #[cfg(unix)]
    fn executable_script(path: &Path, body: &str) {
        use std::os::unix::fs::PermissionsExt;
        let mut file = fs::File::create(path).unwrap();
        file.write_all(body.as_bytes()).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn launcher_prefers_zen_browser_over_the_zen_compiler() {
        let dir = TempDir::new().unwrap();
        executable_script(&dir.path().join("zen"), "#!/bin/sh\nexit 0\n");
        executable_script(&dir.path().join("zen-browser"), "#!/bin/sh\nexit 0\n");
        let command = find_browser_with(Some(dir.path().as_os_str()), None).unwrap();
        assert_eq!(command.kind, BrowserKind::Zen);
        assert_eq!(command.program.file_name().unwrap(), "zen-browser");
    }

    #[test]
    #[ignore = "reads the live Zen profile; run manually with --ignored --nocapture"]
    fn live_zen_profile_is_discoverable() {
        let profile = discover_profile(None, None).expect("active Zen profile");
        assert!(
            profile.has_cookies_db(),
            "missing cookies.sqlite in {}",
            profile.dir.display()
        );
        let candidate = read_session_cookies(&profile, crate::SystemClock.now())
            .expect("read the live cookie database");
        match candidate {
            Some(candidate) => {
                println!(
                    "profile={} cookies={:?} expires_at={:?}",
                    profile.display_name(),
                    candidate.names,
                    candidate.expires_at
                );
                assert!(
                    candidate
                        .names
                        .iter()
                        .any(|name| name == "session" || name.starts_with("session-"))
                );
            }
            None => println!(
                "profile={} has no Wealthy Exile session cookie (skipped)",
                profile.display_name()
            ),
        }
    }

    #[cfg(unix)]
    #[test]
    fn launcher_passes_new_tab_and_url() {
        let dir = TempDir::new().unwrap();
        let script = dir.path().join("fake-zen");
        executable_script(
            &script,
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$(dirname \"$0\")/args.txt\"\n",
        );
        open_tab_with("https://wealthyexile.com/stash", Some(&script)).unwrap();
        let args_path = dir.path().join("args.txt");
        for _ in 0..100 {
            if args_path.is_file() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let args = fs::read_to_string(&args_path).unwrap();
        let lines: Vec<&str> = args.lines().collect();
        assert_eq!(lines, vec!["--new-tab", "https://wealthyexile.com/stash"]);
    }
}
