# PROGRESS — stash-tui

Last updated: 2026-11-04 (Milestone 3 complete, waiting for approval before M4).

Read order: `AGENTS.md` → `docs/SPEC.md` → this file → `docs/api-notes.md`.

---

## Status at a glance

| Milestone | State | Evidence |
|---|---|---|
| M0 Recon and plan | done | `docs/evidence/M0.md`, `docs/api-notes.md` |
| M1 Skeleton and core domain | done (`8b429de`) | `docs/evidence/M1.md` |
| M2 Storage and aggregation | done (`919a0ee`) | `docs/evidence/M2.md` |
| M2.1 Range anchor / min span / v2 totals | done (`8bbe5fc`) | `docs/evidence/M2.1.md` |
| M3 Static UI | **done, awaiting approval** | `docs/evidence/M3.md`, snapshots, tmux captures |
| M4 Interaction | not started | — |
| M5 Sync and error handling | not started | — |
| M6 Real providers | not started (fixtures deferred to the user) | — |
| M7 Icons, polish, handover | not started | — |

`make check` green: **107 tests**, 0 failed. `make e2e` green, including real tmux captures.

---

## What exists now (through M3)

| Area | Modules |
|---|---|
| money / model / clock | `money.rs`, `model.rs`, `clock.rs` |
| providers | `providers/mod.rs`, `mock.rs`, `fixture.rs` (`--source poe1` works offline) |
| storage / aggregation | `store.rs` (schema v2), `aggregate.rs` (now-anchored, 15-min minimum rate span) |
| demo | `demo.rs` (30-minute aligned backfill) |
| state / rendering | `app.rs`, `ui.rs`, `hit.rs`, `text.rs`, `timefmt.rs`, `tui.rs` |
| shell | `main.rs`, `cli.rs`, `terminal.rs`, `logging.rs`, `dump.rs` |

### M3 decisions

1. **Minimum terminal is 50×30**, not 80×30, because the user's real terminal is 53×116 and must
   render. 60×20 still shows the clear "terminal too small" screen. (The SPEC says "below about
   80×30"; this is the approved exception.)
2. **`53 x 116` is interpreted as columns × rows**, matching the SPEC's 110×100 convention. If it was
   rows × columns, a 116×53 snapshot will be added.
3. **Non-colour state markers**: selected toggles use `[...]`, the selected tab uses `▸`, sort uses
   `▲`/`▼`, checkboxes use `[x]/[ ]/[-]`. Colour is decoration only.
4. **Truncation uses `unicode-width`** for names, categories, tab chips and the status bar. Wide
   characters are never split; combining marks count as zero columns.
5. **Hit-test rects are registered now**: toggles, tabs, headers, checkboxes, search, filters, Sync,
   snapshot rows. M4 only has to translate events into `Action`.
6. **The `poe1` source is now the screenshot-derived fixture** (rate 394c) and works offline. It
   refuses `--game poe2`.
7. **Snapshot chart history is synthetic** in the insta fixture state (daily series ending at the
   fixture total). A real `--source poe1` run with one snapshot correctly shows `n/a`; the tmux
   capture records that.
8. **Chart** uses ratatui's `Chart` with a line dataset, date labels from the small UTC helper, and
   the same 15-minute minimum for hourly values.
9. **`make demo`** was captured literally in tmux at 110×100 into `docs/evidence/M3-screen.txt`.

### Snapshot review notes

While reviewing the first renders I fixed: the header checkbox showed `[ ]` even when all rows were
included; breakdown cells ran together without gaps and without padding; the quantity column clipped
`27,544` at 53 columns; selected-state markers and status identity were missing. The current
snapshots are in `tests/snapshots/` (9 files) and reviewed by eye.

---

## M4 plan (next)

- Implement `update(&mut AppState, Action)` with no I/O; wire `input.rs` (KeyEvent/MouseEvent →
  Action) through the hit registry.
- Mouse: click toggles, ranges, breakdown mode, view toggle, tab chips, headers (sort cycle), header
  checkbox (all), row checkboxes, Sync, Search, Filters; wheel over the table.
- Keyboard equivalent for every control (range keys, mode keys, tab cycling, header focus/sort,
  space toggles, `/` search, `f` filters, `s` sync, PageUp/PageDown).
- Sorting cycle default → reversed → next column; search typing with backspace/Esc; filter popup
  (min total, category, tab); snapshot selection read-only.
- Tab/search/filter selection must recompute the wealth panel and breakdown from the visible items
  (the M2 summaries are stash-wide; add a selection-aware aggregation path).
- Input tests for every control and no-op clicks; e2e captures each change (7D, sort, tab, scroll).

## M5 plan

- Background sync task + channel; spinner; 60 s `/stash` read throttle; 5 min real-sync POST throttle;
  auto-sync off (min 5 min); exponential backoff on 429/5xx; no auth retries.
- All fault kinds (`auth|ratelimit|timeout|malformed|partial`) and degraded states with last good
  data kept.

## M6 plan

- `PoeNinjaProvider` (PoE 1 + 2, 5-min cache/ETag), `WealthyExileProvider` port, redacted fixtures,
  wiremock flows, name matching (level/quality/corrupted, variants by listing count), credentials
  `0600`, `make live-smoke`. Do not read `/tmp/opencode/we-capture` until the user says the capture
  is ready and redacted.

## M7 plan

- Terminal/icon question; icons only if supported; constant-prices figure; README; final evidence.
- **Retention / downsampling**: prune or downsample old snapshots so the DB does not grow without
  bound (every sync adds a snapshot; item rows dominate). Decide the window (e.g. 30 days full,
  daily rollups beyond) and add a migration/tool. Range queries already use precomputed totals;
  keep that invariant when downsampling.

---

## Risks / watch list

- **Selection-aware aggregation** is the main M4 design point: the wealth panel must follow tab /
  search / filters, while the stored summaries are stash-wide.
- **Colours** are parsed from provider hex; text captures cannot prove them. Non-colour markers are
  the contract.
- **Site drift** and **PoE 2 on Wealthy Exile** remain open for M6.
- **The 53×116 assumption** should be confirmed by the user (columns × rows).

## Next action

**Stop and report.** Waiting for approval before Milestone 4.
