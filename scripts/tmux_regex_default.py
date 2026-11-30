#!/usr/bin/env python3
"""Capture the PoE 1 map regex page at the 116x50 default terminal size.

Used by `make e2e` against the synthetic map catalog (no network, no poe.re data).
Saves the capture under `docs/evidence/`.
"""

from __future__ import annotations

import subprocess
import sys
import time

SESSION = sys.argv[1] if len(sys.argv) > 1 else "stash-e2e-poe1-default"
OUT = sys.argv[2] if len(sys.argv) > 2 else "docs/evidence"
PREFIX = "M67-default-116x50"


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
    print(f"M67 capture: {path}")


def main() -> int:
    initial = wait_for("Wealth")
    assert any("[Regex]" in line for line in initial), "PoE1 Regex button missing"
    y, line = find_line(initial, "[Regex]")
    click(line.index("[Regex]") + 2, y)

    # PoE 1 opens on Vendor; switch to the map page.
    opened = wait_for("Map mods")
    y, line = find_line(opened, "Map mods")
    click(line.index("Map mods") + 1, y)

    maps = wait_for("Map filters")
    joined = "\n".join(maps)
    assert "Yield" in joined and "Quality" in joined, "map filter groups missing"
    assert "State" in joined and "Types" in joined, "map toggle groups missing"
    assert "I want these" in joined, "map columns missing"
    save("map-open", maps)

    # Toggle a field and a state control, then capture the interactive layout.
    y, line = find_line(maps, "Item quality")
    click(line.index("Item quality") + 2, y)
    y, line = find_line(capture(), "Rarity include")
    click(line.index("Rarity include") + 1, y)
    selected = capture()
    save("map-selected", selected)

    press("Escape")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
