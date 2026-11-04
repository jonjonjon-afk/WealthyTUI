//! End-to-end checks of the real binary's non-interactive path (the M1 gate).

use std::process::Command;

fn binary() -> Command {
    Command::new(env!("CARGO_BIN_EXE_stash-tui"))
}

#[test]
fn dump_prints_a_table_and_exits() {
    let output = binary()
        .args(["--source", "mock", "--dump"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    for expected in [
        "stash-tui dump",
        "synthetic",
        "source=mock",
        "game=poe2",
        "NAME",
        "Divine Orb",
        "Chaos Orb",
        "items across",
    ] {
        assert!(
            stdout.contains(expected),
            "missing {expected:?} in:\n{stdout}"
        );
    }
}

#[test]
fn dump_honours_game_and_league() {
    let output = binary()
        .args([
            "--source", "mock", "--game", "poe1", "--league", "Allflame", "--dump",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("game=poe1"), "{stdout}");
    assert!(stdout.contains("league=Allflame"), "{stdout}");
    assert!(stdout.contains("divine_rate=394.2c"), "{stdout}");
}

#[test]
fn unimplemented_sources_fail_loudly() {
    for source in ["poe1", "live"] {
        let output = binary()
            .args(["--source", source, "--dump"])
            .output()
            .unwrap();
        assert!(
            !output.status.success(),
            "--source {source} must fail in Milestone 1"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("Milestone 6"), "stderr: {stderr}");
        assert!(
            stdout_passthrough(&output).is_empty(),
            "must not print mock data"
        );
    }
}

fn stdout_passthrough(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}
