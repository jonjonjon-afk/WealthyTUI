#!/usr/bin/env python3
"""M5 fault evidence: seed a good snapshot, run one injected fault, capture the error + data."""

from __future__ import annotations

import subprocess
import sys
import time

OUT = sys.argv[1] if len(sys.argv) > 1 else "docs/evidence"
BINARY = sys.argv[2] if len(sys.argv) > 2 else "./target/debug/wealthytui"
CASES = [
    ("auth", "Path of Exile login required"),
    ("ratelimit", "Rate limited"),
    ("timeout", "Sync timed out"),
    ("malformed", "Could not read stash data"),
    ("empty", "Empty stash returned"),
    ("partial", "tabs synced"),
]


def tmux(*args: str) -> str:
    return subprocess.check_output(["tmux", *args], text=True)


def capture(session: str) -> list[str]:
    return tmux("capture-pane", "-p", "-t", session).splitlines()


def main() -> int:
    for kind, expected in CASES:
        session = f"stash-fault-{kind}"
        database = f"target/e2e/fault-{kind}.sqlite3"
        subprocess.run(
            [BINARY, "--no-icons", "--source", "mock", "--db", database, "--dump"],
            check=True,
            stdout=subprocess.DEVNULL,
        )
        subprocess.run(["tmux", "kill-session", "-t", session], stderr=subprocess.DEVNULL, check=False)
        subprocess.run(
            [
                "tmux",
                "new-session",
                "-d",
                "-s",
                session,
                "-x",
                "110",
                "-y",
                "100",
                f"exec {BINARY} --no-icons --source mock --db {database} --inject-fault {kind} --mock-sync-delay 0.2",
            ],
            check=True,
        )
        tmux("set-option", "-t", session, "status", "off")
        deadline = time.monotonic() + 10
        lines: list[str] = []
        while time.monotonic() < deadline:
            lines = capture(session)
            if any(expected in line for line in lines):
                break
            time.sleep(0.2)
        path = f"{OUT}/M5-fault-{kind}.txt"
        with open(path, "w", encoding="utf-8") as handle:
            handle.write("\n".join(lines) + "\n")
        assert any(expected in line for line in lines), f"{kind}: missing {expected!r}"
        assert any("Divine Orb" in line for line in lines), f"{kind}: last good data missing"
        print(f"M5 fault {kind}: ok -> {path}")
        subprocess.run(["tmux", "send-keys", "-t", session, "C-c"], check=False)
        time.sleep(0.2)
        subprocess.run(["tmux", "kill-session", "-t", session], stderr=subprocess.DEVNULL, check=False)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
