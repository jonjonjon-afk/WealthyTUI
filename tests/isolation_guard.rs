//! Guard against tests accidentally resolving the real user's HOME/XDG paths.
//!
//! `make check` sets `XDG_CONFIG_HOME` and `HOME` to fresh temp directories. Running `cargo test`
//! directly without that isolation fails this test on purpose, so a test can never read the real
//! `~/.config/wealthytui/wealthy-exile.cookie` by resolving the default path.

use std::path::PathBuf;

fn require_temp(name: &str) -> PathBuf {
    let value = std::env::var_os(name)
        .unwrap_or_else(|| panic!("{name} must be set to a temp directory before running tests"));
    let path = PathBuf::from(value);
    // Windows may report the temp directory with a short (8.3) name in one API and a long name in
    // another; canonicalise both sides so the comparison is about the same directory.
    let temp = std::fs::canonicalize(std::env::temp_dir()).unwrap_or_else(|_| std::env::temp_dir());
    let comparable = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
    assert!(
        comparable.starts_with(&temp),
        "{name} is not under the temp directory"
    );
    path
}

#[test]
fn the_test_process_resolves_config_and_home_under_a_temp_dir() {
    if std::env::var_os("WEALTHYTUI_LIVE_SMOKE").is_some() {
        return;
    }
    let xdg = require_temp("XDG_CONFIG_HOME");
    let data = require_temp("XDG_DATA_HOME");
    let _home = require_temp("HOME");

    // `directories` resolves config/data from XDG on Linux, but from OS folders on Windows and
    // macOS (known folders / Application Support), which environment variables cannot redirect.
    // The env precondition above is still enforced everywhere; the path assertions are
    // Linux-specific.
    #[cfg(target_os = "linux")]
    {
        let config_dir = xdg.join("wealthytui");
        for path in [wealthytui::oauth::default_token_path()]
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
        if let Some(path) = wealthytui::paths::data_dir() {
            assert!(
                path.starts_with(&data),
                "{} is not under XDG_DATA_HOME",
                path.display()
            );
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (&xdg, &data);
}
