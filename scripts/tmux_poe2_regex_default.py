#!/usr/bin/env python3
"""Capture the three PoE 2 regex pages at the user's 116x50 terminal size.

Used by `make e2e` against the synthetic tablet/waystone catalogs (no network). The captures
prove the M68 grouped layout, box-first fields and two-column filter grids at the primary size.
"""

from __future__ import annotations

import subprocess
import sys
import time

SESSION = sys.argv[1] if len(sys.argv) > 1 else "stash-e2e-poe2-default"
OUT = sys.argv[2] if len(sys.argv) > 2 else "docs/evidence"
PREFIX = "M68-default-116x50"


def tmux(*args: str) -> str:
    return subprocess.check_output(["tmux", *args], text=True)


def capture() -> list[str]:
    return tmux("capture-pane", "-p", "-t", SESSION).splitlines()


def send(sequence: str) -> None:
    subprocess.run(["tmux", "send-keys", "-l", "-t", SESSION, sequence], check=True)


def press(key: str) -> None:
    subprocess.run(["tmux", "send-keys", "-t", SESSION, key], check=True)
    time.sleep(0.25)


def click(x: int, y: int) -> None:
    send(f"\x1b[<0;{x + 1};{y + 1}M")
    time.sleep(0.05)
    send(f"\x1b[<0;{x + 1};{y + 1}m")
    time.sleep(0.4)


def find_line(lines: list[str], text: str) -> tuple[int, str]:
    for index, line in enumerate(lines):
        if text in line:
            return index, line
    raise AssertionError(f"{text!r} not found in capture:\n" + "\n".join(lines))


def wait_for(text: str, timeout: float = 10.0) -> list[str]:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        lines = capture()
        if any(text in line for line in lines):
            return lines
        time.sleep(0.2)
    raise AssertionError(f"timed out waiting for {text!r}")


def save(name: str, lines: list[str]) -> None:
    path = f"{OUT}/{PREFIX}-{name}.txt"
    with open(path, "w", encoding="utf-8") as handle:
        handle.write("\n".join(lines) + "\n")
    print(f"M68 capture: {path}")


def main() -> int:
    initial = wait_for("Wealth")
    assert any("[Regex]" in line for line in initial), "Regex button missing"
    y, line = find_line(initial, "[Regex]")
    click(line.index("[Regex]") + 2, y)

    opened = wait_for("Tablet filters")
    joined = "\n".join(opened)
    for label in ("Rarity", "Type", "Uses", "Match", "Modifiers"):
        assert label in joined, f"tablet group {label!r} missing"
    save("tablets", opened)
    print("M68 tablets: ok")

    y, line = find_line(opened, "Waystones")
    click(line.index("Waystones") + 1, y)
    waystone = wait_for("Waystone filters")
    joined = "\n".join(waystone)
    for label in ("Rarity", "State", "Tier", "Revives", "Yield", "Mods", "Match"):
        assert label in joined, f"waystone group {label!r} missing"
    save("waystones", waystone)
    print("M68 waystones: ok")

    y, line = find_line(waystone, "Vendor")
    click(line.index("Vendor") + 1, y)
    vendor = wait_for("Vendor groups")
    joined = "\n".join(vendor)
    for label in ("Group", "Within", "Levels", "Conditions"):
        assert label in joined, f"vendor group {label!r} missing"
    save("vendor", vendor)
    print("M68 vendor: ok")

    press("Escape")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except AssertionError as error:
        print(f"M68 e2e failed: {error}", file=sys.stderr)
        raise SystemExit(1)
