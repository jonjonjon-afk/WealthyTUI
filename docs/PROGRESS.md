# PROGRESS — stash-tui

Last updated: 2026-11-05 (M6.1 complete; awaiting approval before M7).

Read order: `AGENTS.md` → `docs/SPEC.md` → this file → `docs/api-notes.md`.

---

## Status at a glance

| Milestone | State | Evidence |
|---|---|---|
| M0 Recon and plan | done | `docs/evidence/M0.md`, `docs/api-notes.md` |
| M1 Skeleton and core domain | done (`8b429de`) | `docs/evidence/M1.md` |
| M2 Storage and aggregation | done (`919a0ee`) | `docs/evidence/M2.md` |
| M2.1 Range anchor / min span / v2 totals | done (`8bbe5fc`) | `docs/evidence/M2.1.md` |
| M3 Static UI | done | `docs/evidence/M3.md`, snapshots, tmux captures |
| M4 Interaction | done | `docs/evidence/M4.md`, mouse e2e captures |
| M4.1 Drill-in and review fixes | done | `docs/evidence/M4.1.md` |
| M5 Sync, errors, integrity | done | `docs/evidence/M5.md`, faults, `docs/ERRORS.md` |
| M5.1 Suspicious retry + credentials | **done** | `docs/evidence/M5.1.md` |
| M6 Real providers | **done; live-auth checks unverified** | `docs/evidence/M6.md` |
| M6.1 Cookie file, auth check, snapshot semantics | **done** | `docs/evidence/M6.1.md` |
| M7 Icons, polish, handover | not started | — |

`make check` green: **222 tests**, 0 failed, 1 manual/ignored real-capture replay. `make e2e` green, including real mouse interactions and six fault captures.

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
5. **Hit-test rects are registered during render**: toggles, tabs, headers, checkboxes, search,
   filters, Sync, snapshot rows. M4 translates events into `Action` through this registry.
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
snapshots are in `tests/snapshots/` and reviewed by eye.

## M4 — interaction and review fixes

Implemented `input.rs` (events → `Action`) and `app::update` (pure state transitions), with all
controls mouse- and keyboard-reachable, a filter popup, row cursor/checkboxes, scroll, snapshot-row
selection, and status/error/stale rendering.

Review fixes:

1. Breakdown: all categories up to 12; above 12, top 11 + Other. Tests at 11, 12, 13; cell values sum
   to the total within **1e-9 chaos**.
2. Short category labels (`Div. Cards`, `Uniq. Armour`, `Uniq. Weapons`, …) with uniqueness tests.
3. Mock tabs are synthetic (`Currency Stash`, `Gem Stash`, …); the screenshot fixture keeps the real
   names on purpose.
4. Sort ties always break by name ascending; tested in both directions.
5. Six non-default 110×100 insta snapshots: hourly, percentage, snapshots view, filters popup, stale
   marker, error-with-last-good-data.

Selection-aware wealth: the big number/breakdown/table follow tab, search, filters and checkbox
exclusions. d/h and the chart use per-tab history from `snapshot_tabs`; when an arbitrary filter is
active the UI marks the d/h as `filtered` because history is not stored per category/search.

## M4.1 — drill-in and review fixes (done)

- **Snapshot drill-in** from SQLite: selecting a row loads that snapshot's items/tabs/rate and shows
  the read-only banner, historical wealth/breakdown/table/chips, `[Sync disabled]`, and
  `[◀ Live]` + `Esc`/`l` to return.
- Real tmux before/after captures and unified diffs for checkbox, search, filters open/close and
  drill-in/back.
- Robustness: search captures `q/s/digits`, 0-based hit boundaries, right/middle ignored, resize
  clamps scroll/cursor, modal topmost, chart-ignores-exclusions note, `--mock-items 5000`
  (**sort 2.32 ms, one 110×100 frame 15.19 ms** in the debug test).
- Fixture review: exact 306c/100c/267c/68c totals, full names, padded hit rects, visible row cursor,
  single Synced label, labelled status bar, packed 2-line cells, one-decimal exact ordering.
- Privacy: fixture tab names are now synthetic; only the gitignored screenshot keeps the real names.

---

## M5 — sync, errors and integrity (done)

- Typed `SyncError` + `docs/ERRORS.md`; a test fails if a variant or its status text is undocumented.
- Background worker (`sync.rs`) with a channel; the TUI polls at ~10 Hz and never blocks. Single
  sync at a time; transactional snapshot write; quit cancels/joins and leaves history intact.
