# M8 — Zen Browser login evidence (2026-11-05)

Environment: Linux, `rustc 1.99.1`, Chromium `156.0.8078.79`, Zen Browser running from
`/opt/zen-browser-bin/zen-bin`, active profile `qbuay0mq.Default (release)`.
No cookie value appears in this file. The live profile was read through a read-only
`cookies.sqlite` + WAL copy; only names/attributes were selected.

## 1. Investigation

### 1.1 The browser command

```text
$ ls -l /usr/bin/zen /usr/bin/zen-browser /opt/zen-browser-bin/zen-bin
-rwxr-xr-x ... /opt/zen-browser-bin/zen-bin
-rwxr-xr-x ... /usr/bin/zen
-rwxr-xr-x ... /usr/bin/zen-browser

$ head -3 /usr/bin/zen-browser
#!/bin/bash

exec /opt/zen-browser-bin/zen-bin "$@"
```

`/usr/bin/zen` is the Zen Language Compiler, not the browser. The app therefore uses
`zen-browser` (or `/opt/zen-browser-bin/zen-bin`) and never bare `zen`.

Opening a tab against the running instance:

```text
$ timeout 5 zen-browser --new-tab about:blank
status=0 before=28 after=28
```

No new top-level browser process was created; the existing instance received the tab.

### 1.2 Profile and cookie database

```text
$ readlink ~/.zen/'qbuay0mq.Default (release)'/lock
192.168.0.14:+4014

$ ps -o pid,args -p 4014
4014 /opt/zen-browser-bin/zen-bin
```

Direct reads are locked while Zen runs:

```text
$ python3 - <<'PY'
import sqlite3
con = sqlite3.connect('file:/home/wps/.zen/qbuay0mq.Default (release)/cookies.sqlite?mode=ro', uri=True, timeout=2)
...
PY
read error OperationalError database is locked
```

Copying `cookies.sqlite` + `cookies.sqlite-wal` to a private temp directory works. Metadata read
from the copy:

```text
('wealthyexile.com', 'session-Allflame-1', '/', 1796236196081, 0, 0, 295)
```

Fields: host, name, path, expiry(ms), isHttpOnly, isSecure, value length.
`1796236196081` = `2026-12-02T18:29:56Z`.

### 1.3 Cloudflare / CDP

- `curl https://www.pathofexile.com/oauth/authorize?...` → `403`, `cf-mitigated: challenge`.
- Chromium `--remote-debugging-port=0` and `--remote-debugging-pipe` both reported
  `navigator.webdriver: true`; the page stayed on “Just a moment… / Performing security
  verification” for 65 s.
- The same Chromium without CDP passed the challenge and reached
  `https://www.pathofexile.com/login?redir=...` with `cf_clearance` present.
- A generated unpacked extension loaded without CDP read an HttpOnly test cookie and POSTed it to a
  loopback listener. It was investigated but not shipped; the running Zen flow is simpler and does
  not require a second browser.

No stealth/`navigator.webdriver` patch was used.

## 2. Automated tests

```text
$ cargo test --lib zen::
running 20 tests
test zen::tests::reads_only_wealthy_session_cookies ... ok
test zen::tests::rejects_values_that_cannot_be_sent_in_a_cookie_header ... ok
test zen::tests::a_locked_wal_database_is_read_from_a_copy ... ok
test zen::tests::watcher_returns_a_candidate_only_when_the_header_changes ... ok
test zen::tests::profile_discovery_prefers_the_live_lock ... ok
test zen::tests::profile_discovery_falls_back_to_installs_ini ... ok
test zen::tests::an_explicit_profile_wins_and_a_relative_path_joins_the_root ... ok
test zen::tests::an_absolute_profile_override_does_not_need_a_root ... ok
test zen::tests::ambiguous_profiles_are_reported_without_reading_cookies ... ok
test zen::tests::lock_pid_parses_the_observed_format ... ok
test zen::tests::missing_database_means_no_candidate ... ok
test zen::tests::the_default_validation_interval_is_sixty_seconds ... ok
test zen::tests::worker_saves_a_valid_session_and_reports_phases ... ok
test zen::tests::worker_keeps_waiting_after_an_expired_session ... ok
test zen::tests::worker_retries_a_transient_validation_failure ... ok
test zen::tests::worker_reports_a_save_failure_without_leaking_the_header ... ok
test zen::tests::worker_times_out_without_a_cookie ... ok
test zen::tests::worker_can_be_cancelled ... ok
test zen::tests::launcher_prefers_zen_browser_over_the_zen_compiler ... ok
test zen::tests::launcher_passes_new_tab_and_url ... ok

test result: ok. 20 passed; 0 failed; 1 ignored
```

