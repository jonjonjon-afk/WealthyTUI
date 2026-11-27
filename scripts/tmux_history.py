#!/usr/bin/env python3
"""Drive the right-click price-history popup with real SGR mouse events.

Used by `make e2e` against a running mock session at 110x100. The mock source uses deterministic
synthetic history, so this never touches the network.
"""

from __future__ import annotations

import subprocess
import sys
import time

SESSION = sys.argv[1] if len(sys.argv) > 1 else "stash-e2e-history"
OUT = sys.argv[2] if len(sys.argv) > 2 else "docs/evidence"
PREFIX = "M25-history"


def tmux(*args: str) -> str:
    return subprocess.check_output(["tmux", *args], text=True)


def capture() -> list[str]:
    return tmux("capture-pane", "-p", "-t", SESSION).splitlines()


def send(sequence: str) -> None:
    subprocess.run(["tmux", "send-keys", "-l", "-t", SESSION, sequence], check=True)


def right_click(x: int, y: int) -> None:
    """SGR right-button press and release at 0-based terminal coordinates."""
    send(f"\x1b[<2;{x + 1};{y + 1}M")
    time.sleep(0.05)
    send(f"\x1b[<2;{x + 1};{y + 1}m")
    time.sleep(0.35)


def left_click(x: int, y: int) -> None:
    send(f"\x1b[<0;{x + 1};{y + 1}M")
    time.sleep(0.05)
    send(f"\x1b[<0;{x + 1};{y + 1}m")
    time.sleep(0.35)


def find_line(lines: list[str], text: str) -> tuple[int, str]:
    for index, line in enumerate(lines):
        if text in line:
            return index, line
    raise AssertionError(f"{text!r} not found in capture")


def save(name: str, lines: list[str]) -> None:
    path = f"{OUT}/{PREFIX}-{name}.txt"
    with open(path, "w", encoding="utf-8") as handle:
        handle.write("\n".join(lines) + "\n")
    print(f"M25 capture: {path}")


def wait_for(text: str, timeout: float = 8.0) -> list[str]:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        lines = capture()
        if any(text in line for line in lines):
            return lines
        time.sleep(0.2)
    raise AssertionError(f"timed out waiting for {text!r}")


def main() -> int:
    initial = wait_for("Wealth")
    row_y, row_line = find_line(initial, "Divine Orb")
    right_click(row_line.index("Divine Orb") + 2, row_y)

    loaded = wait_for("Price history")
    loaded = wait_for("Volume / hour")
    assert any("Divine Orb" in line for line in loaded), "popup lost the item name"
    assert any("1 Divine Orb" in line for line in loaded), "exchange summary missing"
    assert any("[Close]" in line for line in loaded), "close button missing"
    save("currency", loaded)
    print("M25 right-click currency history: ok")

    # Clicking outside the popup closes it and leaves the table visible.
    left_click(0, 0)
    closed = capture()
    assert not any("Price history" in line for line in closed), "outside click did not close"
    save("closed", closed)
    print("M25 outside click closes: ok")

    # Reopen, shrink to the user's portrait terminal, and prove the popup still fits.
    row_y, row_line = find_line(closed, "Divine Orb")
    right_click(row_line.index("Divine Orb") + 2, row_y)
    wait_for("Volume / hour")
    tmux("resize-window", "-t", SESSION, "-x", "53", "-y", "116")
    time.sleep(0.5)
    narrow = wait_for("Price history")
    assert any("Volume / hour" in line for line in narrow), "narrow popup lost its summary"
    assert any("[Close]" in line for line in narrow), "narrow popup lost its close button"
    save("53x116", narrow)
    print("M25 narrow popup: ok")

    send("q")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