- Integrity: failure/empty/suspicious write nothing; partial carries failed tabs forward, marks
  them stale and the snapshot partial. Tests assert points and the 1D summary are unchanged.
- `--mock-sync-delay`; throttles 60 s/5 min with `Retry-After` and exponential 5xx backoff, no auth
  retry; status message TTL 8 s; stale marker >1 h.
- Six fault kinds have a unit test, insta snapshot and real tmux capture with last good data.
- `--mock-items 5000`: sort 3.03 ms, normal 110×100 frame 15.78 ms, filters+search frame 10.63 ms.

Deferred: optional auto-sync timer (default off), real HTTP client (M6), and the `/login` redirect
rule remains **UNVERIFIED** until a real expired-session capture.

---

## M6 — real providers (done, live auth unverified)

- Capture read from `captures/`; facts tagged in `docs/api-notes.md` §6; raw captures gitignored,
  synthetic derivatives committed.
- Wealthy client: rustls, redirect NONE, body cap, gzip/brotli, 401 + same-host `/login` redirect +
  200 login page → AuthExpired, cookie pinned to the configured host, read-only fallback when the
  sync action is missing, `--allow-sync-post` gate.
- Credentials 0600/env/Secret (from M5.1), re-read every sync.
- poe.ninja PoE1+PoE2 providers, 5-min ETag/If-Modified-Since cache, UA, Q5/Q6/Q8/Q9/Q10/Q13
  rules, status price counts + divine cross-check.
- Wiremock: 401/3xx/login/429/500/timeout/malformed/empty/partial read + external redirect.
- Real PoE1 run with cache listing + tmux capture; live PoE2 typed error; 3000-item timings.

Unverified: authenticated live read, cookie name/lifetime, sync action/POST body, PoE2
route/account switching.

## M6.1 — cookie file, auth check, snapshot semantics (done)

- `credentials.rs` reads a complete `Cookie` header from
  `<config>/stash-tui/wealthy-exile.cookie` (0600), then the legacy file. Precedence:
  `WEALTHY_EXILE_COOKIE_HEADER`, `WEALTHY_EXILE_COOKIE`, `WEALTHY_EXILE_TOKEN`, the cookie file,
  the legacy file. A header is sent verbatim and only to the configured base host.
- `stash-tui auth check`: one `GET /stash`, no DB, no POST; prints exactly one of
  `OK lastSynced=... tabs=... items=...`, `EXPIRED`, `NO_CREDENTIAL`, `UNEXPECTED ...`.
- Live snapshots use Wealthy Exile's `lastSynced` as `taken_at`. A duplicate read writes no row
  and says `no new data from Wealthy Exile since ...`; the FakeClock test proves 7-day
  divines/hour does not move.
- The UI shows `Wealthy Exile synced X ago · read Y ago` and `Sync re-reads Wealthy Exile's last
  sync`.
- Closed gates: wiremock 500 + file-log/UI secret test; wiremock 304 with `If-None-Match`; scan of
  184 files for account names/emails/avatar URLs/long cookie values → 0 matches.
- No authenticated live read has been made by the app. Commands for the user's first read-only run
  are in `docs/evidence/M6.1.md` §6.

Remaining live gaps: real authenticated read, cookie lifetime, account/game switching, sync
action/POST body.

## M7 plan

- Terminal/icon question; icons only if supported; constant-prices figure; README; final evidence.
- **Retention / downsampling**: prune or downsample old snapshots so the DB does not grow without
  bound (every sync adds a snapshot; item rows dominate). Decide the window (e.g. 30 days full,
  daily rollups beyond) and add a migration/tool. Range queries already use precomputed totals;
  keep that invariant when downsampling.

---

## Risks / watch list

- **Selection-aware history**: current totals follow every filter, but only per-tab history is
  stored. The UI marks d/h as `filtered` when an arbitrary search/filter is active. Storing
  per-category history would be a future schema change.
- **Colours** are parsed from provider hex; text captures cannot prove them. Non-colour markers are
  the contract.
- **Site drift** and **PoE 2 on Wealthy Exile** remain open.
- **The 53×116 assumption** should be confirmed by the user (columns × rows).

## Next action

**Stop and report M6.1.** Waiting for approval before M7. The user's first read-only live run
(`auth check`, then `--source live --game poe1 --dump`) will close the authenticated-read gap.
