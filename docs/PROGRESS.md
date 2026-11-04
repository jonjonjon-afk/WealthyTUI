# PROGRESS — stash-tui

Last updated: 2026-11-04 (Milestone 0 complete, waiting for approval before M1).

Read order: `AGENTS.md` → `docs/SPEC.md` → this file → `docs/api-notes.md`.

---

## Status at a glance

| Milestone | State | Evidence |
|---|---|---|
| M0 Recon and plan | **done, awaiting approval** | `docs/evidence/M0.md`, `docs/api-notes.md` |
| M1 Skeleton and core domain | not started | — |
| M2 Storage and aggregation | not started | — |
| M3 Static UI | not started | — |
| M4 Interaction | not started | — |
| M5 Sync and error handling | not started | — |
| M6 Real providers | not started | — |
| M7 Icons, polish, handover | not started | — |

**No app code exists yet.** Nothing in this file claims that the app works.

---

## M0 goal (one sentence)

Read the reference implementation, verify what is knowable about the Wealthy Exile and poe.ninja
APIs without credentials, and write the three planning documents plus an explicit fixture request.

## M0 plan / what was done

- [x] Read `AGENTS.md` and `docs/SPEC.md` in full.
- [x] The reference repo was **not** at `reference/poe-flip-lab`, so I cloned
      `https://github.com/lksvn/poe-flip-lab` and checked out the pinned commit
      `45478dfd2980d17a71105f63472df13c2b1c5c37` (“fix: update Wealthy Exile stash sync integration”).
      It is a nested git checkout; `reference/` must be gitignored in M1.
- [x] Read the backend (`server/providers/*.ts`, `server/scheduler.ts`, `server/database.ts`,
      `server/types.ts`, `server/env.ts`, `server/index.ts`), the tests, the wiki docs, and the
      wealth-chart model. Ran the reference's own test suite (21/21 pass) to confirm the parser logic
      I am porting is actually green at that commit.
- [x] Verified poe.ninja endpoints live: leagues, exchange overview, item overview, both games.
      Recorded exact fields, units, and the divine-rate derivation in `docs/api-notes.md`.
- [x] Verified Wealthy Exile's unauthenticated behaviour and discovered the real auth mechanism
      (official PoE OAuth → `session` cookie), which the SPEC flagged as unknown.
- [x] Wrote `docs/api-notes.md`, `docs/OPEN_QUESTIONS.md`, this file, `docs/EVIDENCE.md`,
      `docs/evidence/M0.md` and a re-runnable recon script `docs/evidence/m0-recon.sh`.
- [x] Renamed the documentation directory `Docs/` → `docs/` so it matches every path in AGENTS/SPEC
      (content unchanged; see OPEN_QUESTIONS Q1).

### M0 findings that change the plan

1. **Wealthy Exile auth is GGG OAuth.** `/stash` → 307 `/login` → 307
   `pathofexile.com/oauth/authorize?client_id=wealthyexile…` with scopes for stashes. We will reuse
   the resulting browser `session` cookie; we will not implement OAuth.
2. **The legacy `/api/stash` JSON route is 404.** Everything must go through the HTML page.
3. **poe.ninja now has a documented API.** No more guessing: exchange overview for currency +
   divine rate in both games, item overview for items. PoE 2 has no stash-currency endpoint.
4. **Divine rate is derivable without a second request**: PoE 2 `core.rates.chaos` (divine primary),
   PoE 1 divine line `primaryValue` (chaos primary). Today: 9.61c and 394.2c.
5. **League ids are not URL slugs**: `Forbidden Rites`, not `forbiddenrites`.
6. **poe.ninja has an outlier problem**: one `listingCount: 1` unique at 44,485,000 divine. Needs a
   sanity filter in the price layer, otherwise one item can dominate the wealth total.
7. **Tab names/colours are not in the flight payload** the reference parses; only `tabID` is. We need
   a fixture to find where the site keeps tabs. This is the main reason M6 is blocked on the user.

---

## M1 plan (next, after approval)

- `cargo new --lib stash_tui` + binary in the same package; commit `Cargo.lock`.
- Modules: `money`, `model`, `clock`, `providers` (trait + `MockProvider`), `app`, `ui`, `input`.
- `money` with the SPEC §6 rules and all golden examples in `tests/format.rs`.
- `Clock` trait; `SystemClock` + `FakeClock` for tests.
- `clap` flags: `--game`, `--source`, `--league`, `--seed`, `--demo-history`, `--inject-fault`, `--dump`.
- Terminal guard + panic hook (`ratatui`/`crossterm`), logging to file via `tracing-appender`.
- Makefile targets: `check`, `demo`, `e2e`, `live-smoke`.
- Gate: `make check` green, golden tests pass, `cargo run -- --source mock --dump` prints the table.

