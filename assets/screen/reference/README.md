# Reference screen layouts (raw)

Copied on 2026-12-01 from `turlockmike/poe2-stash-tracker` at commit `a05614d`, MIT
(see `THIRD_PARTY.md`). These are the raw `layout_*.json` files plus `overrides.json`.

They are **not loaded by the app yet**. The live Currency source uses the adapted
`../currency.json`. M70 will convert these into the same `{name, tracked}` slot shape and add them to
the screen-source loader.

Notes for the conversion:

- `signature`/`slots` coordinates are relative to the top-left cell at 2560×1440.
- Unnamed slots (`""` in `slots`) are variable/general or label gaps; mark `tracked: false` unless a
  real name is added.
- `overrides.json` fixes these slot names: `currency 315,531`, `fragments 36,117` and `0,412`,
  `expedition 135,297`, the seven Abyss omens, and `socketables_idols 450,108`/`540,108`.
- `layout_socketables_augments.json` names only 5 of its 17 slots. The user's Ancient Augments tab
  has many more items; it needs a naming pass. The agreed order (2026-12-01) is poe.ninja icon
  matching first, clipboard labels only if that is ambiguous.
- The three frame rings are in `../frames/` (`currency.png`, `essence.png`, `large.png`).
- Real tab screenshots for the user's owned tabs are in `/tmp/opencode/poe2-tabs/`; S0 findings are
  in `docs/evidence/M70-S0-tabs.md`.
