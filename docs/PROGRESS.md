# PROGRESS — stash-tui

Last updated: 2026-11-05 (M7.4 no-new-data/read-only wording).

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
| M7 Icons, retention, README, final report | **done** | `docs/evidence/M7.md` |
| M7.1 poe.ninja API update | **done** | `docs/evidence/M7.1.md` |
| M7.2 Session/login prompt | **done** | `docs/evidence/M7.2.md` |
| M7.3 poe.ninja 5xx resilience | **done** | `docs/evidence/M7.3.md` |
| M7.4 no-new-data/read-only wording | **done** | `docs/evidence/M7.4.md` |

`make check` green: **248 tests**, 0 failed, 3 ignored (real-capture replay + two real-market smokes). `make e2e` green, including real mouse interactions and six fault captures.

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

Deferred: real HTTP client (M6); the `/login` redirect rule was verified by the M6 capture. Sync is
**manual only — no auto-sync**.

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

Remaining live gaps: complete authenticated dump/range transcript (the user's `auth check`
succeeded), cookie lifetime, account/game switching, sync action/POST body.

## M7 — icons, retention, README, final report (done)

### Housekeeping

- Removed auto-sync from `docs/SPEC.md` and `AGENTS.md`; sync is manual only (`s`/button) and there is
  no config option. `docs/api-notes.md`, `docs/OPEN_QUESTIONS.md` and the README say the same.
- Tests never resolve the real HOME/XDG: `make check`/`make test` set both to temp dirs;
  `tests/isolation_guard.rs` fails if a test process resolves the config dir outside a temp dir.
  E2E/PTY scripts set temp HOME/XDG and pass `--no-icons`.
- Live league: `StashData.league` is parsed from the Wealthy Exile tabs. Precedence is
  `--league` > stash-reported league > game default. Both prices and snapshot keys use the effective
  league; the status bar and dump header show it. Fixture `league-mismatch.html` and tests cover a
  stash league that is not the first poe.ninja league.

### Icons (Kitty)

- `src/icons.rs`: protocol queried once before the alternate screen (`KITTY_WINDOW_ID` / graphics
  `TERM`/`TERM_PROGRAM`; tmux, plain terminals, `--no-icons` and Halfblocks use glyphs).
- One 2-cell icon per row; visible rows only. Four worker threads fetch/decode/resize/encode off the
  UI thread; 8-job in-flight cap; 2 MiB cap; 3 s connect / 8 s total timeouts; redirects NONE;
  `https` + `web.poecdn.com` allowlist; no cookies/credentials. Disk cache by two 64-bit URL hashes.
- `begin_frame` clears the previous image rects, so scroll/resize/mode/popup/status changes leave no
  Kitty ghosts. Images are never drawn while Filters or an error status is shown.
- Frame time (debug, 110×100, 80 rows): cold/glyph 5.8 ms avg (6.8 ms max), warm/all-icons 5.5 ms
  avg (5.5 ms max), below the 50 ms budget.
- E2E/tmux uses `--no-icons`; the manual Kitty checklist is in the README.

### Retention

- `stash-tui db compact` (dry-run) / `--apply`: keeps all detail for 7 days, hourly detail for 30
  days, daily detail beyond; headers, `snapshots.total_chaos` and per-tab totals stay forever;
  first/last detail always kept. Apply backs up the DB, deletes item rows in one transaction, then
  VACUUMs with WAL checkpoints.
- 90-day demo DB: 4,321 snapshots, 94,360 item rows dropped, 12,496,896 → 5,001,216 bytes; backup
  kept. Tests prove Lifetime/30D/7D/1D summaries are unchanged and first/last detail survives.

### README and final evidence

- `README.md`: install/build, cookie helper, config/env, every flag, full key/mouse map, Kitty notes,
  tests, sources, sync semantics, troubleshooting, 11 December PoE2 checklist.
- `docs/evidence/M7.md` is the final report; `docs/EVIDENCE.md` has A1–A14 rows.

---

## Risks / watch list

- **Selection-aware history**: current totals follow every filter, but only per-tab history is
  stored. The UI marks d/h as `filtered` when an arbitrary search/filter is active. Storing
  per-category history would be a future schema change.
- **Colours** are parsed from provider hex; text captures cannot prove them. Non-colour markers are
  the contract.
- **Site drift** and **PoE 2 on Wealthy Exile** remain open.
- **The 53×116 assumption** should be confirmed by the user (columns × rows).

## M7.1 — poe.ninja API update (done)

- Read the official <https://poe.ninja/docs/api>; the supported surface is economy only.
- Code now requests the full documented category lists for both games.
- Added the PoE 1 stash-currency overview (`Currency`, `Fragment`) as a **fallback** for names the
  exchange lacks. It is not an override: live same-minute Divine Orb was exchange 411.2c vs stash
  321.5c; overriding would display 0.78d per Divine Orb. PoE 2 has **no** stash-currency endpoint per
  the docs; PoE 2 currency is exchange-only.
- PoE 2 item `primaryValue` is multiplied by `chaos_per_divine` only when `core.primary == "divine"`;
  PoE 1 item `divineValue` is a fallback when `chaosValue` is absent.
- Wiremock covers both games, the new categories and the exact stash-currency request counts.
- Real market smoke: PoE1 4,910 names @ 411.2c in 2.58s; PoE2 1,072 names @ 9.32c in 1.28s.
- User's `/tmp/stash-tui-live-read.sqlite3`: Allflame, 1 snapshot, 528 items, 8 tabs, 9042.9c.
- Kitty icons confirmed by eye; scroll/popup/resize checklist still nice to verify.

## M7.2 — session/login prompt (done)

- On `AuthExpired`, the app auto-opens a **Wealthy Exile login** modal and the status text points at
  `L`. `L` reopens it; `o` opens the site; `c`/`v` suspend the TUI and run the cookie helper
  (`--write`/`--paste`); `r` retries; `Esc` closes.
- A successful helper run resumes the TUI, closes the modal and re-syncs automatically with the
  credential re-read from disk.
- `stash-tui auth login` opens the site and prints the helper commands from a normal terminal.
- Tested with fake helper and fake `xdg-open`; the real interactive paste and real browser opening
  are left for the user.

## M7.3 — poe.ninja 5xx resilience (done)

- The reported “Wealthy Exile server error (HTTP 500)” was actually poe.ninja: `auth check` was OK
  and the live dump succeeded. The generic `SyncError::Server` label was misleading.
- Added `SyncError::Market` (`poe.ninja market error (HTTP 5xx)`), which uses the existing backoff.
- A single failed poe.ninja category is now skipped with a warning and fallback prices; only the
  Currency exchange (divine rate) remains fatal. A transient Currency 5xx is retried once.
- Tests: skipped category still syncs, transient Currency 500 retry, provider label.
- Real live dump after the fix: 528 items, 9,555c, 22.8d, rate 418.3c.

## M7.4 — clarify “no new data” and read-only warnings (done)

- “no new data” now says to trigger a sync on wealthyexile.com; the persistent warning says the app
  re-reads the last site sync and points at `s` instead of `--allow-sync-post`.
- Both are informational: the site’s `lastSynced` is unchanged; prices are refreshed in memory.
- No logic change; `make check` 248 passed / 3 ignored and e2e green.

## Next action

**Stop and report M7.4.** Remaining unverified items are listed in `docs/evidence/M7.md`: the manual
Kitty icon check (I cannot see the terminal), a complete authenticated dump/range transcript (the
user's `auth check` succeeded), a real sync POST, and live PoE2 availability.
