//! End-to-end checks of the real binary's non-interactive path.
//!
//! Every invocation passes `--db` into a temporary directory so tests never touch the user's data.

use std::process::{Command, Output};

use tempfile::TempDir;

fn run(args: &[&str]) -> (TempDir, Output) {
    let dir = TempDir::new().expect("tempdir");
    let db = dir.path().join("test.sqlite3");
    let output = Command::new(env!("CARGO_BIN_EXE_wealthytui"))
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
        "wealthytui dump",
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
fn oauth_check_without_a_token_prints_no_credential_and_writes_no_db() {
    let dir = TempDir::new().expect("tempdir");
    let db = dir.path().join("must-not-exist.sqlite3");
    let output = Command::new(env!("CARGO_BIN_EXE_wealthytui"))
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
        let output = Command::new(env!("CARGO_BIN_EXE_wealthytui"))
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
fn oauth_login_rejects_an_invalid_contact_before_it_opens_a_browser() {
    let dir = TempDir::new().expect("tempdir");
    let output = Command::new(env!("CARGO_BIN_EXE_wealthytui"))
        .args(["auth", "oauth", "login", "--oauth-contact", "a\nb"])
        .env_remove("GGG_API_CONTACT")
        .env("XDG_CONFIG_HOME", dir.path())
        .env("HOME", dir.path())
        .output()
        .expect("run binary");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("printable line"), "{stderr}");
    assert!(
        !dir.path().join("wealthytui/ggg-oauth.json").exists(),
        "a failed login must not write a token"
    );
    assert!(
        !dir.path().join("wealthytui/oauth-contact").exists(),
        "an invalid contact must not be saved"
    );
}

#[test]
fn poe2_with_the_official_source_routes_to_the_screen_reader() {
    // The official PoE2 stash realm is not available yet, so `--source ggg --game poe2` uses the
    // local screen source. A deliberately wrong window match makes the run fail without touching a
    // real game window, and no database is written.
    let dir = TempDir::new().expect("tempdir");
    let db = dir.path().join("must-not-exist.sqlite3");
    let output = Command::new(env!("CARGO_BIN_EXE_wealthytui"))
        .arg("--db")
        .arg(&db)
        .args([
            "--source",
            "ggg",
            "--game",
            "poe2",
            "--screen-window",
            "definitely-not-a-poe-window",
            "--dump",
        ])
        .env("XDG_CONFIG_HOME", dir.path())
        .env("HOME", dir.path())
        .output()
        .expect("run binary");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("screen is unavailable"), "{stderr}");
    assert!(!stderr.contains("Path of Exile 1 only"), "{stderr}");
    assert!(!db.exists());
}

#[test]
fn the_default_source_is_the_official_api_and_needs_a_login() {
    // No --source: the default is now the official API, so a fresh config has no token.
    let dir = TempDir::new().expect("tempdir");
    let db = dir.path().join("test.sqlite3");
    let output = Command::new(env!("CARGO_BIN_EXE_wealthytui"))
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
        stderr.contains("wealthytui auth oauth login"),
        "the error must point at the OAuth login: {stderr}"
    );
    assert!(!db.exists(), "a failed provider must not create a database");
}

#[test]
fn the_site_sync_flag_is_rejected_for_the_official_source() {
    let dir = TempDir::new().expect("tempdir");
    let output = Command::new(env!("CARGO_BIN_EXE_wealthytui"))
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

#[test]
#[ignore = "needs poe.ninja prices; the merge itself is covered by sync/store unit tests and e2e"]
fn screen_dumps_merge_the_open_tab_into_the_previous_snapshot() {
    let dir = TempDir::new().expect("tempdir");
    let db = dir.path().join("screen.sqlite3");
    let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/screen");
    let currency = format!("{fixtures}/currency.png");
    let essence = format!("{fixtures}/essence.png");

    let first = Command::new(env!("CARGO_BIN_EXE_wealthytui"))
        .args([
            "--source",
            "screen",
            "--game",
            "poe2",
            "--screen-fixture",
            &currency,
            "--dump",
            "--league",
            "Forbidden Rites",
        ])
        .arg("--db")
        .arg(&db)
        .env("XDG_CONFIG_HOME", dir.path())
        .env("XDG_DATA_HOME", dir.path())
        .env("HOME", dir.path())
        .env("WEALTHYTUI_NO_UPDATE_CHECK", "1")
        .output()
        .expect("run binary");
    assert!(
        first.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&first.stderr)
    );
    let first_text = stdout(&first);
    assert!(first_text.contains("items=37"), "{first_text}");
    assert!(first_text.contains("1 tabs"), "{first_text}");

    // The second dump reads a different tab; the earlier Currency items are carried forward and the
    // snapshot contains both tabs.
    let second = Command::new(env!("CARGO_BIN_EXE_wealthytui"))
        .args([
            "--source",
            "screen",
            "--game",
            "poe2",
            "--screen-fixture",
            &essence,
            "--dump",
            "--league",
            "Forbidden Rites",
        ])
        .arg("--db")
        .arg(&db)
        .env("XDG_CONFIG_HOME", dir.path())
        .env("XDG_DATA_HOME", dir.path())
        .env("HOME", dir.path())
        .env("WEALTHYTUI_NO_UPDATE_CHECK", "1")
        .output()
        .expect("run binary");
    assert!(
        second.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&second.stderr)
    );
    let second_text = stdout(&second);
    assert!(second_text.contains("items=119"), "{second_text}");
    assert!(second_text.contains("items across 2 tabs"), "{second_text}");

    let store = wealthytui::store::Store::open(&db).expect("open db");
    let latest = store
        .latest_snapshot(wealthytui::model::Game::Poe2, "Forbidden Rites")
        .expect("latest")
        .expect("snapshot");
    assert!(
        latest.partial,
        "a carried-forward tab makes the snapshot partial"
    );
    let names: Vec<&str> = latest.tabs.iter().map(|tab| tab.name.as_str()).collect();
    assert_eq!(names, ["Currency", "Essence"]);
    assert!(latest.tabs[0].stale, "the unseen Currency tab is stale");
    assert!(!latest.tabs[1].stale, "the just-read Essence tab is fresh");
}

#[test]
fn the_archived_wealthy_exile_source_and_auth_commands_say_so() {
    let dir = TempDir::new().expect("tempdir");
    let db = dir.path().join("must-not-exist.sqlite3");
    let output = Command::new(env!("CARGO_BIN_EXE_wealthytui"))
        .arg("--db")
        .arg(&db)
        .args(["--source", "live", "--league", "Standard", "--dump"])
        .env("XDG_CONFIG_HOME", dir.path())
        .env("HOME", dir.path())
        .output()
        .expect("run binary");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("archived"), "{stderr}");
    assert!(!db.exists());

    for subcommand in [["auth", "check"], ["auth", "login"], ["auth", "logout"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_wealthytui"))
            .args(subcommand)
            .env("XDG_CONFIG_HOME", dir.path())
            .env("HOME", dir.path())
            .output()
            .expect("run binary");
        assert!(!output.status.success(), "{subcommand:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("archived"), "{subcommand:?}: {stderr}");
        assert!(
            stderr.contains("auth oauth login"),
            "{subcommand:?}: {stderr}"
        );
    }
}
