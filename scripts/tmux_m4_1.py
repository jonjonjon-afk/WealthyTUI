#!/usr/bin/env python3
"""M4.1 tmux evidence: checkbox, search, filters, snapshot drill-in, before/after + diffs."""

from __future__ import annotations

import difflib
import subprocess
import sys
import time

SESSION = sys.argv[1] if len(sys.argv) > 1 else "stash-e2e-m41"
OUT = sys.argv[2] if len(sys.argv) > 2 else "docs/evidence"
PREFIX = "M4.1-e2e"


def tmux(*args: str) -> str:
    return subprocess.check_output(["tmux", *args], text=True)


def capture() -> list[str]:
    return tmux("capture-pane", "-p", "-t", SESSION).splitlines()


def send(sequence: str) -> None:
    subprocess.run(["tmux", "send-keys", "-l", "-t", SESSION, sequence], check=True)


def key(name: str) -> None:
    subprocess.run(["tmux", "send-keys", "-t", SESSION, name], check=True)


def click(x: int, y: int) -> None:
    send(f"\x1b[<0;{x + 1};{y + 1}M")
    time.sleep(0.05)
    send(f"\x1b[<0;{x + 1};{y + 1}m")
    time.sleep(0.35)


def find_line(lines: list[str], text: str) -> tuple[int, str]:
    for index, line in enumerate(lines):
        if text in line:
            return index, line
    raise AssertionError(f"{text!r} not found")


def save_pair(name: str, before: list[str], after: list[str]) -> None:
    before_path = f"{OUT}/{PREFIX}-{name}.before.txt"
    after_path = f"{OUT}/{PREFIX}-{name}.after.txt"
    diff_path = f"{OUT}/{PREFIX}-{name}.diff"
    with open(before_path, "w", encoding="utf-8") as handle:
        handle.write("\n".join(before) + "\n")
    with open(after_path, "w", encoding="utf-8") as handle:
        handle.write("\n".join(after) + "\n")
    diff = list(
        difflib.unified_diff(
            before,
            after,
            fromfile=f"{name}.before",
            tofile=f"{name}.after",
            lineterm="",
        )
    )
    with open(diff_path, "w", encoding="utf-8") as handle:
        handle.write("\n".join(diff) + "\n")
    print(f"M4.1 {name}: {len(diff)} diff lines -> {diff_path}")


def wait_for(text: str) -> list[str]:
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline:
        lines = capture()
        if any(text in line for line in lines):
            return lines
        time.sleep(0.2)
    raise AssertionError(f"timed out waiting for {text!r}")


def main() -> int:
    initial = wait_for("Wealth")

    # 1. Checkbox toggle.
    header_y, header = find_line(initial, "Name")
    click(2, header_y + 2)
    after = capture()
    assert any("[ ]" in line for line in after), "checkbox did not toggle"
    save_pair("checkbox", initial, after)
    # Toggle it back so the search capture is clean.
    click(2, header_y + 2)

    # 2. Search typing.
    before = capture()
    _, search_line = find_line(before, "Search…")
    search_y = before.index(search_line)
    click(search_line.index("Search") + 2, search_y)
    send("divine")
    time.sleep(0.5)
    after = capture()
    assert any("Divine Orb" in line for line in after), "search did not filter"
    save_pair("search", before, after)
    # Clear the search for the filters scenario.
    for _ in range(6):
        key("BackSpace")
    key("Escape")
    time.sleep(0.3)

    # 3. Filters open/close.
    before = capture()
    _, filters_line = find_line(before, "[Filters]")
    click(filters_line.index("[Filters]") + 2, before.index(filters_line))
    time.sleep(0.4)
    opened = capture()
    assert any("Min total (chaos)" in line for line in opened), "filters popup did not open"
    save_pair("filters-open", before, opened)
    _, close_line = find_line(opened, "[Close]")
    click(close_line.index("[Close]") + 2, opened.index(close_line))
    time.sleep(0.4)
    closed = capture()
    assert not any("Min total (chaos)" in line for line in closed), "filters popup did not close"
    save_pair("filters-close", opened, closed)

    # 4. Snapshot drill-in from SQLite and back to live.
    before = capture()
    _, view_line = find_line(before, "Snapshots")
    click(view_line.index("Snapshots") + 2, before.index(view_line))
    time.sleep(0.4)
    listing = capture()
    header_y, _ = find_line(listing, "TIME (UTC)")
    click(10, header_y + 8)
    time.sleep(0.6)
    drilled = capture()
    assert any("VIEWING SNAPSHOT" in line for line in drilled), "snapshot did not open"
    assert any("[Sync disabled]" in line for line in drilled), "sync should be disabled"
    save_pair("snapshot-drill", before, drilled)
    _, back_line = find_line(drilled, "[◀ Live]")
    click(back_line.index("[◀ Live]") + 2, drilled.index(back_line))
    time.sleep(0.5)
    back = capture()
    assert not any("VIEWING SNAPSHOT" in line for line in back), "did not return to live"
    assert any("[⟳ Sync]" in line for line in back), "sync should be enabled again"
    save_pair("snapshot-back", drilled, back)

    send("\x03")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
