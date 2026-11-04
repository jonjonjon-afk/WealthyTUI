# PROGRESS — stash-tui

Last updated: 2026-11-04 (Milestone 2.1 complete; Milestone 3 in progress).

Read order: `AGENTS.md` → `docs/SPEC.md` → this file → `docs/api-notes.md`.

---

## Status at a glance

| Milestone | State | Evidence |
|---|---|---|
| M0 Recon and plan | done | `docs/evidence/M0.md`, `docs/api-notes.md` |
| M1 Skeleton and core domain | done (`8b429de`) | `docs/evidence/M1.md` |
| M2 Storage and aggregation | done | `docs/evidence/M2.md` |
| M2.1 Range anchor, min span, v2 totals | **done** | `docs/evidence/M2.1.md` |
| M3 Static UI | in progress | — |
| M4 Interaction | not started | — |
| M5 Sync and error handling | not started | — |
| M6 Real providers | not started (fixtures deferred by the user) | — |
| M7 Icons, polish, handover | not started | — |

`make check` green: **79 tests**, 0 failed. `make e2e` green. `--dump` writes a real SQLite snapshot
and prints the four range summaries.

---

## M2 — what exists now

| Module | Purpose |
|---|---|
| `src/paths.rs` | one DB per source (`mock.sqlite3`, `poe1.sqlite3`, `live.sqlite3`) + `--db` override |
| `src/store.rs` | rusqlite (bundled), versioned migrations, snapshot write/read, points query |
| `src/aggregate.rs` | Lifetime/1D/7D/30D, each snapshot at its own rate, breakdown top 11 + Other |
| `src/demo.rs` | `--demo-history` backfill on aligned 30-minute steps |
| `src/dump.rs` | table + database path + range summaries |
| `src/main.rs` | provider → optional demo backfill → save snapshot → ranges → dump/TUI |

Schema v2 (`PRAGMA user_version = 2`):

- `snapshots(id, taken_at, game, league, divine_rate_chaos, total_chaos)` with
  `UNIQUE(taken_at, game, league)`;
- `snapshot_items(snapshot_id, name, tab, category, quantity, unit_price_chaos, icon_url)`;
- `snapshot_tabs(snapshot_id, tab_id, name, colour, position, item_count, total_chaos)`;
- indexes on `(game, league, taken_at)` and the child tables;
- range/chart queries read `snapshots.total_chaos` only (no item sums).

### Decisions made in M2

1. **Duplicate timestamps replace the snapshot atomically** (delete header, cascade children,
   re-insert). Out-of-order inserts are fine: reads always `ORDER BY taken_at`.
2. **Ranges are anchored at the latest snapshot**, with an inclusive lower bound. This keeps 1D/7D/30D
   meaningful when the data is stale, and makes the boundary rule testable.
3. **Every snapshot keeps its own divine rate**; aggregation converts each point with that rate and
   never recomputes old points.
4. **`--demo-history` is deterministic and idempotent**: timestamps snap down to the 30-minute grid,
   historical quantities scale 65 %→100 % and prices 90 %→100 %, with a few deterministic drops.
   Divine/Chaos orbs keep their fixed prices. Re-running in the same slot replaces the same rows.
5. **`--dump` writes a snapshot** (it is a read + observation, like the future Sync button). This is
   how the gate proves storage end-to-end.
6. **Data isolation is structural, not disciplinary**: the path is derived from `--source`, the
   provider is built *before* the DB is opened (so a failed live run creates nothing), and
   integration tests run the binary with a private `XDG_DATA_HOME`.
7. **The divine boundary is a named epsilon**: `money::DIVINE_DISPLAY_EPSILON = 1e-9`,
   display in divines only when `value > rate * (1 + epsilon)`; tests cover below/inside/outside and
   exact 1.0.
8. **`STASH_TUI_TEST_PANIC` is debug-only**; `grep` evidence shows it is absent from the release
   binary (M2 evidence §6).
9. **Per-item quantity and unit price are stored now** so the "at constant prices" figure needs no
   schema change; it is not rendered yet (approved).

### M2.1 follow-up (done)

1. Ranges are anchored at `clock.now()`; a stale window is `n/a` (tested with a clock 3 days after
   the last snapshot).
2. `MIN_RATE_SPAN_MS = 15 min`: shorter spans show the total but `n/a` for d/h (tested both sides).
3. Schema v2: `snapshots.total_chaos` and `snapshot_tabs.total_chaos`, backfilled from v1; the query
   plan proves range queries never touch `snapshot_items`.
4. A hand-computed 45+ day test asserts literal constants and shows Lifetime ≠ 30D.

### Gate evidence

`docs/evidence/M2.md` and `docs/evidence/M2.1.md`: full `make check` output (79 tests), the 1e-9 tolerance, the SQLite queries
(1,441 snapshots / 40,348 item rows / 11,528 tab rows), the n/a and 30-day range output, the
`--mock-divine-rate 394` output, the data-isolation run, and the release-binary grep.

---

## M3 plan (next)

- Ask/confirm tmux is installed. Screen captures must be **rendered content**, not escape-sequence
  checks (user note, M2 approval).
- Real UI: wealth panel (big number, Total/Hourly toggle, Lifetime/1D/7D/30D, chart), breakdown
  (4×3 cells, divines/percentage), tab chips (horizontal wrapping), toolbar (search/filters/sync/
  status), table (checkbox, name, tab, qty, price, total), status bar.
- Responsive layout: 110×100 primary; 100×60 and 130×90; clear "terminal too small" below 80×30.
- `insta` snapshots at 110×100, 100×60, 130×90, 60×20, reviewed by eye.
- `make demo` drives `--demo-history 30d`, captured via tmux into `docs/evidence/M3-screen.txt`.
- Range selection should use the M2 aggregation as-is; no new money formatting outside `money`.

## M4 plan

- Hit-test registry, mouse + keyboard for every control, sorting/scrolling/search/filters, snapshots
  view, e2e captures each change.

## M5 plan

- Background sync + channel, spinner, 60 s read / 5 min real-sync throttle, auto-sync off,
  exponential backoff, no auth retries, all fault kinds and degraded states.

## M6 plan

- `PoeNinjaProvider` (PoE 1 + PoE 2, 5-minute cache + ETag), `WealthyExileProvider` port,
  redacted fixtures + wiremock, name matching (level/quality/corrupted first), config/credentials
  0600, `make live-smoke`. Fixtures are still deferred; do not read `/tmp/opencode/we-capture`.

## M7 plan

- Terminal question first; icons only if supported; constant-prices figure; README; final evidence.
- **Retention / downsampling**: prune or downsample old snapshots so the database does not grow
  without bound (every sync adds a snapshot; item rows dominate). Decide the retention window (e.g.
  keep 30 days full, daily rollups beyond) and add a migration/tool. To-do, not yet designed.
- Range queries already use precomputed totals; keep it that way when downsampling.

---

## Risks / watch list

- **Chart rendering without a date crate**: M3 needs axis labels; either implement a small UTC
  civil-date helper or ask before adding a dependency.
- **UI money formatting**: everything must go through `money`; percentages are not money and get
  their own formatter in `ui`.
- **Site drift** and **PoE 2 on Wealthy Exile** remain open for M6.
- **Demo realism**: growth is synthetic scaling, clearly labelled; not market history.

## Next action

**Stop and report.** Waiting for approval before Milestone 3 (and for tmux to be installed).
