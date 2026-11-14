#!/usr/bin/env python3
"""Drive the running TUI in tmux with real SGR mouse events and save before/after captures.

Used by `make e2e`. Requires tmux and a session already running the app at 110x100.
"""

from __future__ import annotations

import subprocess
import sys
import time

SESSION = sys.argv[1] if len(sys.argv) > 1 else "stash-e2e-m4"
OUT = sys.argv[2] if len(sys.argv) > 2 else "docs/evidence"
PREFIX = "M4-e2e"


def tmux(*args: str) -> str:
    return subprocess.check_output(["tmux", *args], text=True)


def capture() -> list[str]:
    return tmux("capture-pane", "-p", "-t", SESSION).splitlines()


def send(sequence: str) -> None:
    subprocess.run(["tmux", "send-keys", "-l", "-t", SESSION, sequence], check=True)


def click(x: int, y: int) -> None:
    """SGR left click at 0-based terminal coordinates."""
    send(f"\x1b[<0;{x + 1};{y + 1}M")
    time.sleep(0.05)
    send(f"\x1b[<0;{x + 1};{y + 1}m")
    time.sleep(0.35)


def wheel(x: int, y: int, up: bool = False) -> None:
    button = 64 if up else 65
    send(f"\x1b[<{button};{x + 1};{y + 1}M")
    time.sleep(0.05)
    send(f"\x1b[<{button};{x + 1};{y + 1}m")
    time.sleep(0.25)


def move(x: int, y: int) -> None:
    """SGR mouse motion with no button held (Cb = 32 + 3)."""
    send(f"\x1b[<35;{x + 1};{y + 1}M")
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
    print(f"M4 capture: {path}")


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
    save("initial", initial)

    # Click an item row: it selects the row and copies the exact item name to the clipboard.
    row_y, row_line = find_line(initial, "Divine Orb")
    click(row_line.index("Divine Orb") + 2, row_y)
    copied = capture()
    assert any("Copied Divine Orb" in line for line in copied), "copy status missing"
    save("copy", copied)
    print("M4 copy name: ok")

    # Range: click 30D, then 7D. The wealth toggles line contains [7D] by default.
    line_y, line = find_line(initial, "[7D]")
    click(line.index("30D") + 1, line_y)
    after_30d = capture()
    assert "[30D]" in after_30d[initial.index(line)], "30D click did not select 30D"
    save("30d", after_30d)
    print("M4 click 30D: ok")

    y, line = find_line(after_30d, "[30D]")
    click(line.index("7D") + 1, y)
    after_7d = capture()
    assert "[7D]" in after_7d[y], "7D click did not select 7D"
    save("7d", after_7d)
    print("M4 click 7D: ok")

    # Hover the Divination Cards icon: the tooltip reveals the category text that the icon replaced.
    hover_y, hover_line = find_line(after_7d, "▭")
    move(hover_line.index("▭") + 1, hover_y)
    hovered = capture()
    assert any("Divination Cards" in line for line in hovered), "hover tooltip missing"
    save("hover", hovered)
    print("M4 hover tooltip: ok")
    move(0, 0)
    assert not any("Divination Cards" in line for line in capture()), "tooltip did not clear"

    # Header sort: click "Name".
    header_y, header = find_line(after_7d, "Total▼")
    first_row = after_7d[header_y + 2]
    click(header.index("Name") + 2, header_y)
    sorted_lines = capture()
    sorted_header_y, sorted_header = find_line(sorted_lines, "Name▲")
    sorted_first_row = sorted_lines[sorted_header_y + 2]
    assert sorted_first_row != first_row, "header click did not change the row order"
    save("sort", sorted_lines)
    print(f"M4 header sort: ok ({first_row.split()[0]} -> {sorted_first_row.split()[0]})")

    # Tab chip: select the synthetic "Gem Stash".
    chip_y, chip_line = find_line(sorted_lines, "Gem Stash")
    click(chip_line.index("Gem Stash") + 2, chip_y)
    tabbed = capture()
    assert "▸Gem Stash" in tabbed[chip_y], "tab chip did not become selected"
    save("tab", tabbed)
    print("M4 tab chip: ok (▸Gem Stash)")

    # Back to All, resize so the table must scroll, then wheel.
    all_y, all_line = find_line(tabbed, "All")
    click(all_line.index("All") + 1, all_y)
    tmux("resize-window", "-t", SESSION, "-x", "110", "-y", "36")
    time.sleep(0.4)
    before_scroll = capture()
    header_y, header = find_line(before_scroll, "Name")
    first_before = before_scroll[header_y + 2]
    for _ in range(2):
        wheel(header.index("Name") + 2, header_y + 4)
    after_scroll = capture()
    header_y, header = find_line(after_scroll, "Name")
    first_after = after_scroll[header_y + 2]
    assert first_after != first_before, "wheel did not scroll the table"
    save("scroll", after_scroll)
    print(f"M4 wheel scroll: ok ({first_before.split()[0]} -> {first_after.split()[0]})")

    send("\x03")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
