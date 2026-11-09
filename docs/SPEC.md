# SPEC — stash-tui

Working rules are in `AGENTS.md`. This file says **what** to build, in what order, and how success is judged.

## 1. Goal (one paragraph)

A mouse-enabled terminal app, written in Rust with Ratatui, that syncs the user's Path of Exile 2 stash tabs and shows their wealth in **Divine Orbs**: total, per hour, and across **Lifetime / 1 day / 7 days / 30 days**. It has a loot breakdown by category, a re-sync button, and a sortable item table (name + icon if possible, tab, quantity, unit price, total price). It mimics https://wealthyexile.com/stash. Because Grinding Gear Games has not yet released some PoE2 APIs (game release: 11 December), the app must be fully usable and testable **without** live PoE2 data, using a mock source and Path of Exile 1 data.

## 2. Non-goals

No trading or flipping analysis, no web UI, no multi-account support, no writing to the game or stash. No PoE2 item-level pricing beyond what the data sources provide.

## 3. Target environment

- Linux terminal on a **portrait 1080p monitor** (1080 px wide × 1920 px tall). Assume roughly **110 columns × 100 rows** as the primary size. The layout must adapt: good from 100×60 up, no breakage up to 160×120, and a clear "terminal too small" screen below about 80×30.
- Mouse works everywhere: click, wheel scroll, header click to sort. **Every mouse action also has a keyboard equivalent.**
- Ask the user which terminal emulator they use before working on icons (Milestone 7).

## 4. Layout (portrait, top to bottom)

```
┌ Wealth ───────────── [Total|Hourly]  [Lifetime|1D|7D|30D] ┐
│ 23d        +0.4d/h                                         │
│  line chart of wealth over the selected range              │
├ Breakdown ───────────────────────── [Divines|Percentage] ──┤
│  4 columns × 3 rows: icon/glyph + category + value         │
├ Tabs: [All] [dump] [$$$] [FRAGS] [MAP] ...   [Tabs|Snapshots]
├ [ Search…………… ] [Filters]      Synced 2 min ago [⟳ Sync] ─┤
│ ☑ Name              Tab     Qty     Price     Total        │
│ ☑ Divine Orb        $$$     8       394c      8d           │
│   … scrollable rows …                                      │
├ status bar: source · game · league · key hints ────────────┤
```

Tab chips wrap onto extra lines when they do not fit. Tab names keep their color from the stash if the data provides it.

The tab/toggle row also carries a clickable `[PoE1|PoE2]` game switch (`g` on the keyboard). It
reloads that game's latest snapshot from the same database, or starts a sync if none exists. The default run is live PoE1;
Wealthy Exile's live provider currently exposes PoE1 only, so PoE2 live shows the typed
"unavailable" state. `--source mock` supports both games offline.

## 5. Behaviour

**Wealth panel.** Big number = total wealth of the current selection in divines. `Total|Hourly` switches the chart between wealth-over-time and divines-per-hour. Range toggle: Lifetime, 1D, 7D, 30D. Show `n/a` (not `0`) when there are fewer than 2 snapshots in range.

**Divines per hour.** For a range, `(wealth_at_last_snapshot − wealth_at_first_snapshot) ÷ hours_between`. Wealth in each snapshot is converted to divines using that snapshot's own divine rate. Store item quantities and prices per snapshot so a second figure, **"at constant prices"** (latest prices applied to old quantities, which removes market drift), can be added later. Spending or selling shows as negative; that is expected.

