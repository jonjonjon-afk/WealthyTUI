//! Wealthy Exile login/session helpers.
//!
//! The primary browser login lives in [`crate::zen`]: it opens a tab in the running Zen Browser and
//! reads only the Wealthy Exile `session`/`session-*` cookies from a read-only copy of the active
//! profile database. This module keeps the manual `scripts/we_cookie.py` fallback and the
//! default-browser helper.

use std::path::PathBuf;
use std::process::{Command, Stdio};

pub const LOGIN_URL: &str = "https://wealthyexile.com/stash";
pub const COOKIE_HELPER: &str = "scripts/we_cookie.py";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CookieSaveMode {
    /// `scripts/we_cookie.py --write` (Firefox cookie store).
    Firefox,
    /// `scripts/we_cookie.py --paste` (hidden prompt for any browser).
    Paste,
}

impl CookieSaveMode {
    pub fn flag(self) -> &'static str {
        match self {
            Self::Firefox => "--write",
            Self::Paste => "--paste",
        }
    }
}

/// Open the login page in the user's default browser. Best effort; no output is captured.
pub fn open_login_page() -> bool {
    #[cfg(target_os = "linux")]
    let mut command = {
        let mut command = Command::new("xdg-open");
        command.arg(LOGIN_URL);
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("open");
        command.arg(LOGIN_URL);
        command
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = Command::new("cmd");
        command.args(["/C", "start", "", LOGIN_URL]);
        command
    };
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    return false;

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
    }
}

/// Locate the helper in the working tree, next to the binary, or via the Cargo manifest path.
pub fn cookie_helper_path() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(explicit) = std::env::var("STASH_TUI_COOKIE_HELPER") {
        candidates.push(PathBuf::from(explicit));
    }
    if let Ok(current) = std::env::current_dir() {
        candidates.push(current.join(COOKIE_HELPER));
    }
    if let Ok(executable) = std::env::current_exe()
        && let Some(directory) = executable.parent()
    {
        candidates.push(directory.join(COOKIE_HELPER));
        candidates.push(directory.join("..").join(COOKIE_HELPER));
    }
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(COOKIE_HELPER));
    candidates.into_iter().find(|path| path.is_file())
}

/// Run the helper with inherited stdio. The caller must suspend the TUI first.
pub fn run_cookie_helper(mode: CookieSaveMode) -> std::io::Result<std::process::ExitStatus> {
    let path = cookie_helper_path().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "scripts/we_cookie.py was not found",
        )
    })?;
    Command::new("python3").arg(path).arg(mode.flag()).status()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_login_url_is_https_wealthyexile() {
        assert!(LOGIN_URL.starts_with("https://wealthyexile.com/"));
    }

    #[test]
    fn the_helper_is_found_in_the_repository() {
        assert!(
            cookie_helper_path().is_some(),
            "scripts/we_cookie.py must exist"
        );
    }

    #[test]
    fn modes_map_to_the_documented_flags() {
        assert_eq!(CookieSaveMode::Firefox.flag(), "--write");
        assert_eq!(CookieSaveMode::Paste.flag(), "--paste");
    }
}
