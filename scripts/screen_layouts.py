#!/usr/bin/env python3
"""Convert the MIT reference screen layouts into the app's adapted layout files.

Input:  `assets/screen/reference/layout_*.json` + `overrides.json`
        (copied from turlockmike/poe2-stash-tracker @ a05614d, MIT).
Output: `assets/screen/tabs/<name>.json` with `display_name`, `category`, `kind`,
        and a `slots` map of `"x,y" -> {name, tracked}`.

Only the fixed tabs the user owns are emitted. Expedition/Breach/Abyss are not owned and the
paged Tablets/Trials/Wombgifts tabs are out of scope, so they are deliberately absent.

Run: python3 scripts/screen_layouts.py
"""

from __future__ import annotations

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCREEN = ROOT / "assets" / "screen"
REFERENCE = SCREEN / "reference"
OUTPUT = SCREEN / "tabs"

# Tab key -> (display name, poe.ninja exchange category, tracker kind hint).
# The tracker kind is a display hint; PoE2 has no official stash-type endpoint yet.
TABS = {
    "currency": ("Currency", "Currency", "CurrencyStash"),
    "fragments": ("Fragments", "Fragments", "FragmentsStash"),
    "essence": ("Essence", "Essences", "EssenceStash"),
    "delirium": ("Delirium", "Delirium", "DeliriumStash"),
    "ritual": ("Ritual", "Ritual", "RitualStash"),
    "socketables_runes": ("Runes", "Runes", "RunesStash"),
    "socketables_kalguuran": ("Kalguuran Runes", "Runes", "RunesStash"),
    "socketables_soulcores": ("Soul Cores", "SoulCores", "SoulCoresStash"),
    "socketables_idols": ("Idols", "Idols", "IdolsStash"),
    "socketables_augments": ("Ancient Augments", "Runes", "RunesStash"),
}
# The screen source cannot read the game's tab colour; keep the existing purple chip.
COLOUR = "#b06ad9"
CELL = 92


def main() -> int:
    overrides = json.loads((REFERENCE / "overrides.json").read_text())
    OUTPUT.mkdir(parents=True, exist_ok=True)
    for key, (display_name, category, kind) in TABS.items():
        source = REFERENCE / f"layout_{key}.json"
        raw = json.loads(source.read_text())
        raw_slots = dict(raw["slots"])
        raw_slots.update(overrides.get(key, {}))
        slots = {}
        for coordinate, name in raw_slots.items():
            slots[coordinate] = {
                "name": name or None,
                "tracked": bool(name),
            }
        layout = {
            "name": raw["name"],
            "display_name": display_name,
            "category": category,
            "kind": kind,
            "colour": COLOUR,
            "frame": "essence" if key == "essence" else "currency",
            "stackable": key != "socketables_augments",
            "cell": raw.get("cell", CELL),
            "resolution": raw.get("resolution", [2560, 1440]),
            "signature": raw["signature"],
            "slots": slots,
        }
        target = OUTPUT / f"{key}.json"
        target.write_text(json.dumps(layout, indent=1) + "\n")
        named = sum(1 for slot in slots.values() if slot["tracked"])
        print(
            f"{target.relative_to(ROOT)}: {display_name} -> {category}, "
            f"{len(slots)} slots, {named} tracked"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
