//! Guard against tests accidentally resolving the real user's HOME/XDG paths.
//!
//! `make check` sets `XDG_CONFIG_HOME` and `HOME` to fresh temp directories. Running `cargo test`
//! directly without that isolation fails this test on purpose, so a test can never read the real
//! `~/.config/stash-tui/wealthy-exile.cookie` by resolving the default path.

use std::path::PathBuf;

fn require_temp(name: &str) -> PathBuf {
    let value = std::env::var_os(name)
        .unwrap_or_else(|| panic!("{name} must be set to a temp directory before running tests"));
    let path = PathBuf::from(value);
    let temp = std::env::temp_dir();
    assert!(
        path.starts_with(&temp),
        "{name} is not under the temp directory"
    );
    path
}

#[test]
fn the_test_process_resolves_config_and_home_under_a_temp_dir() {
    if std::env::var_os("STASH_TUI_LIVE_SMOKE").is_some() {
        return;
    }
    let xdg = require_temp("XDG_CONFIG_HOME");
    let data = require_temp("XDG_DATA_HOME");
    let _home = require_temp("HOME");

    let config_dir = xdg.join("stash-tui");
    for path in [
        stash_tui::credentials::default_config_path(),
        stash_tui::credentials::default_cookie_path(),
        stash_tui::oauth::default_token_path(),
    ]
    .into_iter()
    .flatten()
    {
        assert!(
            path.starts_with(&config_dir),
            "{} is not under {}",
            path.display(),
            config_dir.display()
        );
    }
    if let Some(path) = stash_tui::paths::data_dir() {
        assert!(
            path.starts_with(&data),
            "{} is not under XDG_DATA_HOME",
            path.display()
        );
    }
}