The ignored live-profile test:

```text
$ cargo test --lib zen::tests::live_zen_profile_is_discoverable -- --ignored --nocapture
running 1 test
profile=qbuay0mq.Default (release) cookies=["session-Allflame-1"] expires_at=Some(1796236196081)
test zen::tests::live_zen_profile_is_discoverable ... ok

test result: ok. 1 passed; 0 failed; 0 ignored
```

CLI logout regression:

```text
$ cargo test --test cli_dump auth_logout
test auth_logout_removes_the_saved_file_and_reports_environment_credentials ... ok
test result: ok. 1 passed; 0 failed
```

UI snapshots (idle prompt, waiting/cancel, failure/retry):

```text
$ cargo test --test ui
test the_login_prompt_renders_and_is_clickable ... ok
test the_login_prompt_shows_progress_and_cancel ... ok
test the_login_prompt_shows_a_failure_and_a_retry_button ... ok
test result: ok. 31 passed; 0 failed; 0 ignored
```

Read-only provider regression (`discover_action` fix):

```text
$ cargo test --lib providers::wealthy::tests
test providers::wealthy::tests::read_only_loads_never_fetch_next_chunks ... ok
test providers::wealthy::tests::an_explicit_sync_post_still_discovers_and_posts ... ok
test result: ok. 18 passed; 0 failed; 1 ignored
```

Full gate:

```text
$ make check
cargo fmt --check
cargo clippy --all-targets -- -D warnings
...
running 236 tests
test result: ok. 232 passed; 0 failed; 4 ignored
...
test result: ok. 7 passed; 0 failed
test result: ok. 1 passed; 0 failed
test result: ok. 4 passed; 0 failed
test result: ok. 1 passed; 0 failed
test result: ok. 4 passed; 0 failed
test result: ok. 1 passed; 0 failed
test result: ok. 4 passed; 0 failed
test result: ok. 31 passed; 0 failed
check_exit=0
```

## 3. Live existing-session validation

This used the user's already-valid Zen session and a **temporary** config directory, so the real
saved credential was not touched. It opened one Zen tab.

```text
$ XDG_CONFIG_HOME=/tmp/m8-live-login-ZKnL44 cargo run --quiet -- --login-timeout 30 auth login
Opening a tab in Zen Browser…
Waiting for login in Zen (qbuay0mq.Default (release))…
Found a Wealthy Exile session — validating…
Session valid — saving…
Session saved to /tmp/m8-live-login-ZKnL44/stash-tui/wealthy-exile.cookie
exit=0

$ ls -l /tmp/m8-live-login-ZKnL44/stash-tui/wealthy-exile.cookie
-rw------- 1 wps wps 315 Nov  5 20:06 .../wealthy-exile.cookie

$ metadata (no value)
mode 0o600
names ['session-Allflame-1']
value_lengths [295]
```

After 61 seconds (the 60 s read interval):

```text
$ XDG_CONFIG_HOME=/tmp/m8-live-login-ZKnL44 cargo run --quiet -- auth check
OK lastSynced=2026-11-05T18:41:40Z tabs=9 items=528
exit=0
```

Logout:

```text
$ XDG_CONFIG_HOME=<temp> cargo run --quiet -- auth logout
removed <temp>/stash-tui/wealthy-exile.cookie
exit=0

$ XDG_CONFIG_HOME=<temp> cargo run --quiet -- auth logout
NO_SAVED_SESSION
exit=0

$ XDG_CONFIG_HOME=<temp> cargo run --quiet -- auth check
NO_CREDENTIAL
exit=1
```

## 4. End-to-end mock UI

```text
$ make e2e
M4 click 7D: ok
M4 header sort: ok
M4 tab chip: ok
M4 wheel scroll: ok
M4.1 checkbox/search/filters/snapshot drill: ok
M5 fault auth/ratelimit/timeout/malformed/empty/partial: ok
e2e_exit=0
```

`make e2e` rewrites the timestamped mock captures under `docs/evidence/M3-*` and `M4-*`; that is
expected for this run.

## 5. Not verified in this session

- A **fresh** GGG login through Cloudflare (new credentials/MFA/authorization) that changes the
  `session-*` cookie. The existing Zen session was valid, so the live run above did not exercise a
  fresh callback. Run `stash-tui auth login` while watching the Zen tab to verify it.
- A live TUI login (the CLI used the same worker; the TUI modal/state and the worker are covered by
  tests and snapshots).
- The real cookie after a fresh login may have a different league suffix; the app reads every
  `session`/`session-*` cookie, so the header remains correct.