## M2 plan

- rusqlite schema + versioned migrations (`snapshots`, `snapshot_items`, and a proposed
  `snapshot_tabs` for colours — OPEN_QUESTIONS Q4).
- Snapshot write path, range queries (Lifetime/1D/7D/30D), `d/h` = `(last−first) ÷ hours` in divines
  using each snapshot's own rate, `n/a` for <2 snapshots, negative deltas allowed.
- Breakdown (top 11 + Other), percentage mode.
- `--demo-history 30d` backfill with a fake clock.

## M3 plan

- Layout that adapts from 100×60 to 160×120; too-small screen below 80×30.
- Panels: wealth (number, chart, Total/Hourly, range), breakdown (4×3), tab chips (wrapping),
  toolbar (search/filters/sync/status), table, status bar.
- `insta` snapshots at 110×100, 100×60, 130×90, 60×20; review by eye.

## M4 plan

- Hit-test registry filled during render; mouse → topmost `(Rect, Action)`.
- Keyboard equivalent for every control; wheel + PageUp/PageDown; header sort cycling; search;
  filter popup; tab chips; row + header checkboxes; snapshots view.
- Input tests for every control, no-op clicks, wheel over table; e2e tmux script.

## M5 plan

- Background sync task + channel; spinner; 60 s read throttle; 5 min real-sync cooldown; backoff.
- Error surface: expired session, 429, 5xx, timeout, malformed, empty, partial tabs, stale marker.
- `--inject-fault auth|ratelimit|timeout|malformed|partial` on the mock source.
- Tests assert events are processed while a deliberately slow sync runs.

## M6 plan

- `PoeNinjaProvider` (PoE1 + PoE2) with 5-minute disk cache, ETag, sequential/limited concurrency.
- `WealthyExileProvider` port, quarantined, typed errors; redacted fixtures + `wiremock` flows
  (401/429/500/timeout/malformed/empty/partial).
- `Poe1FixtureProvider` (synthetic stash + real PoE 1 prices); config/credential loading (0600).
- `make live-smoke` (`cargo test -- --ignored`).
- Gate: fixtures pass; `--source poe1` runs on real PoE 1 prices; PoE 2 live is blocked with the exact
  observed error unless credentials + endpoints exist.

## M7 plan

- Ask which terminal (icons protocol); `ratatui-image` only if supported; `--no-icons`.
- README verified literally; final `docs/EVIDENCE.md`.

---

## Decisions taken in M0 (please ratify)

| # | Decision | Rationale |
|---|---|---|
| D1 | Reuse the browser `session` cookie; do not implement OAuth | out of scope, needs a registered GGG client; cookie is what the reference uses |
| D2 | poe.ninja exchange overview is the divine-rate source | works for both games; matches the golden `394c` |
| D3 | Wealthy Exile supplies quantity/tab/category/fallback price; poe.ninja supplies prices/rate | matches the provider split in AGENTS |
| D4 | Accept league ids and slug-normalised ids; default to `leagues[0]` | API ids are not URL slugs |
| D5 | Ignore single-listing extreme prices, fall back to the stash price | observed 44M-divine outlier |
| D6 | Add `snapshot_tabs` for colour/order | SPEC schema cannot render coloured chips |
| D7 | Read `/stash` at most every 60 s; trigger a real sync at most every 5 min | SPEC/AGENTS vs reference/upstream politeness |

## Risks / watch list

- **Site drift**: the whole live path is unofficial. Every parser gets a recorded fixture so a change
  is one failing test, not a crash.
- **PoE 2 on Wealthy Exile is unconfirmed.** If it does not exist, `--source live --game poe2` must
  fail with a clear message (A11) and the mock/PoE 1 paths carry the demo.
- **Large responses**: PoE 1 `SkillGem` is 2.8 MB / 5,410 lines; cache and parse once, not per sync.
- **Tab data** is the one hole that needs a real capture before M6.
- **Spec vs screenshot**: the screenshot has a vertical tab sidebar; the SPEC requires a wrapping
  horizontal chip row. SPEC wins (see OPEN_QUESTIONS Q11).

## Next action

**Stop and wait for the user.** Need: approval of M0, answers to Q1–Q11, and fixtures F1–F6
(`docs/OPEN_QUESTIONS.md`).
