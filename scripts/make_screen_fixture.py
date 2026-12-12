#!/usr/bin/env python3
"""Generate the committed synthetic screen fixtures used by `make e2e` and `tests/cli_dump.rs`.

The fixtures are not game captures: they compose the MIT frame ring and the calibrated digit glyphs
from `assets/screen/` onto a blank canvas, exactly like the Rust test fixture. They are deliberately
synthetic so the repository never contains the user's private stash screenshots.

Run: uv run --with opencv-python-headless --with numpy python scripts/make_screen_fixture.py
"""

from __future__ import annotations

import json
from pathlib import Path

import cv2
import numpy as np

ROOT = Path(__file__).resolve().parent.parent
SCREEN = ROOT / "assets" / "screen"
TARGET = ROOT / "tests" / "fixtures" / "screen"
ORIGIN = (40, 40)
CANVAS = (1100, 1200)
LAYOUTS = ("currency", "essence")


def render(key: str) -> int:
    layout = json.loads((SCREEN / "tabs" / f"{key}.json").read_text())
    frame_name = layout.get("frame", "currency")
    frame = cv2.imread(str(SCREEN / "frames" / f"{frame_name}.png"), cv2.IMREAD_GRAYSCALE)
    digits = cv2.imread(str(SCREEN / "digits_native.png"), cv2.IMREAD_GRAYSCALE)
    if frame is None or digits is None:
        raise SystemExit("missing screen assets")
    height, width = frame.shape
    canvas = np.full((CANVAS[1], CANVAS[0], 3), 7, np.uint8)

    for offset_x, offset_y in layout["signature"]:
        x, y = ORIGIN[0] + offset_x, ORIGIN[1] + offset_y
        mask = frame > 0
        canvas[y : y + height, x : x + width][mask] = frame[mask, None]

    # Every slot, including the untracked variable/general ones, has a dark interior in the real
    # game. Paint it so the frame ring is not mistaken for a digit fragment.
    for coordinate in layout["slots"]:
        offset_x, offset_y = (int(part) for part in coordinate.split(","))
        x, y = ORIGIN[0] + offset_x, ORIGIN[1] + offset_y
        canvas[y + 12 : y + 70, x + 12 : x + 70] = (10, 11, 12)  # BGR dark grey

    tracked = [
        (offset, slot)
        for offset, slot in layout["slots"].items()
        if slot["tracked"] and slot["name"]
    ]
    for index, (coordinate, slot) in enumerate(tracked):
        offset_x, offset_y = (int(part) for part in coordinate.split(","))
        x, y = ORIGIN[0] + offset_x, ORIGIN[1] + offset_y
        canvas[y + 12 : y + 70, x + 12 : x + 70] = (20, 7, 8)  # BGR navy
        value = (index + 1) * 3
        cursor = x + 18
        for character in str(value):
            glyph = digits[:, int(character) * 14 : (int(character) + 1) * 14]
            ys, xs = np.where(glyph > 0)
            content_width = int(xs.max()) + 1
            for gy, gx in zip(ys, xs):
                canvas[y + 17 + gy, cursor + gx] = (int(glyph[gy, gx]),) * 3
            cursor += content_width + 1

    target = TARGET / f"{key}.png"
    target.parent.mkdir(parents=True, exist_ok=True)
    cv2.imwrite(str(target), canvas)
    print(f"wrote {target.relative_to(ROOT)} ({len(tracked)} priced slots, synthetic)")
    return 0


def main() -> int:
    for key in LAYOUTS:
        render(key)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