**Breakdown.** Group the current selection by item `category`, show the 11 biggest as separate cells plus one "Other" cell, each as divines or chaos (see formatting) or as a percentage of total when the toggle is on. Order by value, descending. Each cell is icon-first like the Wealthy Exile page: a category icon (the most valuable item's image, or a coloured tile when images are unavailable) followed by the value, with no category text label; hovering an icon reveals the category name in a tooltip. The icon is three terminal rows tall (6×3 cells) where the grid can fit all cells, shrinking to 2×1 or one row only on short terminals.

**Tabs.** `All` plus one chip per stash tab. Clicking a chip filters the table, breakdown and wealth to that tab. `Snapshots` view lists past snapshots (time, total divines, delta since previous) and selecting one shows that snapshot's table, read-only.

**Table.** Columns: checkbox, Name (with icon or glyph), Tab, Qty, Price (unit), Total. Click a header to sort; click again to reverse; default sort is Total descending. The wheel and PageUp/PageDown scroll. Clicking a row selects it and copies its item name to the terminal clipboard (OSC 52); `c` does the same for the cursor row. The checkbox excludes a row from every total in the current view (header checkbox toggles all). Search filters by name (case-insensitive, substring). `Filters` opens a small popup with: min total value, category, tab. Keep it simple.

**Sync button.** On a live source, a manual Sync calls the **same Wealthy Exile server action as the site's own “Sync stash” button** (discovered from the current page's Next.js chunk), waits for the site sync to finish, then re-reads the new page and writes a snapshot. The initial load and `--dump` are read-only; `--no-site-sync` keeps manual Sync read-only. The site's own cooldown is authoritative: if it rejects the request, show its (sanitized) error and keep the last good data; never bypass the cooldown. Wait at least 60 seconds between `/stash` reads during and after the site sync. Shows `Syncing…` with a spinner, then `Synced just now`/`Wealthy Exile site sync completed`. On failure it shows a readable one-line error in the status bar and keeps showing the last good data. On an expired/missing Wealthy Exile session, open a login prompt that can open a tab in the running Zen Browser, let the user complete Cloudflare and GGG's official login/authorization, read only the Wealthy Exile `session`/`session-*` cookie(s) from the active Zen profile with a read-only database copy, validate them with one `GET /stash`, save the header atomically as `0600` only after validation, and then sync from the validated data. Manual cookie paste (`scripts/we_cookie.py`) remains available. The app never selects or uses GGG credentials or GGG cookies, never writes to the Zen profile, and never closes the browser. The read-only DB copy is private and deleted immediately after the single query. Sync is **manual only** (key `s` or the Sync button); the post-login sync is triggered by the explicit login action, and there is **no auto-sync timer** or config option for it.

**Empty/degraded states.** No data yet; source unavailable (expected for PoE2 live before release); stale data (older than 1 h gets a visible marker); partial tab failure ("11/12 tabs synced"). None of these may panic.

## 6. Money formatting (derived from the screenshot — encode as tests in `tests/format.rs`)

Internal unit: chaos-equivalent, plus the divine rate. Display:

- Value ≥ 1 divine → `Nd`, one decimal, drop a trailing `.0`: `8d`, `1.6d`, `23d`.
- Value < 1 divine → chaos: ≥ 10c integer (`126c`, `46c`); 1–10c one decimal, drop trailing `.0` (`4.3c`, `1c`); below 1c one decimal if ≥ 0.1 (`0.2c`); below 0.1c two significant digits (`0.0061c`).
- Quantities use thousands separators: `1,356`, `48,213`.
- If the screenshot examples and these rules ever disagree, **the screenshot examples win**; fix the rules.

### Golden examples (screenshot; implied divine rate = 394c)

| Name | Tab | Qty | Unit price | Total |
|---|---|---|---|---|
| Divine Orb | $$$ | 8 | 394c | 8d |
| Chaos Orb | $$$ | 617 | 1c | 1.6d |
| Thunderstorm - 20/0 | GEM | 1 | 394c | 394c |
| Rogue's Marker | $$$ | 48,2xx (use 48,213) | ≈0.006c | 306c |
| Vivid Crystallised Life… | $$$ | 1,356 | 0.2c | 267c |
| The Journalist | DIVINATION | 1 | 212c | 212c |
| Harvest Scarab of Do… | FRAGS | 1 | 137c | 137c |
| Scroll of Wisdom | $$$ | 433 | 0.2c | 100c |
| Prismatic Catalyst | $$$ | 1 | 84c | 84c |
| Chromatic Orb | $$$ | 16 | 4.3c | 68c |

