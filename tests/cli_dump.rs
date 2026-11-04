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
        "game=poe2",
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
        "Allflame",
        "--mock-divine-rate",
        "394",
        "--dump",
    ]);
    assert!(output.status.success());
    let text = stdout(&output);
    assert!(text.contains("game=poe1"), "{text}");
    assert!(text.contains("league=Allflame"), "{text}");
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
fn the_live_source_fails_loudly_and_without_writing_data() {
    let (dir, output) = run(&["--source", "live", "--dump"]);
    assert!(
        !output.status.success(),
        "--source live must fail in Milestone 3"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Milestone 6"), "stderr: {stderr}");
    assert!(stdout(&output).is_empty(), "must not print mock data");
    assert!(
        !dir.path().join("test.sqlite3").exists(),
        "a failed provider must not create a database"
    );
}

#[test]
fn the_poe1_fixture_works_offline() {
    let (_dir, output) = run(&["--source", "poe1", "--game", "poe1", "--dump"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = stdout(&output);
    assert!(text.contains("source=poe1"), "{text}");
    assert!(text.contains("divine_rate=394c"), "{text}");
    assert!(text.contains("Thunderstorm - 20/0"), "{text}");
    assert!(text.contains("Harvest Scarab of Doubling"), "{text}");
}

#[test]
fn demo_history_is_rejected_for_real_sources() {
    let (_dir, output) = run(&["--source", "live", "--demo-history", "30d", "--dump"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--demo-history only works with --source mock"),
        "{stderr}"
    );
}
