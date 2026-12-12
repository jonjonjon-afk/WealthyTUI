#!/usr/bin/env python3
"""Rebuild the PoE2 screen digit atlas from real 2560x1440 stash captures.

The committed `assets/screen/digits.png` is a 10 x (14x22) grayscale strip in digit order.
It is calibrated from the user's own screenshots, which are private and never committed.
This script is the documented, reproducible maintenance path: point it at a folder of
`<layout>.png` captures (the keys used by `assets/screen/reference/layout_*.json`) and it
re-derives one mean template per digit plus the native-size strip used by the synthetic
test fixtures.

Run it with the throwaway OpenCV environment (not a build dependency):

    uv run --with opencv-python-headless --with numpy \
        python scripts/screen_calibrate.py --screens /tmp/opencode/poe2-tabs

Bootstrap labelling uses the currently committed atlas for glyphs it reads confidently and
a `--labels` JSON file (`{"<layout>": {"<name>": "27"}}`) for the hand-checked exceptions.
The output is always reviewed by eye before it is committed; an unreadable capture slot is
skipped, never guessed.
"""

from __future__ import annotations

import argparse
import json
from collections import defaultdict
from pathlib import Path

import cv2
import numpy as np

ROOT = Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets" / "screen"
REFERENCE = ASSETS / "reference"

GLYPH_WIDTH, GLYPH_HEIGHT = 14, 22
NATIVE_HEIGHT = 16
# White count text is neutral; item art highlights are tinted. This pair removes the art. PoE 2
# 1.0 renders thinner, more anti-aliased digits; 160 keeps their grey edge pixels.
WHITE_MIN = 160
WHITE_CHROMA = 8
# The reference segmenter's baseline constraints, tightened to the real glyph sizes
# (13-15 px tall, 4-10 px wide).
MIN_HEIGHT, MAX_HEIGHT = 12, 16
MIN_Y, MAX_Y = 8, 12
MIN_WIDTH, MAX_WIDTH = 3, 11
MIN_AREA = 12
MAX_FIRST = 22
MAX_GAP = 6
# The 1.0 font can split a `5` into a top bar and a lower curve five pixels apart.
FRAGMENT_GAP = 6
MAX_GLYPHS = 6
# Hand-checked exceptions for the S0 screenshots. Values are the user's counts.
DEFAULT_LABELS = {
    "essence": {
        "Perfect Essence of Ice": "27",
        "Perfect Essence of Thawing": "27",
        "Perfect Essence of Seeking": "17",
    },
    "socketables_runes": {
        "Glacial Rune": "3",
        "Storm Rune": "3",
        "Thane Girt's Rune of Wildness": "3",
        "Fenumus' Rune of Spinning": "12",
        "Craiceann's Rune of Recovery": "23",
        "Fenumus' Rune of Draining": "6",
    },
}


def load_layouts() -> dict[str, dict]:
    layouts = {}
    for path in sorted(REFERENCE.glob("layout_*.json")):
        layouts[path.stem.removeprefix("layout_")] = json.loads(path.read_text())
    return layouts


def load_overrides() -> dict[str, dict[str, str]]:
    path = REFERENCE / "overrides.json"
    return json.loads(path.read_text()) if path.exists() else {}


def white_mask(frame: np.ndarray, x: int, y: int) -> np.ndarray | None:
    region = frame[y + 8 : y + 42, x + 8 : x + 72]
    blue, green, red = cv2.split(region)
    minimum = np.minimum(np.minimum(red, green), blue)
    maximum = np.maximum(np.maximum(red, green), blue)
    return ((minimum > WHITE_MIN) & ((maximum.astype(np.int32) - minimum.astype(np.int32)) < WHITE_CHROMA)).astype(
        np.uint8
    )


def components(mask: np.ndarray) -> list[tuple[int, int, int, int, int]]:
    count, _, stats, _ = cv2.connectedComponentsWithStats(mask, connectivity=8)
    return [tuple(int(value) for value in stats[index]) for index in range(1, count)]