Wealth panel: `23d`. Breakdown cells: `13d, 1.6d, 126c, 74c, 3.1d, 1.2d, 101c, 46c, 2.3d, 340c, 99c, 41c`. Some screenshot values are rounded or truncated, so tests for rows with `≈` assert formatting of the *given* values, not recomputation.

## 7. Data sources and modes

`--game poe1|poe2` (default `poe1`) · `--source mock|poe1|live` (default `live`) · `--league <name>` · `--inject-fault <kind>` · `--demo-history 30d` · `--no-site-sync`

| Source | Stash items | Prices | Purpose |
|---|---|---|---|
| `mock` | Seeded generator (`--seed`), realistic tabs/categories/quantities that drift over time | Generated rates | Default dev/test; fully offline; deterministic |
| `poe1` | Fixture stash (checked in, synthetic) or, if the user has PoE1 stashes synced on Wealthy Exile, the live provider pointed at PoE1 | Real poe.ninja **PoE1** economy data (cached on disk) | Exercises real price parsing and a real-shaped pipeline before PoE2 data exists |
| `live` | Wealthy Exile provider (port of the logic in `reference/poe-flip-lab`) | poe.ninja PoE2 economy (`https://poe.ninja/poe2/economy/forbiddenrites/currency`; find the underlying JSON endpoint and record it in `api-notes.md`) | Real use after 11 December |

`--demo-history 30d` backfills 30 days of mock snapshots (a snapshot every ~30 min with realistic growth and a few drops) so every chart and range can be seen immediately.

**Reference implementation.** `reference/poe-flip-lab` is a TypeScript project that already talks to Wealthy Exile and poe.ninja (commit `45478df`). Read it **before designing anything**; do not build it into this project. What is known from that commit (verify, do not assume): Wealthy Exile is a Next.js site; the existing code reads the stash table HTML, discovers a server-action ID by scanning the site's JavaScript chunks for `syncUser`/`syncTabs`, calls it to trigger a sync, parses the streamed response (`0:{...}` / `1:{...}` lines), and decodes serialized items shaped like `{quantity, tabID, price:{icon, name, value, category}}`. Authentication is not visible in that commit; find out how it is done in the repo and write it down.

**Storage.** SQLite file in the platform data dir. Tables: `snapshots(id, taken_at, game, league, divine_rate_chaos)`, `snapshot_items(snapshot_id, name, tab, category, quantity, unit_price_chaos, icon_url)`. Migrations are versioned. Icons cached on disk by URL hash.

## 8. Milestones and gates

Stop after each gate, report, and wait (see `AGENTS.md`). Paste proof into `docs/evidence/M<n>.md`.

**M0 — Recon and plan (no app code).**
Read `reference/poe-flip-lab` fully. Write `docs/api-notes.md` (every endpoint, auth method, request/response shape, rate limits; each fact tagged with its source or `UNVERIFIED`), `docs/PROGRESS.md` (plan), `docs/OPEN_QUESTIONS.md`. List exactly which fixtures you need the user to capture.
*Gate:* the three docs exist; every external API the app needs is described or listed as unknown; a list of requested fixtures is presented.

**M1 — Skeleton and core domain.**
`cargo new` library+binary, Makefile, `money` module, `model`, `Clock`, `MockProvider`, CLI flags. Terminal guard and panic hook.
*Gate:* `make check` green; `tests/format.rs` asserts all golden examples; `cargo run -- --source mock --dump` prints a plain-text table of mock items and exits (proves the core works before any UI).

**M2 — Storage and aggregation.**
SQLite store, snapshot writing, range queries, divines/hour, breakdown, `--demo-history`.
*Gate:* tests over a fake 30-day timeline prove Lifetime/1D/7D/30D totals and rates are correct to a stated tolerance, including `n/a` for <2 snapshots, negative deltas, and a rate change between snapshots.

