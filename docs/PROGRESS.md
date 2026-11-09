# PROGRESS — stash-tui

Last updated: 2026-11-09 (M8.9 tab colours in the item table).

Read order: `AGENTS.md` → `docs/SPEC.md` → this file → `docs/api-notes.md`.

---

## Status at a glance

| Milestone | State | Evidence |
|---|---|---|
| M0 Recon and plan | done | `docs/evidence/ARCHIVE.md#m0`, `docs/api-notes.md` |
| M1 Skeleton and core domain | done (`8b429de`) | `docs/evidence/ARCHIVE.md#m1` |
| M2 Storage and aggregation | done (`919a0ee`) | `docs/evidence/ARCHIVE.md#m2` |
| M2.1 Range anchor / min span / v2 totals | done (`8bbe5fc`) | `docs/evidence/ARCHIVE.md#m2-1` |
| M3 Static UI | done | `docs/evidence/ARCHIVE.md#m3`, snapshots, tmux captures |
| M4 Interaction | done | `docs/evidence/ARCHIVE.md#m4`, mouse e2e captures |
| M4.1 Drill-in and review fixes | done | `docs/evidence/ARCHIVE.md#m4-1` |
| M5 Sync, errors, integrity | done | `docs/evidence/ARCHIVE.md#m5`, faults, `docs/ERRORS.md` |
| M5.1 Suspicious retry + credentials | **done** | `docs/evidence/ARCHIVE.md#m5-1` |
| M6 Real providers | **done; live-auth checks unverified** | `docs/evidence/ARCHIVE.md#m6` |
| M6.1 Cookie file, auth check, snapshot semantics | **done** | `docs/evidence/ARCHIVE.md#m6-1` |
| M7 Icons, retention, README, final report | **done** | `docs/evidence/ARCHIVE.md#m7` |
| M7.1 poe.ninja API update | **done** | `docs/evidence/ARCHIVE.md#m7-1` |
| M7.2 Session/login prompt | **done** | `docs/evidence/ARCHIVE.md#m7-2` |
| M7.3 poe.ninja 5xx resilience | **done** | `docs/evidence/ARCHIVE.md#m7-3` |
| M7.4 no-new-data/read-only wording | **done** | `docs/evidence/ARCHIVE.md#m7-4` |
| M8 Zen browser login + login UX | **done; existing-session live path validated; fresh login manual** | `docs/evidence/M8-zen-login.md` |
| M8.1 TUI-triggered Wealthy Exile site sync | **implemented; live one-click sync verified** | `docs/evidence/M8-zen-login.md` §6 |
| M8.2 Live PoE1 default + clickable game toggle | **done** | `docs/evidence/M8-zen-login.md` §8 |
| M8.3 Breakdown category icons | **done** | `docs/evidence/M8.3.md` |
| M8.4 Breakdown icon hover tooltip | **done** | `docs/evidence/M8.4.md` |
| M8.5 Three-times-larger Breakdown icons | **done** | `docs/evidence/M8.5.md` |
| M8.6 TUI Sync parity with the website button | **done; current account path verified, premium branch open** | `docs/evidence/M8.6.md` |
| M8.7 Immediate post-sync snapshot refresh | **done** | `docs/evidence/M8.7.md` |
| M8.8 Click a row to copy the item name | **done** | `docs/evidence/M8.8.md` |
| M8.9 Tab colours in the item table | **done** | `docs/evidence/M8.9.md` |

`make check` green: **256 library tests** plus the integration suites, 0 failed, 5 ignored (real-capture replay, two real-market smokes, live Zen profile, live site-action discovery). `make e2e` green, including real mouse interactions, row-name copy, breakdown hover tooltip, and six fault captures.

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
  are in `docs/evidence/ARCHIVE.md#m6-1` §6.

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
- `docs/evidence/ARCHIVE.md#m7` is the final report; `docs/EVIDENCE.md` has A1–A14 rows.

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

