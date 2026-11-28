#!/usr/bin/env python3
"""Drive the PoE 2 tablet regex builder in a running tmux session.

Used by `make e2e` against the bundled synthetic catalog (no network). Saves captures under
`docs/evidence/`.
"""

from __future__ import annotations

import subprocess
import sys
import time

SESSION = sys.argv[1] if len(sys.argv) > 1 else "stash-e2e-tablets"
OUT = sys.argv[2] if len(sys.argv) > 2 else "docs/evidence"
PREFIX = "M28-tablets-e2e"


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
    print(f"M28 capture: {path}")


def wait_for(text: str, timeout: float = 10.0) -> list[str]:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        lines = capture()
        if any(text in line for line in lines):
            return lines
        time.sleep(0.2)
    raise AssertionError(f"timed out waiting for {text!r}")


def main() -> int:
    initial = wait_for("Wealth")
    assert any("[Regex]" in line for line in initial), "Regex button missing"

    y, line = find_line(initial, "[Regex]")
    click(line.index("[Regex]") + 2, y)
    opened = wait_for("Tablets · ")
    assert any("10 mods" in line for line in opened), "synthetic catalog not listed"
    save("open", opened)
    print("M28 open: ok")

    y, line = find_line(opened, "Rarity")
    click(line.index("Rare") + 1, y)
    rare = capture()
    assert '"y: r"' in "\n".join(rare), "rarity filter missing from the regex"
    save("rare", rare)
    print("M28 rarity: ok")

    y, line = find_line(rare, "Monster Rarity")
    click(line.index("Monster Rarity") + 2, y)
    selected = capture()
    assert '"rity$"' in "\n".join(selected), "modifier fragment missing from the regex"
    assert any("1 selected" in line for line in selected), "selection counter missing"
    save("selected", selected)
    print("M28 modifier: ok")

    y, line = find_line(selected, '"y: r"')
    click(line.index('"y: r"') + 2, y)
    copied = capture()
    assert any("Copied tablet regex" in line for line in copied), "copy status missing"
    save("copied", copied)
    print("M28 copy: ok")

    y, line = find_line(copied, "[Search")
    click(line.index("[Search") + 2, y)
    send("ritual")
    time.sleep(0.3)
    filtered = capture()
    assert any("1 mods" in line or "1 mod" in line for line in filtered), "search count missing"
    assert not any("Monster Rarity" in line for line in filtered), "search did not filter"
    save("search", filtered)
    print("M28 search: ok")

    press("Escape")  # blur the search field
    press("Escape")  # close the builder
    closed = wait_for("Items")
    assert not any("Tablet regex" in line for line in closed), "popup did not close"
    save("closed", closed)
    print("M28 close: ok")

    # Waystone mode.
    y, line = find_line(closed, "[Regex]")
    click(line.index("[Regex]") + 2, y)
    opened = wait_for("Tablets · ")
    y, line = find_line(opened, "Waystones")
    click(line.index("Waystones") + 1, y)
    waystone = wait_for("Waystones · ")
    save("waystone-open", waystone)
    y, line = find_line(waystone, "Monsters take")
    click(line.index("Monsters take") + 2, y)
    selected = capture()
    assert '"tak"' in "\n".join(selected), "waystone fragment missing"
    save("waystone-selected", selected)
    y, line = find_line(selected, '"tak"')
    click(line.index('"tak"') + 1, y)
    copied = capture()
    assert any("Copied waystone regex" in line for line in copied), "waystone copy missing"
    save("waystone-copied", copied)
    print("M35 waystone: ok")
    press("Escape")

    # Vendor mode.
    closed = wait_for("Items")
    y, line = find_line(closed, "[Regex]")
    click(line.index("[Regex]") + 2, y)
    opened = wait_for("Waystones · ")
    y, line = find_line(opened, "Vendor")
    click(line.index("Vendor") + 1, y)
    vendor = wait_for("Choose at least one vendor condition")
    save("vendor-open", vendor)
    y, line = find_line(vendor, "Quality")
    click(line.index("Quality") + 2, y)
    y, line = find_line(capture(), "Sockets")
    click(line.index("Sockets") + 2, y)
    selected = capture()
    assert "y: \\+" in "\n".join(selected), "vendor quality fragment missing"
    assert "ts: S" in "\n".join(selected), "vendor sockets fragment missing"
    save("vendor-selected", selected)
    y, line = find_line(selected, '"y: \\+')
    click(line.index('"y: \\+') + 1, y)
    copied = capture()
    assert any("Copied vendor regex" in line for line in copied), "vendor copy missing"
    save("vendor-copied", copied)
    print("M36 vendor: ok")
    press("Escape")
    wait_for("Items")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except AssertionError as error:
        print(f"M28 e2e failed: {error}", file=sys.stderr)
        raise SystemExit(1)