## 6. M8.1 — one-click TUI site sync

The live page chunk revealed the site's actual actions:

```text
syncUser                 7001717f091484e5b76feb4ef197a249d1d369972c
queueFullSync            600202c31094d9542682a75170dbbe2a3989faf534
getQueuedSyncJobStatus   407da40c6500c44452d43dced4d999df0d9c8ba826
```

The first direct `syncUser` POST (clean body) returned:

```text
status 200
keys ['failedTabCount', 'isGuildStash', 'jobID', 'requestedTabs', 'snapshotID', 'startedAt', 'syncedTabCount']
jobID 11150327
snapshotID 11139171
requestedTabs 9
failedTabCount 0
startedAt $D2026-11-05T19:40:38.000Z
```

`queueFullSync` is premium-only on this account:

```text
1:{"error":"Full stash sync requires Divine or Mirror premium."}
```

### Bug found and fixed

The first Rust TUI attempt sent `lastSynced`/`lastHourlySync` with a trailing backslash because the
live RSC payload escapes JSON quotes (`\"...\"`). The site rejected the malformed body with
`Hourly sync just happened 2 years ago.` After `find_string_after` was fixed to stop at `\` as well
as `"`, the clean body was accepted and the TUI completed a real site sync.

### Successful one-click TUI run

```text
$ target/debug/stash-tui --source live --game poe1 \
    --db /tmp/m8-site-sync.sqlite3 --no-icons
# press s once
[/ Syncing…]                                   (captured ~10 s after pressing s)

# ~70 s later, after the site sync and the required 60 s re-read:
stash-tui · source=live · game=poe1 · league=Allflame ·
  prices 415/113 · divine Δ+0.00% · db /tmp/m8-site-sync.sqlite3

# snapshots in the temporary database:
snapshot 1  2026-11-05T19:40:38+00:00  total_chaos 8234.141828855109  rate 402.0
snapshot 2  2026-11-05T19:59:46+00:00  total_chaos 8243.942645286612  rate 402.0
items in latest 528
```

The second snapshot was written only after the TUI-triggered site sync and the re-read. The TUI
showed no error. The success status message (`Wealthy Exile site sync completed`) is covered by
`app::tests::a_site_sync_success_reports_completion`; it has an 8 s TTL and expired before the final
screen capture above.

The local 5-minute site-sync throttle was covered by
`app::tests::live_site_sync_is_throttled_to_five_minutes`. The site's server-side cooldown remains
authoritative.

`make e2e` also passed after the site-sync changes (`e2e_exit=0`); the mock source is unaffected
because `site_sync` only applies to live. The regenerated mock capture files were reverted to their
previous milestone values to keep this diff focused; rerunning `make e2e` refreshes them.


## 7. Full gate after M8.1 (2026-11-05)

```text
$ make check
cargo fmt --check
cargo clippy --all-targets -- -D warnings
...
running 247 tests
test result: ok. 242 passed; 0 failed; 5 ignored
...
test result: ok. 7 passed; 0 failed
test result: ok. 31 passed; 0 failed
check_exit=0
```

## 8. M8.2 — live PoE1 default + clickable game toggle

No-flag default verified read-only with a temporary database:

```text
$ cargo run --quiet -- --db /tmp/m82-default.sqlite3 --dump
stash-tui dump — provider data
source=wealthy-exile  game=poe1  league=Allflame  divine_rate=402c  items=528
database: /tmp/m82-default.sqlite3
```

The TUI now renders right-aligned `[PoE1]` / ` PoE2 ` toggles on the tab/toggle row. Tests:

- `tests/ui.rs::the_game_toggle_is_rendered_and_clickable`: asserts both labels, finds the PoE1 hit
  rect, sends a real mouse click through `input::handle_mouse`, and asserts
  `pending_game == Some(Poe1)`.
- `input::tests::keyboard_reaches_every_control` also exercises the `g` game-toggle key.
- `tui::tests::switching_game_loads_that_games_latest_snapshot`: saves a PoE1 and a PoE2 snapshot in
  one temp DB, switches to PoE2, and asserts the PoE2 league/data/snapshot are loaded.
- `tui::tests::switching_to_a_game_without_data_starts_empty`: switching to a game with no snapshot
  yields the game's default league and an empty state (the caller triggers a sync).
- All UI snapshots were regenerated and reviewed; the selected game is `[PoE1]` for
  `Source::Poe1` and `[PoE2]` for `Source::Mock`.

Wealthy Exile's live provider still exposes PoE1 only; clicking PoE2 with `--source live` shows the
typed unavailable error. `--source mock` supports both games offline.
