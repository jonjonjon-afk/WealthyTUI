#!/usr/bin/env python3
"""Drive the PoE 1 Vendor/Gems/Map-mod regex pages in a running tmux session.

Used by `make e2e` against hand-written synthetic catalogs (no network, no poe.re data).
Saves captures under `docs/evidence/`.
"""

from __future__ import annotations

import subprocess
import sys
import time

SESSION = sys.argv[1] if len(sys.argv) > 1 else "stash-e2e-poe1"
OUT = sys.argv[2] if len(sys.argv) > 2 else "docs/evidence"
PREFIX = "M43-poe1-regex"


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


def save(name: str, lines: list[str]) -> None:
    path = f"{OUT}/{PREFIX}-{name}.txt"
    with open(path, "w", encoding="utf-8") as handle:
        handle.write("\n".join(lines) + "\n")
    print(f"M43 capture: {path}")


def wait_for(text: str, timeout: float = 10.0) -> list[str]:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        lines = capture()
        if any(text in line for line in lines):
            return lines
        time.sleep(0.2)
    raise AssertionError(f"timed out waiting for {text!r}")


def click_tab(lines: list[str], label: str) -> None:
    y, line = find_line(lines, label)
    click(line.index(label) + 1, y)


def main() -> int:
    initial = wait_for("Wealth")
    assert any("[Regex]" in line for line in initial), "PoE1 Regex button missing"
    click_tab(initial, "[Regex]")

    vendor = wait_for("3-link colours")
    assert any("Vendor" in line for line in vendor), "vendor page missing"
    assert any("Choose at least one vendor condition" in line for line in vendor)
    save("vendor-open", vendor)

    y, line = find_line(vendor, "r-r-r")
    click(line.index("r-r-r") + 1, y)
    y, line = find_line(capture(), "Any 6 sockets")
    click(line.index("Any 6 sockets") + 2, y)
    selected = capture()
    joined = "\n".join(selected)
    assert "r-r-r" in joined, "vendor colour fragment missing"
    assert "(\\w[ -]){5}\\w" in joined, "vendor socket fragment missing"
    save("vendor-selected", selected)

    y, line = find_line(selected, "[Copy]")
    click(line.index("[Copy]") + 2, y)
    copied = capture()
    assert any("Copied vendor regex" in line for line in copied), "vendor copy missing"
    save("vendor-copied", copied)

    # Gems page, reading poe1/gems.json from the local folder.
    click_tab(selected, "Gems")
    gems = wait_for("Gems · local data")
    assert any("Divine Sentinel Support" in line for line in gems), "gem list missing"
    save("gems-open", gems)

    y, line = find_line(gems, "Divine Sentinel Support")
    click(line.index("Divine Sentinel Support") + 2, y)
    y, line = find_line(capture(), "Level")
    click(line.index("Level") + 1, y)
    selected = capture()
    assert "nel s" in "\n".join(selected), "gem fragment missing"
    assert "level:" in "\n".join(selected), "gem level filter missing"
    save("gems-selected", selected)

    y, line = find_line(selected, "[Copy]")
    click(line.index("[Copy]") + 2, y)
    copied = capture()
    assert any("Copied gem regex" in line for line in copied), "gem copy missing"
    save("gems-copied", copied)

    # Map mods page, reading poe1/maps.json from the local folder.
    click_tab(selected, "Map mods")
    maps = wait_for("Map mods · local data")
    assert any("I want these" in line for line in maps), "map columns missing"
    save("maps-open", maps)

    header_y, header = find_line(maps, "I want these")
    good_x = header.index("I want these")
    rows = capture()
    for y, line in enumerate(rows):
        if "buried Sentinel" in line and y > header_y:
            click(max(good_x, line.index("buried Sentinel")) + 1, y)
            break
    else:
        raise AssertionError("good map-mod row not found")
    selected = capture()
    assert "ied p" in "\n".join(selected), "map mod fragment missing"
    save("maps-selected", selected)

    y, line = find_line(selected, "[Copy]")
    click(line.index("[Copy]") + 2, y)
    copied = capture()
    assert any("Copied map mod regex" in line for line in copied), "map copy missing"
    save("maps-copied", copied)

    # Saved regex list: save the current map regex, copy it, then delete it.
    y, line = find_line(copied, "[Saved]")
    click(line.index("[Saved]") + 2, y)
    saved_popup = wait_for("Saved regexes · PoE 1")
    assert any("[Save current]" in line for line in saved_popup), "save button missing"
    save("saved-open", saved_popup)

    y, line = find_line(saved_popup, "[Save current]")
    click(line.index("[Save current]") + 2, y)
    wait_for("Name: [")
    send("e2e-farm")
    time.sleep(0.3)
    press("Enter")
    saved = wait_for("e2e-farm")
    assert any("[Copy]" in line for line in saved), "saved row copy button missing"
    save("saved-saved", saved)

    for y, line in enumerate(saved):
        if "e2e-farm" in line and "[Copy]" in line:
            click(line.index("[Copy]") + 2, y)
            break
    else:
        raise AssertionError("saved row Copy button not found")
    saved_copied = capture()
    assert any("Copied saved regex" in line for line in saved_copied), "saved copy missing"
    save("saved-copied", saved_copied)

    for y, line in enumerate(saved_copied):
        if "e2e-farm" in line and "[Del]" in line:
            click(line.index("[Del]") + 1, y)
            break
    else:
        raise AssertionError("saved row Delete button not found")
    empty = wait_for("No saved regexes for this game yet.")
    save("saved-deleted", empty)

    press("Escape")
    press("Escape")
    closed = wait_for("Items")
    assert not any("Map mods ·" in line for line in closed), "popup did not close"
    save("closed", closed)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
