//! Data isolation: mock/demo data must never share a database with real data.
//!
//! These tests drive the real binary with a private `XDG_DATA_HOME`, so they exercise the actual
//! source-derived path logic without touching the user's data directory.

use std::process::Command;

#[cfg(target_os = "linux")]
use std::process::Output;
use tempfile::TempDir;
use wealthytui::Game;
use wealthytui::store::Store;

fn binary() -> Command {
    Command::new(env!("CARGO_BIN_EXE_wealthytui"))
}

#[cfg(target_os = "linux")]
fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[cfg(target_os = "linux")]
#[test]
fn a_mock_run_does_not_touch_the_live_or_poe1_database() {
    let data = TempDir::new().expect("tempdir");
    // A demo run, not just a plain dump: this is the path that writes the most mock data.
    let output = binary()
        .env("XDG_DATA_HOME", data.path())
        .args(["--source", "mock", "--demo-history", "1d", "--dump"])
        .output()
        .expect("run binary");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let base = data.path().join("wealthytui");
    assert!(base.join("mock.sqlite3").exists(), "mock db should exist");
    assert!(
        !base.join("live.sqlite3").exists(),
        "mock run touched the live db"
    );
    assert!(
        !base.join("poe1.sqlite3").exists(),
        "mock run touched the poe1 db"
    );

    let text = stdout(&output);
    assert!(text.contains("mock.sqlite3"), "{text}");
    assert!(!text.contains("live.sqlite3"), "{text}");
}

#[cfg(target_os = "linux")]
#[test]
fn a_failed_live_run_creates_no_database_at_all() {
    let data = TempDir::new().expect("tempdir");
    let output = binary()
        .env("XDG_DATA_HOME", data.path())
        .env("XDG_CONFIG_HOME", data.path())
        .env("HOME", data.path())
        .env_remove("WEALTHY_EXILE_COOKIE_HEADER")
        .env_remove("WEALTHY_EXILE_COOKIE")
        .env_remove("WEALTHY_EXILE_TOKEN")
        .args(["--source", "live", "--dump"])
        .output()
        .expect("run binary");
    assert!(!output.status.success());

    let base = data.path().join("wealthytui");
    for name in ["live.sqlite3", "mock.sqlite3", "poe1.sqlite3"] {
        assert!(
            !base.join(name).exists(),
            "{name} was created by a failed run"
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_db_override_is_used_instead_of_the_source_path() {
    let data = TempDir::new().expect("tempdir");
    let db = data.path().join("custom.sqlite3");
    let output = binary()
        .env("XDG_DATA_HOME", data.path())
        .args(["--source", "mock", "--db"])
        .arg(&db)
        .arg("--dump")
        .output()
        .expect("run binary");
    assert!(output.status.success());
    assert!(db.exists(), "override database should exist");
    assert!(!data.path().join("wealthytui/mock.sqlite3").exists());
    assert!(stdout(&output).contains("custom.sqlite3"));
}

#[test]
fn a_dump_persists_a_readable_snapshot_in_the_source_database() {
    let data = TempDir::new().expect("tempdir");
    let db = data.path().join("snapshot.sqlite3");
    let output = binary()
        .arg("--db")
        .arg(&db)
        .args(["--source", "mock", "--game", "poe2", "--dump"])
        .output()
        .expect("run binary");
    assert!(output.status.success());

    let store = Store::open(&db).expect("open written database");
    let points = store.points(Game::Poe2, "Forbidden Rites").expect("points");
    assert_eq!(points.len(), 1, "a dump writes one snapshot");
    assert!(points[0].total_chaos > 0.0);

    let snapshot = store
        .load_snapshot(points[0].id)
        .expect("load")
        .expect("snapshot row");
    assert_eq!(snapshot.game, Game::Poe2);
    assert!(!snapshot.items.is_empty(), "per-item rows must be stored");
    assert!(snapshot.divine_rate_chaos > 0.0);
}