def glyph_run(mask: np.ndarray) -> list[tuple[int, int, int, int, int]]:
    """The left-aligned count glyphs, with fragments of one glyph merged.

    This mirrors `src/screen/digits.rs`: merge all components first, then apply the shape filter.
    Filtering before merging would drop the two short pieces of a 1.0 `5`.
    """
    candidates = components(mask)
    candidates.sort(key=lambda component: (component[0], component[1]))
    merged: list[tuple[int, int, int, int, int]] = []
    for component in candidates:
        if merged:
            previous = merged[-1]
            overlaps = component[0] < previous[0] + previous[2]
            same_line = abs(component[1] - previous[1]) <= FRAGMENT_GAP
            if overlaps and same_line:
                x0 = min(previous[0], component[0])
                y0 = min(previous[1], component[1])
                x1 = max(previous[0] + previous[2], component[0] + component[2])
                y1 = max(previous[1] + previous[3], component[1] + component[3])
                merged[-1] = (x0, y0, x1 - x0, y1 - y0, 0)
                continue
        merged.append(component)

    shaped = [
        component
        for component in merged
        if MIN_HEIGHT <= component[3] <= MAX_HEIGHT
        and MIN_Y <= component[1] <= MAX_Y
        and MIN_WIDTH <= component[2] <= MAX_WIDTH
        and component[4] >= MIN_AREA
    ]
    shaped.sort(key=lambda component: component[0])

    run: list[tuple[int, int, int, int, int]] = []
    for component in shaped:
        if not run:
            if component[0] > MAX_FIRST:
                break
            run.append(component)
        else:
            previous = run[-1]
            if component[0] <= previous[0] + previous[2] + MAX_GAP:
                run.append(component)
            else:
                break
    return run[:MAX_GLYPHS]


def resample(mask: np.ndarray, component: tuple[int, int, int, int, int]) -> np.ndarray:
    x, y, width, height, _ = component
    return cv2.resize(
        mask[y : y + height, x : x + width].astype(np.float32),
        (GLYPH_WIDTH, GLYPH_HEIGHT),
        interpolation=cv2.INTER_AREA,
    )


def ncc(left: np.ndarray, right: np.ndarray) -> float:
    left = left.ravel() - left.mean()
    right = right.ravel() - right.mean()
    denominator = float(np.sqrt((left * left).sum() * (right * right).sum()))
    return float((left * right).sum() / denominator) if denominator > 0 else 0.0


def load_atlas() -> list[np.ndarray]:
    strip = cv2.imread(str(ASSETS / "digits.png"), cv2.IMREAD_GRAYSCALE)
    return [strip[:, digit * GLYPH_WIDTH : (digit + 1) * GLYPH_WIDTH].astype(np.float32) / 255.0 for digit in range(10)]