**M3 — Static UI.**
Render every panel from mock data. Responsive layout. Too-small screen.
*Gate:* `insta` snapshots at 110×100, 100×60, 130×90, 60×20, all reviewed; `make demo` visibly shows all panels (capture via tmux into `docs/evidence/M3-screen.txt`).

**M4 — Interaction.**
Hit-test registry, mouse + keyboard for every control in section 5, sorting, scrolling, search, filters, tab chips, checkboxes, range and mode toggles.
*Gate:* input tests for every control (click and keyboard path); wheel scroll test; no-op click tests; e2e script proves at least: click `7D`, click a header to sort, click a tab chip, scroll, and screen captures show each change.

**M5 — Sync and error handling.**
Background sync task, Sync button, spinner, min interval, backoff, `--inject-fault`, all error/degraded states from section 5.
*Gate:* every fault kind has a test and a screen capture showing the readable error with last good data still on screen; UI stays responsive during a deliberately slow mock sync (test asserts events are processed while syncing).

**M6 — Real providers.**
`PoeNinjaProvider` (PoE1 and PoE2), `WealthyExileProvider` (port), recorded fixtures, `wiremock` flow tests, `--source poe1`, config/credential loading, `make live-smoke`.
*Gate:* contract tests pass on recorded fixtures; wiremock tests cover 401/429/500/timeout/malformed/empty/partial; `--source poe1` runs the full app on real poe.ninja PoE1 prices (evidence: screen capture + cache file listing). Live PoE2 smoke test is attempted only if the user supplies credentials and the endpoint exists; otherwise recorded as "blocked: API not released" with the exact error observed.

**M7 — Icons, polish, handover.**
Ask which terminal the user uses. If it supports a graphics protocol (kitty, WezTerm, foot/sixel, iTerm2), add icons with `ratatui-image`, fetched lazily and cached, never blocking the UI. Otherwise use a one-character colored glyph per category. Icons must be switchable off (`--no-icons`) and detected automatically. Write `README.md` (install, config, credentials, flags, mouse/keys, how to test, how to switch to live PoE2).
*Gate:* `make check` and `make e2e` green on a clean checkout; `docs/EVIDENCE.md` complete; README quick-start verified by following it literally.

## 9. Acceptance checklist (reference IDs in `EVIDENCE.md`)

- **A1** Runs in a terminal and fits 110×100 with no overlap or truncation of the panels.
- **A2** Adapts to 100×60 and 130×90; shows a clear message below the minimum size.
- **A3** Mouse: click toggles, ranges, tab chips, headers, checkboxes, Sync, Search, Filters; wheel scrolls the table.
- **A4** Keyboard equivalent exists for every mouse action.
- **A5** Wealth total, divines/hour for Lifetime/1D/7D/30D, correct on the fake timeline.
- **A6** Breakdown groups by category, in divines and percentage.
- **A7** Table shows name (+icon or glyph), tab, quantity, unit price, total; sorting, search, filters work.
- **A8** Formatting matches all golden examples.
- **A9** Sync button works, is non-blocking, rate-limited, and shows success/failure.
- **A10** All fault kinds produce a readable error without losing the last good data.
- **A11** `--source mock` and `--source poe1` run offline-capable/dev flows; `--source live` fails clearly when PoE2 APIs are unavailable.
- **A12** Terminal is always restored, including after a panic.
- **A13** No secrets in repo, logs, or fixtures.
- **A14** `make check` and `make e2e` green; every requirement has evidence in `docs/EVIDENCE.md`.

## 10. Final report format

When all milestones are done, deliver: (1) the filled `docs/EVIDENCE.md`; (2) a list of anything unverified or blocked, with the reason; (3) the exact steps for the user to switch from `--source poe1` to `--source live` on 11 December.
