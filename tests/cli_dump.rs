//! End-to-end checks of the real binary's non-interactive path.
//!
//! Every invocation passes `--db` into a temporary directory so tests never touch the user's data.

use std::process::{Command, Output};

use tempfile::TempDir;

fn run(args: &[&str]) -> (TempDir, Output) {
    let dir = TempDir::new().expect("tempdir");
    let db = dir.path().join("test.sqlite3");
    let output = Command::new(env!("CARGO_BIN_EXE_stash-tui"))
        .arg("--db")
        .arg(&db)
        .args(args)
        .output()
        .expect("run binary");
    (dir, output)
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn dump_prints_a_table_and_exits() {
    let (_dir, output) = run(&["--source", "mock", "--dump"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = stdout(&output);
    for expected in [
        "stash-tui dump",
        "synthetic",
        "source=mock",
        "game=poe1",
        "database:",
        "snapshot: id=",
        "NAME",
        "Divine Orb",
        "Chaos Orb",
        "items across",
        "ranges:",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in:\n{text}");
    }
}

#[test]
fn dump_honours_game_league_and_the_divine_rate_override() {
    let (_dir, output) = run(&[
        "--source",
        "mock",
        "--game",
        "poe1",
        "--league",
        "Standard",
        "--mock-divine-rate",
        "394",
        "--dump",
    ]);
    assert!(output.status.success());
    let text = stdout(&output);
    assert!(text.contains("game=poe1"), "{text}");
    assert!(text.contains("league=Standard"), "{text}");
    assert!(text.contains("divine_rate=394c"), "{text}");
    assert!(
        text.contains("394c"),
        "divine unit should display in chaos at exactly one divine"
    );
}

#[test]
fn demo_history_produces_ranges_and_snapshots() {
    let (dir, output) = run(&["--source", "mock", "--demo-history", "1d", "--dump"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = stdout(&output);
    assert!(text.contains("Lifetime"), "{text}");
    assert!(
        text.contains("49 snapshots"),
        "1d at 30-minute steps: {text}"
    );
    assert!(dir.path().join("test.sqlite3").exists());
}

#[test]
fn auth_check_without_credentials_prints_no_credential_and_writes_no_db() {
    let dir = TempDir::new().expect("tempdir");
    let db = dir.path().join("must-not-exist.sqlite3");
    let output = Command::new(env!("CARGO_BIN_EXE_stash-tui"))
        .arg("--db")
        .arg(&db)
        .args(["auth", "check"])
        .env_remove("WEALTHY_EXILE_COOKIE_HEADER")
        .env_remove("WEALTHY_EXILE_COOKIE")
        .env_remove("WEALTHY_EXILE_TOKEN")
        .env("XDG_CONFIG_HOME", dir.path())
        .env("HOME", dir.path())
        .output()
        .expect("run binary");
    assert!(!output.status.success(), "NO_CREDENTIAL is a failure exit");
    assert_eq!(stdout(&output), "NO_CREDENTIAL\n");
    assert!(
        output.stderr.is_empty(),
        "auth check must not print secrets or errors: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!db.exists(), "auth check must not create a database");
}

#[test]
fn auth_logout_removes_the_saved_file_and_reports_environment_credentials() {
    let dir = TempDir::new().expect("tempdir");
    let config = dir.path().join("stash-tui");
    std::fs::create_dir_all(&config).expect("config dir");
    let cookie = config.join("wealthy-exile.cookie");
    std::fs::write(&cookie, "session-Allflame-1=fake\n").expect("cookie file");

    let output = Command::new(env!("CARGO_BIN_EXE_stash-tui"))
        .args(["auth", "logout"])
        .env("XDG_CONFIG_HOME", dir.path())
        .env("HOME", dir.path())
        .env("WEALTHY_EXILE_COOKIE", "super-secret")
        .env_remove("WEALTHY_EXILE_COOKIE_HEADER")
        .env_remove("WEALTHY_EXILE_TOKEN")
        .output()
        .expect("run binary");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = stdout(&output);
    assert!(text.contains("removed"), "{text}");
    assert!(
        text.contains("environment credentials are still set"),
        "{text}"
    );
    assert!(
        !text.contains("super-secret"),
        "the value must not leak: {text}"
    );
    assert!(!cookie.exists());

    let output = Command::new(env!("CARGO_BIN_EXE_stash-tui"))
        .args(["auth", "logout"])
        .env("XDG_CONFIG_HOME", dir.path())
        .env("HOME", dir.path())
        .env("WEALTHY_EXILE_COOKIE", "super-secret")
        .env_remove("WEALTHY_EXILE_COOKIE_HEADER")
        .env_remove("WEALTHY_EXILE_TOKEN")
        .output()
        .expect("run binary");
    assert!(output.status.success());
    let text = stdout(&output);
    assert!(text.contains("NO_SAVED_SESSION"), "{text}");
    assert!(
        text.contains("environment credentials are still set"),
        "{text}"
    );
}

#[test]
fn oauth_check_without_a_token_prints_no_credential_and_writes_no_db() {
    let dir = TempDir::new().expect("tempdir");
    let db = dir.path().join("must-not-exist.sqlite3");
    let output = Command::new(env!("CARGO_BIN_EXE_stash-tui"))
        .arg("--db")
        .arg(&db)
        .args(["auth", "oauth", "check"])
        .env_remove("GGG_API_CONTACT")
        .env("XDG_CONFIG_HOME", dir.path())
        .env("HOME", dir.path())
        .output()
        .expect("run binary");
    assert!(!output.status.success(), "NO_CREDENTIAL is a failure exit");
    assert_eq!(stdout(&output), "NO_CREDENTIAL\n");
    assert!(output.stderr.is_empty(), "no secrets or errors expected");
    assert!(!db.exists(), "auth oauth check must not create a database");
}

#[test]
fn oauth_logout_without_a_token_is_idempotent() {
    let dir = TempDir::new().expect("tempdir");
    for _ in 0..2 {
        let output = Command::new(env!("CARGO_BIN_EXE_stash-tui"))
            .args(["auth", "oauth", "logout"])
            .env("XDG_CONFIG_HOME", dir.path())
            .env("HOME", dir.path())
            .output()
            .expect("run binary");
        assert!(output.status.success());
        assert_eq!(stdout(&output), "NO_SAVED_TOKEN\n");
    }
}

#[test]
fn oauth_login_requires_a_contact_before_it_opens_a_browser() {
    let dir = TempDir::new().expect("tempdir");
    let output = Command::new(env!("CARGO_BIN_EXE_stash-tui"))
        .args(["auth", "oauth", "login"])
        .env_remove("GGG_API_CONTACT")
        .env("XDG_CONFIG_HOME", dir.path())
        .env("HOME", dir.path())
        .output()
        .expect("run binary");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("contact is required"), "{stderr}");
    assert!(
        !dir.path().join("stash-tui/ggg-oauth.json").exists(),
        "a failed login must not write a token"
    );
}

#[test]
fn the_ggg_source_is_poe1_only() {
    let dir = TempDir::new().expect("tempdir");
    let db = dir.path().join("must-not-exist.sqlite3");
    let output = Command::new(env!("CARGO_BIN_EXE_stash-tui"))
        .arg("--db")
        .arg(&db)
        .args(["--source", "ggg", "--game", "poe2", "--dump"])
        .env("XDG_CONFIG_HOME", dir.path())
        .env("HOME", dir.path())
        .output()
        .expect("run binary");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Path of Exile 1 only"), "{stderr}");
    assert!(!db.exists());
}

#[test]
fn the_live_source_fails_loudly_and_without_writing_data() {
    let dir = TempDir::new().expect("tempdir");
    let db = dir.path().join("test.sqlite3");
    let output = Command::new(env!("CARGO_BIN_EXE_stash-tui"))
        .arg("--db")
        .arg(&db)
        .args(["--source", "live", "--game", "poe2", "--dump"])
        .env_remove("WEALTHY_EXILE_COOKIE_HEADER")
        .env_remove("WEALTHY_EXILE_COOKIE")
        .env_remove("WEALTHY_EXILE_TOKEN")
        .env("XDG_CONFIG_HOME", dir.path())
        .env("HOME", dir.path())
        .output()
        .expect("run binary");
    assert!(
        !output.status.success(),
        "--source live must fail without credentials"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("PoE2"), "stderr: {stderr}");
    assert!(stdout(&output).is_empty(), "must not print mock data");
    assert!(!db.exists(), "a failed provider must not create a database");
}

#[test]
fn the_default_source_is_the_official_api_and_needs_a_login() {
    // No --source: the default is now the official API, so a fresh config has no token.
    let dir = TempDir::new().expect("tempdir");
    let db = dir.path().join("test.sqlite3");
    let output = Command::new(env!("CARGO_BIN_EXE_stash-tui"))
        .arg("--db")
        .arg(&db)
        .arg("--league")
        .arg("Standard")
        .arg("--dump")
        .env_remove("GGG_API_CONTACT")
        .env("XDG_CONFIG_HOME", dir.path())
        .env("HOME", dir.path())
        .output()
        .expect("run binary");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("stash-tui auth oauth login"),
        "the error must point at the OAuth login: {stderr}"
    );
    assert!(!db.exists(), "a failed provider must not create a database");
}

#[test]
fn the_site_sync_flag_is_rejected_for_the_official_source() {
    let dir = TempDir::new().expect("tempdir");
    let output = Command::new(env!("CARGO_BIN_EXE_stash-tui"))
        .args([
            "--db",
            "/tmp/should-not-exist.sqlite3",
            "--no-site-sync",
            "--dump",
        ])
        .env("XDG_CONFIG_HOME", dir.path())
        .env("HOME", dir.path())
        .output()
        .expect("run binary");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("--no-site-sync"), "{stderr}");
}

#[test]
fn demo_history_is_rejected_for_real_sources() {
    let (_dir, output) = run(&["--source", "ggg", "--demo-history", "30d", "--dump"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--demo-history only works with --source mock"),
        "{stderr}"
    );
}
