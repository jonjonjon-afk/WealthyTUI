# PROGRESS — stash-tui

Last updated: 2026-11-04 (Milestone 1 complete, waiting for approval before M2).

Read order: `AGENTS.md` → `docs/SPEC.md` → this file → `docs/api-notes.md`.

---

## Status at a glance

| Milestone | State | Evidence |
|---|---|---|
| M0 Recon and plan | done | `docs/evidence/M0.md`, `docs/api-notes.md` |
| M1 Skeleton and core domain | **done, awaiting approval** | `docs/evidence/M1.md` (commit `8b429de`) |
| M2 Storage and aggregation | not started | — |
| M3 Static UI | not started | — |
| M4 Interaction | not started | — |
| M5 Sync and error handling | not started | — |
| M6 Real providers | not started (fixtures deferred by the user) | — |
| M7 Icons, polish, handover | not started | — |

`make check` is green (38 tests). `make e2e` is green (dump + PTY terminal-restore checks).

---

## M1 — what exists now

| Module | Purpose |
|---|---|
| `src/money.rs` | the only place money is converted/formatted (SPEC §6 + golden rules) |
| `src/model.rs` | `Game`, `Source`, `StashItem`, `StashTab`, `StashData`, `PriceData`, `Snapshot`, `Timestamp` |
| `src/clock.rs` | `Clock` trait, `SystemClock`, `FakeClock` |
| `src/providers/mod.rs` | `StashProvider` / `PriceProvider` traits, `LoadRequest`, typed `ProviderError`, runtime selection |
| `src/providers/mock.rs` | seeded, deterministic mock stash + rate, drift by hour |
| `src/cli.rs` | all SPEC §7 flags; `--source poe1|live` currently fail with a typed M6 error |
| `src/logging.rs` | `tracing` file logging under the platform data dir (never stdout) |
| `src/terminal.rs` | ratatui init, mouse capture, drop guard, panic hook |
| `src/stub_ui.rs` | temporary M1 smoke screen (replaced in M3); debug-only panic test hook |
| `src/dump.rs` | `--dump` plain-text table |
| `src/main.rs` | wiring only |

Tests: 31 unit + 3 binary (`tests/cli_dump.rs`) + 4 golden (`tests/format.rs`).

### Findings / decisions made while building M1

1. **Exactly one divine renders as chaos.** The golden row `Thunderstorm - 20/0 | 394c | 394c` is
   exactly 1.0 divine at the implied 394c rate, so SPEC §6 (“the screenshot examples win”) forces the
   divine branch to be `> 1.0`, not `>= 1.0`. Pinned by a named test and documented in `money.rs`.
2. **Divine Orb is the rate anchor in mock data.** Its unit price is exactly the game rate (no
   drift), so its displayed unit is chaos (`9.6c` at a 9.61c rate) but its total is `Nd`. That is the
   same rule as the screenshot, not a bug.
3. **Mock prices are defined as a fraction of one divine**, then multiplied by the game rate, so the
   same catalogue is plausible in PoE 1 and PoE 2.
4. **`--source poe1`/`live` fail loudly in M1** instead of falling back to mock data (A11 spirit).
5. **`tracing-subscriber` was added** as the formatter/`EnvFilter` companion to `tracing` +
   `tracing-appender`. It is not a stack swap; `tracing` cannot log to a file without a subscriber.
6. **No tmux in this environment**, so the PTY fallback allowed by AGENTS.md is implemented in
   `scripts/pty_smoke.py` with the Python standard library (no new Rust dependencies). It proves
   alternate-screen and mouse-capture enter/leave on normal quit and on panic (exit 101).
7. **The user's screenshot is gitignored** because it shows personal tab names; the golden values are
   encoded in tests instead.
8. **Q5 note honoured:** golden tests use the values from the screenshot, not poe.ninja prices.

### Gate evidence

See `docs/evidence/M1.md`: full `make check` output, the 38 test results, the dump output, the
`--source live` failure, the CLI help and the PTY restore check.

---

## M2 plan (next)

- `rusqlite` (bundled) store in the platform data dir; versioned migrations.
- Tables: `snapshots(id, taken_at, game, league, divine_rate_chaos)`,
  `snapshot_items(snapshot_id, name, tab, category, quantity, unit_price_chaos, icon_url)`, plus the
  approved `snapshot_tabs(snapshot_id, tab_id, name, colour, position, item_count)`.
- Write snapshots from mock data; read the latest; range queries.
- Aggregation: total, Lifetime/1D/7D/30D, `d/h = (last − first) ÷ hours` using each snapshot's own
  rate; `n/a` for < 2 snapshots; negative deltas allowed; rate-change test.
- Breakdown: top 11 categories + Other, value order, percentage mode.
- `--demo-history 30d` backfill on a fake clock (~30 min cadence).
- Gate: tests over a fake 30-day timeline prove all ranges and rates; `n/a`, negative deltas and a
  rate change are covered.

## M3 plan

- Static UI from mock data, responsive layout, too-small screen (< 80×30).
- `insta` snapshots at 110×100, 100×60, 130×90, 60×20, reviewed by eye.
- `make demo` capture via the PTY harness (tmux when available).

## M4 plan

- Hit-test registry; mouse + keyboard for every control; sorting, scrolling, search, filters, tab
  chips, checkboxes, range/mode toggles; snapshots view.
- Input tests for every control, no-op clicks, wheel; e2e captures each change.

## M5 plan

- Background sync task + channel; spinner; **60 s between `/stash` reads, 5 min between real sync
  POSTs, auto-sync off with 5 min minimum, exponential backoff on 429/5xx, no retry on auth errors**
  (approved; AGENTS.md updated).
- Sync button: always reads if >= 60 s; only POSTs if >= 5 min.
- All fault kinds + degraded states; slow-sync responsiveness test.

## M6 plan

- `PoeNinjaProvider` (PoE 1 + PoE 2) with 5-minute disk cache + ETag; limited concurrency.
- `WealthyExileProvider` port, quarantined, typed errors; redacted fixtures + wiremock flows.
- Name matching v1: one representative price per name; parse ` - L/Q` and `co`, match exact
  level/quality/corrupted first, then name-only with a warning; variants pick highest `listingCount`.
- `snapshot_tabs` degraded mode: tabID only, no colour.
- `Poe1FixtureProvider`; config/credential loading (0600); `make live-smoke`.
- Live PoE 2 blocked with the exact observed error if Wealthy Exile has no PoE 2 stash (Q3).

## M7 plan

- Ask about the terminal first; icons only if supported; `--no-icons`.
- Constant-prices figure (deferred from M2), README verified literally, final `EVIDENCE.md`.

---

## Risks / watch list

- **Site drift**: all live parsing is unofficial and will be fixture-covered.
- **PoE 2 on Wealthy Exile is still unconfirmed**; the typed error path must stay honest.
- **Large response**: PoE 1 `SkillGem` is 2.8 MB / 5,410 lines; cache and parse once.
- **Tab data**: M6 needs the authenticated HTML before coloured chips/per-row tabs can be real.
- **Spec vs screenshot**: follow the SPEC's horizontal tab chips (approved).

## Next action

**Stop and report.** Waiting for approval before Milestone 2.