def bootstrap_label(mask: np.ndarray, run: list[tuple[int, int, int, int, int]], atlas: list[np.ndarray]) -> str | None:
    """Label glyphs the committed atlas already reads with a wide margin.

    Uses the same neutral-white mask as the reader, so a re-run reproduces the same labels and the
    asset is deterministic. Glyphs with any doubt are skipped, never guessed; hand-checked
    exceptions come from `--labels` or `DEFAULT_LABELS`.
    """
    if not run or len(run) > 6:
        return None
    text = ""
    for component in run:
        glyph = resample(mask, component)
        scores = sorted((ncc(glyph, template) for template in atlas), reverse=True)
        digit = int(np.argmax([ncc(glyph, template) for template in atlas]))
        if scores[0] < 0.95 or scores[0] - scores[1] < 0.20:
            return None
        text += str(digit)
    return text


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--screens", type=Path, default=Path("/tmp/opencode/poe2-tabs"))
    parser.add_argument("--labels", type=Path, help="extra hand-checked labels")
    parser.add_argument("--write", action="store_true", help="write the asset files")
    args = parser.parse_args()

    labels = {key: dict(value) for key, value in DEFAULT_LABELS.items()}
    if args.labels:
        for layout, entries in json.loads(args.labels.read_text()).items():
            labels.setdefault(layout, {}).update(entries)

    layouts = load_layouts()
    overrides = load_overrides()
    atlas = load_atlas()
    old_native = cv2.imread(str(ASSETS / "digits_native.png"), cv2.IMREAD_GRAYSCALE)
    if old_native is None:
        raise SystemExit("missing digits_native.png")
    samples: dict[int, list[np.ndarray]] = defaultdict(list)
    native_samples: dict[int, list[np.ndarray]] = defaultdict(list)
    labelled = 0
    skipped = 0

    for key in sorted(layouts):
        path = args.screens / f"{key}.png"
        if key == "currency" and not path.exists():
            path = args.screens / "Screenshot_currency.png"
        if not path.exists():
            continue
        frame = cv2.imread(str(path))
        if frame is None:
            continue
        gray = cv2.cvtColor(frame, cv2.COLOR_BGR2GRAY)
        # Layout matching is the reference's job; the capture's offsets come from its signature.
        cells = detect_cells(gray)
        layout, score, (dx, dy) = match_layout(cells)
        if layout is None or layout["name"] != key or score < 0.8:
            print(f"{key:<24} skipped: layout match {layout and layout['name']} {score:.3f}")
            continue
        slots = dict(layout["slots"])
        slots.update(overrides.get(key, {}))
        for slot_key, name in sorted(slots.items()):
            offset_x, offset_y = (int(value) for value in slot_key.split(","))
            x, y = offset_x + dx, offset_y + dy
            mask = white_mask(frame, x, y)
            run = glyph_run(mask)
            if not run:
                continue
            expected = labels.get(key, {}).get(name) or bootstrap_label(mask, run, atlas)
            if expected is None or len(expected) != len(run):
                skipped += 1
                continue
            for component, character in zip(run, expected):
                x0, y0, width, height, _ = component
                samples[int(character)].append(resample(mask, component))
                native_samples[int(character)].append(
                    mask[y0 : y0 + height, x0 : x0 + width].copy()
                )
            labelled += len(run)

    print(f"labelled {labelled} glyphs; skipped {skipped} uncertain slots")
    templates = np.zeros((10, GLYPH_HEIGHT, GLYPH_WIDTH), np.float32)
    for digit in range(10):
        if not samples[digit]:
            # The 1.0 corpus may not contain every digit. Keep the previous template for the
            # missing one rather than refusing to calibrate; the next labelled capture fills it in.
            templates[digit] = atlas[digit]
            print(f"digit {digit}: no samples; keeping the previous template")
            continue
        stacked = np.array(samples[digit], np.float32)
        mean = stacked.mean(axis=0)
        similarities = [ncc(glyph, mean) for glyph in stacked]
        keep = [glyph for glyph, similarity in zip(stacked, similarities) if similarity >= 0.75]
        templates[digit] = np.mean(keep, axis=0) if keep else mean
        print(
            f"digit {digit}: {len(stacked):3d} samples, kept {len(keep):3d}, "
            f"mean score {np.mean([s for s in similarities if s >= 0.75]):.3f}"
        )

    native = np.zeros((NATIVE_HEIGHT, GLYPH_WIDTH * 10), np.uint8)
    strip = np.zeros((GLYPH_HEIGHT, GLYPH_WIDTH * 10), np.uint8)
    for digit in range(10):
        strip[:, digit * GLYPH_WIDTH : (digit + 1) * GLYPH_WIDTH] = np.clip(
            templates[digit] * 255.0, 0, 255
        ).astype(np.uint8)
        if not samples[digit]:
            native[:, digit * GLYPH_WIDTH : (digit + 1) * GLYPH_WIDTH] = old_native[
                :, digit * GLYPH_WIDTH : (digit + 1) * GLYPH_WIDTH
            ]
            continue
        # Use a real native-size sample (the medoid) so synthetic fixtures look like a capture:
        # tight glyph width, 13-15 px tall, left-aligned in the 14x16 cell.
        stacked = np.array(samples[digit], np.float32)
        medoid = int(np.argmax([ncc(glyph, templates[digit]) for glyph in stacked]))
        crop = native_samples[digit][medoid]
        top = max(0, (NATIVE_HEIGHT - crop.shape[0]) // 2)
        cell = native[:, digit * GLYPH_WIDTH : (digit + 1) * GLYPH_WIDTH]
        cell[top : top + crop.shape[0], : crop.shape[1]] = crop * 255

    preview = cv2.resize(strip, (strip.shape[1] * 6, strip.shape[0] * 6), interpolation=cv2.INTER_NEAREST)
    cv2.imwrite(str(Path("/tmp/opencode/screen-atlas-preview.png")), preview)
    if args.write:
        cv2.imwrite(str(ASSETS / "digits.png"), strip)
        cv2.imwrite(str(ASSETS / "digits_native.png"), native)
        print(f"wrote {ASSETS / 'digits.png'} and {ASSETS / 'digits_native.png'}")
    else:
        print("dry run; pass --write to replace the assets")
    return 0


# The reference implementation (MIT, turlockmike/poe2-stash-tracker @ a05614d) copied here so the
# calibration script has no checkout dependency.
def load_frame_templates() -> list[tuple[np.ndarray, np.ndarray]]:
    frames = []
    for path in sorted((ASSETS / "frames").glob("*.png")):
        template = cv2.imread(str(path), cv2.IMREAD_GRAYSCALE)
        mask = np.full(template.shape, 255, np.uint8)
        mask[12:-12, 12:-12] = 0
        frames.append((template, mask))
    return frames


def detect_cells(gray: np.ndarray, threshold: float = 0.85, region_width: int = 900) -> list[tuple[int, int]]:
    panel = gray[:, :region_width]
    result = np.zeros(panel.shape, np.float32)
    size = np.zeros(panel.shape, np.int32)
    for template, mask in load_frame_templates():
        scores = cv2.matchTemplate(panel, template, cv2.TM_CCORR_NORMED, mask=mask)
        height, width = scores.shape
        better = scores > result[:height, :width]
        result[:height, :width][better] = scores[better]
        size[:height, :width][better] = template.shape[0]
    ys, xs = np.where(result >= threshold)
    candidates = sorted(zip(result[ys, xs], xs, ys, size[ys, xs]), reverse=True)
    keep: list[tuple[int, int, int]] = []
    for _, x, y, frame_size in candidates:
        clear = all(
            max(abs(x - kept_x), abs(y - kept_y)) > int(min(frame_size, kept_size) * 0.6)
            for kept_x, kept_y, kept_size in keep
        )
        if clear and has_dark_margin(gray, x, y):
            keep.append((int(x), int(y), int(frame_size)))
    keep.sort(key=lambda point: (point[1], point[0]))
    return [(x, y) for x, y, _ in keep]


def has_dark_margin(gray: np.ndarray, x: int, y: int, limit: int = 20) -> bool:
    area = gray[y + 12 : y + 73, x + 12 : x + 73]
    if area.shape[0] < 20 or area.shape[1] < 20:
        return False
    ring = np.concatenate([area[:5].ravel(), area[-5:].ravel(), area[:, :5].ravel(), area[:, -5:].ravel()])
    return np.percentile(ring, 25) <= limit


def match_layout(cells: list[tuple[int, int]]) -> tuple[dict | None, float, tuple[int, int]]:
    best, best_score, best_offset = None, 0.0, (0, 0)
    if not cells:
        return best, best_score, best_offset
    points = np.array(cells)
    tolerance = 6
    pad = tolerance + 1
    width = points[:, 0].max() + pad * 2 + 1
    height = points[:, 1].max() + pad * 2 + 1
    present = np.zeros((height, width), np.uint8)
    for x, y in points:
        present[y + pad - tolerance : y + pad + tolerance + 1, x + pad - tolerance : x + pad + tolerance + 1] = 1
    for layout in load_layouts().values():
        signature = np.array(layout["signature"])
        for anchor_x, anchor_y in points:
            delta = np.array([anchor_x, anchor_y]) - signature[0]
            shifted = signature + delta + pad
            inside = (shifted[:, 0] >= 0) & (shifted[:, 0] < width) & (shifted[:, 1] >= 0) & (shifted[:, 1] < height)
            hits = int(present[shifted[inside, 1], shifted[inside, 0]].sum())
            score = hits / len(signature)
            if score > best_score:
                best, best_score, best_offset = layout, score, (int(delta[0]), int(delta[1]))
    return best, best_score, best_offset


if __name__ == "__main__":
    raise SystemExit(main())