**Stop and report M7.4.** Remaining unverified items are listed in `docs/evidence/ARCHIVE.md#m7`: the manual
Kitty icon check (I cannot see the terminal), a complete authenticated dump/range transcript (the
user's `auth check` succeeded), a real sync POST, and live PoE2 availability.

## M8 — Zen browser login and session management (done; fresh login manual)

The user's preferred flow: a tab in the **already-running Zen Browser**, let the user complete
Cloudflare/GGG login, then read only the Wealthy Exile session cookie and validate it.

### What changed

- New `src/zen.rs`: active-profile discovery (`lock` PID + `installs.ini`/`profiles.ini`), a
  read-only `cookies.sqlite` + WAL copy, a watcher that accepts only
  `wealthyexile.com` cookies named `session`/`session-*`, a login worker with phases, timeout,
  cancellation and retry, and a launcher that uses `zen-browser --new-tab` (never bare `zen`, which
  is the Zen Language Compiler on this machine).
- `credentials.rs`: `CredentialStore`/`FileCredentialStore`, atomic `0600` save (temp + rename,
  symlink-safe), and `clear_default`/`auth logout`.
- `auth.rs`: `SessionValidation` and `validate_candidate` (one `GET /stash`; `Empty` is a valid
  session, not an auth failure).
- `sync.rs`: optional `preloaded_stash`; the first post-login sync reuses the validated stash data
  and does not make a second `/stash` request.
- TUI: `b` starts the Zen login, the modal shows phases/spinner, `Esc` cancels, `x` forgets the saved
  session, `v`/`c` keep the manual helper. The Sync button is disabled while the login runs.
- CLI: `auth login` uses the same worker and prints phase lines; `auth logout` removes the saved
  file(s); `auth check` is unchanged.
- Bug fix: `WealthyExileProvider::load_stash` only calls `discover_action()` when
  `allow_sync_post` is true. Ordinary reads no longer download Next.js chunks. Tests assert the
  chunk endpoint is requested 0 times in read-only mode and once in explicit sync mode.

### Findings

- The real cookie is **`session-Allflame-1`** (per league), not `session`. It is persistent until
  2026-12-02, not HttpOnly, not Secure, 295 characters. Only the name/attributes were read from the
  live profile; the value was never printed.
- Zen's `cookies.sqlite` is locked while running; a DB+WAL copy is readable.
- CDP (`--remote-debugging-port` or `--remote-debugging-pipe`) makes `navigator.webdriver` true on
  Chromium 156 and GGG's Cloudflare challenge does not complete. The shipped flow uses no CDP and no
  stealth bypass.

### Verification run in this session

- `cargo test --lib zen::` — 20 tests pass, 1 ignored (profile, absolute override, cookie parsing,
  locked WAL copy, launcher, worker success/expired/retry/save-failure/timeout/cancel, 60 s
  validation interval).
- `cargo test --lib zen::tests::live_zen_profile_is_discoverable -- --ignored --nocapture` —
  discovered `qbuay0mq.Default (release)`, cookie names `["session-Allflame-1"]`, expiry
  `1796236196081`.
- `XDG_CONFIG_HOME=<temp> cargo run -- --login-timeout 30 auth login` — opened a Zen tab, validated
  the existing session, saved a 0600 file `session-Allflame-1=...` (315 bytes; value not printed).
- After 61 s: `XDG_CONFIG_HOME=<temp> cargo run -- auth check` —
  `OK lastSynced=2026-11-05T18:41:40Z tabs=9 items=528`.
- `auth logout` with a fake file: `removed <path>`; second run: `NO_SAVED_SESSION`.
- `auth check` with no credentials: `NO_CREDENTIAL` and no DB.
- `make check` green (see the evidence file for the full transcript).

### Remaining manual check

The fresh GGG login path (Cloudflare + credentials + authorization, then a new `session-*` cookie)
was not exercised in this session because the existing Zen session was valid. Run:

```text
stash-tui auth login
```

Complete the tab, then confirm the TUI/CLI says “Session saved”, `auth check` says `OK`, and the
cookie value changed from the old one. This is the only unverified part of M8.

## Next action

**Stop and report M8.1.** One-click TUI site sync is verified live (snapshot 1 → snapshot 2). The
fresh GGG/Cloudflare login path still needs the user; everything else is covered by tests and the
live existing-session validation.

## M8.1 — TUI-triggered Wealthy Exile site sync

The user's complaint: the site's Sync button and the TUI's Sync button were two manual actions.
The TUI now calls the **same Next.js server action as the site's Sync stash button**, waits for the
site sync, and re-reads the new snapshot.

### What changed

- Live page-chunk discovery now also finds `static/chunks/.../page-*.js` from the RSC flight payload.
- Action discovery associates an id with its quoted label instead of taking the first nearby hex id.
  The page chunk has `getQueuedSyncJobStatus`, `queueFullSync`, and `syncUser` adjacent.
- `parse_sync_result` returns `SiteSyncResult` (`jobID`, `snapshotID`, `requestedTabs`,
  `failedTabCount`, `startedAt`) and preserves the site's error text (sanitized).
- `WealthyExileProvider::load_stash` with site sync enabled:
  1. reads `/stash`;
  2. discovers `syncUser`;
  3. POSTs `[priceThresholdPerStack, lastSynced, lastHourlySync]` with `Next-Action`;
  4. waits until at least 60 s after the first read (cancel-aware);
  5. reads `/stash` again and returns the new data.
- The initial load and `--dump` stay read-only. A manual TUI Sync triggers the site sync by default.
- `--no-site-sync` restores the old read-only manual sync. The local 5-minute site-sync throttle is
  enforced in `AppState`; the server's cooldown remains authoritative.
- The sync worker shares its cancel flag with the provider so quitting during the long wait is
  responsive.

### Live findings (2026-11-05)

- `syncUser` POST with `[1,"$D2026-11-05T19:35:10.000Z","$D2025-01-15T04:09:34.000Z"]` returned
  HTTP 200 with `snapshotID`, `requestedTabs=9`, `failedTabCount=0`, `startedAt=19:40:38Z`.
- `queueFullSync` is premium-only on this account:
  `1:{"error":"Full stash sync requires Divine or Mirror premium."}`.
- An early Rust attempt returned
  `1:{"error":"Hourly sync just happened 2 years ago."}`. The cause was a trailing backslash in the
  escaped `lastSynced`/`lastHourlySync` values; after fixing `find_string_after`, the live TUI sync
  succeeded. Genuine site errors are shown as `Could not read stash data: site sync: ...` and the last
  good snapshot is kept.
- The TUI live attempt with the site rejecting is captured in `/tmp` (not committed); the external
  cooldown must expire before a successful one-click TUI run.

### Successful one-click run

The first Rust attempt sent escaped timestamps with a trailing backslash, so the site rejected the
malformed body. After `find_string_after` was fixed to stop at `\` as well as `"`, the live TUI test
succeeded: with a temporary DB containing snapshot 1 at `19:40:38Z`, pressing `s` once produced
snapshot 2 at `19:59:46Z` (528 items, rate 402.0, prices 415/113). The TUI stayed responsive and showed
`Syncing…` during the POST + 60 s re-read.

### Open

- The site's cooldown/error text is shown verbatim (sanitized). A future improvement could parse the
  site's "next sync available" countdown, but the client computes that from internal tab counts and it
  is not present in the HTML.

## M8.2 — live PoE1 default and clickable game toggle

### Defaults

`cargo run --release` (no flags) now defaults to `--source live --game poe1`. The previous defaults
were `mock` + `poe2`. The real command was verified read-only with a temporary database:

```text
$ cargo run --quiet -- --db /tmp/m82-default.sqlite3 --dump
stash-tui dump — provider data
source=wealthy-exile  game=poe1  league=Allflame  divine_rate=402c  items=528
database: /tmp/m82-default.sqlite3
```

`--source mock` remains the offline synthetic source; `--source poe1` remains the committed fixture.
The initial load and `--dump` are still read-only; a manual TUI Sync triggers the site sync.

### Game toggle

The tab/toggle row now has `[PoE1|PoE2]` toggles registered in the hit registry. Clicking one:

- loads that game's latest snapshot from the same database via `tui::state_for_game`, including its
  own league, history and prices;
- if there is no snapshot, starts a sync with the new game;
- blocks while a sync or login is running;
- preserves the source and site-sync setting.

`g` toggles PoE1 ⇄ PoE2 from the keyboard; the same `Action::SetGame` path is used.

`src/tui.rs` tests cover loading the other game's latest snapshot and the empty-state path. The UI
test clicks the PoE1 hit rect and asserts `Action::SetGame(Poe1)`; all UI snapshots were reviewed
after the new right-aligned game toggle.

### Limitation

Wealthy Exile's live provider currently exposes PoE1 only. Clicking PoE2 on `--source live` produces
the provider's typed "unavailable" state; `--source mock` supports both games offline.

## M8.3 — breakdown category icons

The Breakdown cells now match the website's icon-first layout: a category icon followed by the value
(divines, chaos or percentage), with the category text label removed.

- `aggregate::CategorySlice` carries `icon_url`, chosen from the most valuable item in the category
  (ties broken by item name). The merged "Other" cell has no image and uses `∑`.
- `render_breakdown` draws the icon through the existing lazy `IconRuntime`: real 2-cell item images
  on Kitty-like terminals, distinct coloured category glyphs everywhere else. Each category has its
  own glyph (`◉` Currency, `⬡` Fragments, `▭` Divination Cards, `⚗` Essences, `◍` Delirium Orbs,
  `◆` Skill Gems, `⌗` Maps, `⚔` Unique Weapons, `▣` Unique Armours, `◎` Unique Accessories,
  `❖` Scarabs, `▦` Tablets, …).
- Icons are fetched only for visible cells and not while Filters, the login prompt or an error
  overlay is open. `begin_frame` already clears image rects, so leaving the table/Snapshots view
  removes stale table art while the Breakdown keeps its icons.
- The grid is now one line per cell (the category label used to occupy a second line) and packs up
  to six columns at 110×100, matching the site's compact two-row breakdown; 53×116 uses four
  columns and still fits.

Tests: `breakdown_uses_the_most_valuable_item_icon_for_each_category`,
`merged_other_cell_has_no_icon`, `category_icons_are_distinct_and_fit_the_icon_column`,
`category_colours_ignore_provider_capitalisation` and
`breakdown_uses_category_icons_instead_of_labels`. All 110×100/100×60/130×90/53×116 snapshots were
updated and reviewed. `make check` and `make e2e` are green; evidence: `docs/evidence/M8.3.md`.

## M8.4 — breakdown icon hover tooltip

Hovering the mouse over a Breakdown icon now shows a one-line tooltip with the category name that the
icon replaced (for example `Divination Cards`). The tooltip:

- is registered per icon in the hit registry (`Action::HoverBreakdown`); `handle_mouse` updates
  `AppState::hovered_breakdown` on motion and clears it when the pointer leaves the icon;
- is drawn last, just below the icon, flipped above at the bottom edge and clamped on the right;
- uses a dark filled background so it reads as an overlay;
- is hidden while Filters, the login prompt or an error overlay is open, and is not drawn if the
  icon no longer exists in the current layout.

Tests: `moving_over_a_breakdown_icon_sets_and_clears_the_hover`,
`tooltip_flips_and_clamps_at_edges`,
`hovering_a_breakdown_icon_shows_the_category_tooltip` (plus the
`hover_breakdown_110x100` snapshot). The real tmux e2e moves the mouse over the Divination Cards
icon, asserts the tooltip text appears, then moves off and asserts it disappears
(`docs/evidence/M4-e2e-hover.txt`).

### Docs cleanup

The 16 detailed milestone evidence files M0–M7.4 were consolidated verbatim into
`docs/evidence/ARCHIVE.md` with one anchor per milestone (`#m0` … `#m7-4`). The individual
`.md` files were removed; `docs/EVIDENCE.md`, `docs/PROGRESS.md` and `docs/api-notes.md` now point
at the archive anchors. Raw logs/captures (`M0`–`M7.4` `.txt`, `.sh`, `.diff`) stay in place.
Current evidence (`M8-zen-login.md`, `M8.3.md`, `M8.4.md`, `M4-e2e-hover.txt`) stays separate.

## M8.5 — three-times-larger Breakdown icons

Breakdown icons are now three terminal rows tall (6×3 cells, keeping the 2:1 cell aspect) wherever
the grid can fit all cells. The layout adapts downward to 2×1 or 1-row icons on short terminals, so
nothing is dropped from the 12-cell breakdown.

- `IconRuntime` now caches protocols per `(url, width, height)` and encodes each requested size on a
  worker (`IconSize`). The table keeps its 2×1 icon; Breakdown requests 6×3 without evicting it.
- `render_breakdown` computes the widest value, chooses the largest icon height that fits all cells,
  then lays out cells as `icon + gap + vertically centred value`. At 110×100 this is four columns of
  6×3 icons; at 130×90, five columns; at 100×60 and 53×116 it still fits 6×3.
- The text fallback is a matching 6×3 coloured tile (`╭────╮ / │ ◉  │ / ╰────╯`) instead of a tiny
  glyph. The hover hit rect and tooltip anchor follow the larger icon.
- Stacked layouts at ≥100 rows now reserve 26 rows for the top panel (chart 12 + Breakdown 14) so
  portrait terminals can show the 3-row icons. `table_capacity` uses the same helper.

Tests: `breakdown_icons_grow_to_three_rows_when_space_allows`,
`large_glyph_fallbacks_fill_the_whole_icon_area`, `protocols_are_cached_per_icon_size`,
`breakdown_icons_are_three_times_larger_at_110x100`; all UI snapshots were regenerated and reviewed.
`make check` and `make e2e` are green; evidence: `docs/evidence/M8.5.md`.

## M8.6 — TUI Sync parity with the website Sync stash button

Re-checked the live public page chunk on 2026-11-09. The site's `Sync stash` button still calls the
Next.js server action `syncUser(priceThresholdPerStack, lastSynced, lastHourlySync)` for this
non-premium account. The TUI already used that action; this milestone locks the contract and removes
one text-level difference:

- `post_sync` now serialises a whole-number threshold as JSON `1` instead of `1.0`, matching the
  site's body exactly: `[1,"$D<lastSynced>","$D<lastHourlySync>"]`.
- `find_number_after` reads `priceThresholdPerStack` from both plain `window.__state` JSON and the
  escaped RSC payload; previously only the escaped form was handled.
- The wiremock site-sync test now matches the POST on `Next-Action: <discovered syncUser id>`,
  `Accept: text/x-component`, and the exact body. A regression to `syncTabs`, `queueFullSync`, or a
  different argument list fails `make check`.
- The action-discovery test now proves `syncUser` wins even when `queueFullSync` and `syncTabs`
  references are present in the same chunk.

Open item: for a premium account tracking more tabs than the site's limit, the website's button
switches to `queueFullSync`; the TUI still uses `syncUser`. The current account is non-premium, so
this path does not apply. Not guessed or implemented without a premium fixture.

Tests: `an_explicit_site_sync_posts_then_reads_the_new_page` (exact header/body),
`the_action_id_is_associated_with_its_quoted_label` (syncUser preference), and
`the_price_threshold_is_read_from_plain_and_escaped_payloads`.
`make check` and `make e2e` are green; evidence: `docs/evidence/M8.6.md`.

## M8.7 — immediate post-sync snapshot refresh (why Sync took ~1 minute)

The old provider waited `SITE_RE_READ_DELAY = 60 s` after the `syncUser` POST before its first
post-sync `GET /stash`. That was the entire ~1 minute delay the user saw; the website instead uses
the `snapshotID` returned by the action and refreshes with `?snapshotID=<id>` at once.

- `syncUser`'s response `snapshotID` now drives an immediate
  `GET /stash?snapshotID=<id>`, matching the website's refresh.
- That page is parsed and returned immediately; the 60 s interval is only used by fallback polling
  (queued sync without a snapshot id, or if the fast snapshot read fails).
- The fallback now only accepts a read whose `lastSynced` actually advanced.
- A wiremock test runs the inline sync with a 3 s fallback delay and asserts the whole call finishes
  in under 2 s; the request is matched on `?snapshotID=8`.
- `AGENTS.md` now records the narrow exception: one explicit site sync may do its initial read and
  immediate snapshot reload within 60 s because that is the website's own flow; all other `/stash`
  reads keep the interval.

Tests: `an_inline_sync_reads_the_snapshot_without_the_background_read_delay`,
`an_explicit_site_sync_posts_then_reads_the_new_page`. `make check` (252 library + 35 UI) and
`make e2e` are green; evidence: `docs/evidence/M8.7.md`.

## M8.8 — click a row to copy the item name

Clicking anywhere on an item row (except its checkbox) now selects that row and copies the exact item
name to the terminal clipboard. The keyboard equivalent is `c` for the cursor row.

- The row hit action changed from `SetCursor(index)` to `SelectRow(index)`, which sets the cursor,
  queues `AppState::pending_clipboard`, and shows `Copied <name>` in the status bar.
- `src/clipboard.rs` emits the standard OSC 52 sequence (`ESC ] 52 ; c ; <base64> BEL`) to stdout.
  No new crate, no X11/Wayland helper. Kitty, WezTerm, iTerm2 and foot support it; tmux may need
  `set -g set-clipboard on`.
- The I/O loop drains `pending_clipboard` before each draw; a write error becomes a readable status
  error. The status message is optimistic because OSC 52 has no acknowledgement.
- Checkbox clicks keep their include/exclude action and never copy.
- The real tmux e2e clicks the `Divine Orb` row and asserts `Copied Divine Orb · q quit`, while the
  OSC 52 bytes are ignored by `tmux capture-pane`.

Tests: `osc52_is_base64_and_bel_terminated`, `base64_matches_known_vectors`,
`clicking_a_row_selects_it_and_requests_a_name_copy`, `clicking_an_item_row_copies_its_name`,
`c_copies_the_cursor_row_name`. `make check` (256 library + 36 UI) and `make e2e` are green;
evidence: `docs/evidence/M8.8.md`.

## M8.9 — tab colours in the item table

The Tab column in the item list now uses the same colour as that tab's chip, so rows visually match
the tab they came from (the website uses a coloured tab marker). The tab name itself is coloured;
the rest of the row keeps the normal terminal foreground. Unknown/uncoloured tabs stay default.

- `ui::tab_colour` looks up the visible tab by name and parses its `#rrggbb` colour.
- Only the padded Tab column span is styled, so numeric alignment and sorting are unchanged.
- Snapshot drill-in uses the historical snapshot's tab list through `state.tabs()`.

Tests: `item_rows_use_the_tab_colour_for_the_tab_column` inspects the real `TestBackend` buffer and
asserts the Tab cell's foreground colour equals the tab's hex colour. `make check` (256 library + 37
UI) and `make e2e` are green; evidence: `docs/evidence/M8.9.md`.
