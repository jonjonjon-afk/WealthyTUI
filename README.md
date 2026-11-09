# stash-tui

A Rust terminal app that syncs a Path of Exile stash and shows wealth in Divine Orbs: total,
Divines/hour, Lifetime / 1D / 7D / 30D ranges, a category breakdown, and a sortable item table.
Modelled on the Wealthy Exile stash page, but local and terminal-first.

**Sync is manual only. There is no auto-sync timer or config option.** Press `s` or click the
`[⟳ Sync]` button. With `--source live`, the app calls the **same Next.js server action as Wealthy
Exile's own “Sync stash” button**, waits for the site to finish, then re-reads the new snapshot. The
site's own cooldown still applies. Pass `--no-site-sync` to keep manual Sync read-only. The post-sync
reload uses the action's `snapshotID` immediately, so Sync does not wait for the background read
interval.

---

## Install and build

Requirements:

- Rust stable (edition 2024)
- A terminal; Kitty is recommended for item icons
- No system OpenSSL or image libraries: networking uses `rustls` and icons use pure-Rust decoders

```bash
git clone <this-repository>
cd stash-tui
cargo build --release
./target/release/stash-tui --source mock --demo-history 30d
```

Run the checks:

```bash
make check   # fmt + clippy -D warnings + tests in an isolated temp HOME/XDG
make e2e     # tmux/PTY end-to-end captures under docs/evidence/
make live-smoke   # real network, ignored tests; not part of check
```

`make check` is the supported way to run the tests. It sets `XDG_CONFIG_HOME`, `XDG_DATA_HOME`
and `HOME` to fresh temp directories; a guard test fails if a test process resolves the real config/home paths.

---

## Logging in with Zen Browser

The live source needs a Wealthy Exile session. The primary flow uses your **already-running Zen
Browser**:

```bash
./target/release/stash-tui auth login
# Opening a tab in Zen Browser…
# Waiting for login in Zen (qbuay0mq.Default (release))…
# Found a Wealthy Exile session — validating…
# Session valid — saving…
# Session saved to ~/.config/stash-tui/wealthy-exile.cookie
```

A tab opens at <https://wealthyexile.com/stash>. Complete Cloudflare and GGG's official login /
authorization there. WealthyTUI then:

- reads **only** the Wealthy Exile `session` / `session-*` cookies from the active Zen profile,
  using a read-only copy of `cookies.sqlite` plus its WAL;
- validates them with exactly one `GET /stash`;
- writes the complete Cookie header atomically with mode `0600`, **only after validation**;
- keeps the old file if the login fails, is cancelled, or times out.

The app never selects or uses GGG credentials or GGG cookies, never writes to the Zen profile, and
never closes the browser. The read-only DB copy is private (`0700`) and deleted immediately after the
single query; only Wealthy Exile `session`/`session-*` rows are selected. The session cookie is
per-league (for example `session-Allflame-1`). The preferred file is:

```text
~/.config/stash-tui/wealthy-exile.cookie
```

It contains a **complete** `Cookie` header value: `name=value; name2=value2`. The app sends it
verbatim, only to `https://wealthyexile.com`, and never follows redirects with it.

Check it without writing a database:

```bash
./target/release/stash-tui auth check
# OK lastSynced=2026-11-05T18:41:40Z tabs=9 items=528
# or EXPIRED / NO_CREDENTIAL / UNEXPECTED status=...
```

Remove the saved file(s):

```bash
./target/release/stash-tui auth logout
```

`--zen-profile <PATH>` overrides active-profile detection; `--login-timeout <SECONDS>` sets the
browser-wait timeout (default 300, range 30–1800). `STASH_TUI_ZEN_ROOT` can point at a non-standard
Zen root.

### Manual fallback

If Zen is unavailable or the browser login cannot complete, the hidden paste helper still works
(it never prints cookie values and writes the file with mode `0600`):

```bash
python3 scripts/we_cookie.py --paste      # any browser: paste the Cookie header (hidden)
python3 scripts/we_cookie.py --write      # Firefox/Zen: save the wealthyexile.com cookies
xclip -o | python3 scripts/we_cookie.py --from-curl   # from "Copy as cURL"
```

In the TUI, press `L`, then `v` for the hidden paste helper or `c` for the Firefox/Zen helper.

Credential precedence (first non-empty wins):

1. `WEALTHY_EXILE_COOKIE_HEADER` — complete header
2. `WEALTHY_EXILE_COOKIE` — complete header when it contains `;` or starts with `Cookie:`,
   otherwise a bare cookie value
3. `WEALTHY_EXILE_TOKEN` — bare cookie value (legacy alias)
4. `<config>/stash-tui/wealthy-exile.cookie` — complete header
5. `<config>/stash-tui/credentials` — legacy `COOKIE=value` file

For a bare value, `WEALTHY_EXILE_COOKIE_NAME` selects the name (default `session`). Never commit the
cookie file, a database, or a log.

---

## Running

```bash
# Default: real Wealthy Exile PoE1 stash, manual Sync triggers the site sync
cargo run --release
# or: ./target/release/stash-tui

# Synthetic data, no network (both games)
stash-tui --source mock

# Offline screenshot-derived fixture, with live poe.ninja prices
stash-tui --source poe1 --game poe1 --league Allflame

# Read-only real Wealthy Exile re-read (no site sync)
stash-tui --no-site-sync

# Non-interactive table (default source/game is live PoE1)
stash-tui --dump

# Non-interactive live check without creating a database
stash-tui auth check
```

The TUI's tab/toggle row has a clickable **PoE1 / PoE2** switch. Switching loads that game's latest
snapshot from the same database, or starts a sync if there is no data. Wealthy Exile's live provider
currently exposes PoE1 only, so clicking PoE2 on `--source live` shows the provider's typed
"unavailable" error; use `--source mock` to explore the PoE2 UI offline.

The initial load and `--dump` are read-only. A **manual Sync** on `--source live` triggers Wealthy
Exile's own sync action by default; `--no-site-sync` disables that. The app uses the site's own
action and cooldown; it does not bypass either.

The initial load and `--dump` are read-only. A **manual Sync** on `--source live` triggers Wealthy
Exile's own sync action by default; `--no-site-sync` disables that. The app uses the site's own
action and cooldown; it does not bypass either.

### Sources

| `--source` | Stash data | Prices | Network |
|---|---|---|---|
| `mock` | deterministic synthetic catalogue | mock rate / synthetic | none |
| `poe1` | committed offline fixture | poe.ninja | poe.ninja only |
| `live` | Wealthy Exile `/stash` | poe.ninja | Wealthy Exile + poe.ninja |

Each source has its own database under the platform data directory unless you pass `--db`.

### Prices

PoE 1 and PoE 2 prices come from the documented poe.ninja economy endpoints
(<https://poe.ninja/docs/api>), cached on disk for 5 minutes with ETag/If-Modified-Since:

- exchange overview for the divine rate and currency values;
- stash item overview for uniques, gems, maps, cards, etc.;
- PoE 1 only: the stash currency overview fills currency/fragment names the exchange lacks.

The stash currency endpoint uses a different methodology from the exchange: on 2026-11-05 it quoted
Divine Orb at 321.5c while the exchange quoted 411.2c. The app keeps the exchange value for known
names so a Divine Orb still displays as 1d; the stash endpoint is a fallback, not an override. PoE 2
currency is exchange-only because the docs expose no PoE 2 stash-currency endpoint.

A live Sync first triggers Wealthy Exile's own site sync (`syncUser`), waits for it to complete,
then waits until at least 60 seconds have passed since the first `/stash` read before reading the
new page. If the site is still cooling down, its error is shown in the status bar and the last good
snapshot is kept. If the stash did not change, the UI updates with fresh prices but no new history
snapshot is written (the M6.1 duplicate rule). Historical snapshots keep the prices they were
recorded with.

The site's cooldown is authoritative. If the status says something like
`Could not read stash data: site sync: …`, wait for the site's cooldown and press `s` again, or use
the site's own button. `--no-site-sync` keeps the old read-only behaviour: `s` re-reads the last
site sync and tells you to trigger a sync on <https://wealthyexile.com/stash>.

### Flags

| Flag | Meaning |
|---|---|
| `--game poe1\|poe2` | Game (default `poe1`) |
| `--source mock\|poe1\|live` | Data source (default `live`) |
| `--league <LEAGUE>` | Override the league. For live, the default is the league Wealthy Exile reports, then the game default |
| `--db <PATH>` | Database file (defaults to one file per source) |
| `--dump` | Print the table and exit instead of starting the TUI |
| `--demo-history <N>d` | Backfill mock history, 1–365 days |
| `--seed <N>` | Mock seed (default 1337) |
| `--mock-items <N>` | Number of mock items (default 28) |
| `--mock-divine-rate <CHAOS>` | Override the mock divine rate |
| `--inject-fault auth\|ratelimit\|timeout\|malformed\|partial\|empty` | Make the mock source fail on demand |
| `--mock-sync-delay <SECONDS>` | Delay a mock sync (0–120) |
| `--no-site-sync` | Do not trigger Wealthy Exile's own site sync; manual Sync only re-reads |
| `--zen-profile <PATH>` | Zen profile directory for browser login (default: detect the active profile) |
| `--login-timeout <SECONDS>` | Browser-wait timeout (default 300, range 30–1800) |
| `--no-icons` | Disable item icons even on a capable terminal |

Subcommands:

- `stash-tui auth check` — one `GET /stash`, one line, no database.
- `stash-tui auth login` — open a Zen tab, wait for the login, validate and save the session.
- `stash-tui auth logout` — remove the saved credential file(s); environment credentials are reported, not modified.
- `stash-tui db compact [--apply]` — dry-run by default; keeps 7 days of full item detail, hourly
  detail for 30 days, daily beyond, and always keeps totals. `--apply` backs up the database first,
  deletes old item rows in one transaction, then VACUUMs. Defaults to the live database; pass `--db`
  for another file.

### Configuration and environment

| Variable | Effect |
|---|---|
| `WEALTHY_EXILE_COOKIE_HEADER` | Complete Cookie header (highest precedence) |
| `WEALTHY_EXILE_COOKIE` | Header if it contains `;`, else a bare value |
| `WEALTHY_EXILE_COOKIE_NAME` | Name for a bare value (default `session`; the live site currently uses per-league names such as `session-Allflame-1`, so prefer a complete header) |
| `WEALTHY_EXILE_TOKEN` | Legacy bare-value alias |
| `STASH_TUI_ZEN_PROFILE` | Zen profile directory override |
| `STASH_TUI_ZEN_ROOT` | Zen root override (default `~/.zen`) |
| `STASH_TUI_ZEN_BROWSER` | Browser executable override (default `zen-browser`) |
| `XDG_CONFIG_HOME` | Config root (the app uses `<root>/stash-tui/`) |
| `XDG_DATA_HOME` | Data root (databases, logs, poe.ninja cache, icon cache) |
| `RUST_LOG` | Log filter (default `info`); logs go to a file, never stdout |

There is no auto-sync setting.

---

## Keyboard map

| Key | Action |
|---|---|
| `q`, `Esc`, `Ctrl+C` | Quit (second `Esc` when search/filters are open) |
| `c` | Copy the cursor row's item name to the clipboard |
| `s` | Sync (on live, also triggers Wealthy Exile's site sync by default) |
| `g` | Toggle PoE1 ⇄ PoE2 |
| `L` | Open the Wealthy Exile login prompt (live) |
| `y` | Accept a held suspicious result |
| `/` | Focus search; type to filter; `Enter`/`Esc` to blur |
| `f` | Open/close Filters |
| `1` `2` `3` `4` | Lifetime / 1D / 7D / 30D |
| `m` | Toggle chart: Total ⇄ Hourly |
| `b` | Toggle breakdown: Divines ⇄ Percentage |
| `v` | Toggle Items ⇄ Snapshots |
| `Tab` / `Shift+Tab` | Cycle tab filter |
| `o` / `r` | Cycle sort column / reverse direction |
| `↑` `↓` | Move row cursor |
| `Space` | Include/exclude the cursor row |
| `a` | Include/exclude all visible rows |
| `PageUp` / `PageDown` | Scroll 10 rows |
| `Home` / `End` | Top / bottom |
| `l` or `Esc` | Leave a historical snapshot view |

In the login prompt: `b` logs in with the running Zen Browser, `v` pastes a Cookie header, `c` runs
the Firefox/Zen helper, `x` forgets the saved session, `r` retries the sync, and `Esc` cancels a
running login or closes. In the Filters popup: `Esc` closes; digits/`.` edit the minimum value; `c` cycles category; `t`
cycles tab; `x` clears; `q` quits.

## Mouse map

- Click a range/chart/breakdown toggle, tab chip, column header, checkbox, search box, Filters,
  Sync, row, snapshot row, `[◀ Live]`, `[Accept suspicious]`, or the `[PoE1|PoE2]` game toggle.
- Clicking a row selects it and copies its item name to the terminal clipboard via OSC 52
  (`c` does the same for the cursor row); clicking its checkbox includes/excludes it.
- The wheel scrolls the table under the cursor (3 rows per notch).
- Clicking empty space or outside a registered widget is a no-op.
- Mouse capture is on. On Kitty, **hold Shift while dragging** to select text normally.

---

## Icons

At startup, before the alternate screen, the app asks the terminal for its graphics protocol. Kitty
(and other supported graphics terminals) gets one 2-cell-wide item icon per row; `--no-icons`,
unsupported terminals, tmux, and a `Halfblocks` result use coloured glyphs instead. Kitty images
are cleared on scroll, resize, mode changes, and when a popup or error overlay is open.

The Breakdown grid is icon-first like the Wealthy Exile page: each cell shows a representative item
icon (the most valuable item in that category) followed by its value, with no category text. On
roomy terminals the icon is three rows tall (6×3 cells); short layouts fall back to 2×1 or one row
so the 12-cell breakdown still fits. Hover an icon to see the category name. On terminals without
images the same area uses a distinct coloured category tile (for example `◉` Currency,
`▭` Divination Cards, `⌗` Maps).

Only `https://web.poecdn.com` icon URLs are fetched; no cookie or credential is ever sent. Loading
is lazy (visible rows only), runs on four worker threads, decodes/resizes/encodes off the UI thread,
and caches the original bytes on disk by URL hash. Failures fall back to the glyph for that row.
The UI never waits for an icon.

Measurements on this machine (debug build, 110×100, 80 rows): cold/glyph frame ~6 ms; warm/all-icons
frame ~5.5 ms, below the 50 ms budget.

**Kitty manual checklist**

1. Run `./target/release/stash-tui --source live --game poe1` in Kitty.
2. Confirm the icon column appears and currency/gem/map items show pictures, not `◆`. The
   Breakdown cells should show category icons as well; hover one to check the category tooltip.
3. Scroll with the wheel: icons move with their rows; no stale images remain.
4. Press `v` (Snapshots) and back: the table redraws cleanly.
5. Press `f` (Filters): no image is drawn over the popup; close it and icons return.
6. Resize the window: images are re-encoded for the new cell size, no ghosts.
7. Run `--no-icons`: the historical text-only layout returns.
8. Hold **Shift** and drag: terminal text selection works despite mouse capture.

---

## Troubleshooting

| Symptom | What to do |
|---|---|
| `EXPIRED` from `auth check` | Press `L` in the app (or run `stash-tui auth login`), log in, save the cookie with `scripts/we_cookie.py`, then retry |
| `NO_CREDENTIAL` | The cookie file/env var is missing; see “Saving the cookie” |
| `UNEXPECTED status=429` | Rate limited; wait for the backoff/`Retry-After` window |
| `poe.ninja market error (HTTP 5xx)` | The stash was read but the price API failed. Retry; a single category that keeps failing is skipped and falls back to the stash/provider prices |
| Wrong league in the header/status | Pass `--league <id>`; live otherwise uses the league reported by the stash page |
| Ranges show `n/a` | Need at least two snapshots in the range and a span of at least 15 minutes for d/h |
| Live PoE2 fails | Wealthy Exile currently returns a typed “does not expose PoE2 stashes” error; see the release-day checklist |
| Icons missing | Check Kitty/tmux, remove `--no-icons`, close Filters/errors, and check `RUST_LOG=debug` logs |
| `db compact` says “nothing to compact” | No item detail older than the policy window |
| Tests fail asking for temp HOME/XDG | Run `make check`, not bare `cargo test` |

---

## Release-day checklist: PoE2 on 11 December

1. Update the app: `git pull && cargo build --release && make check`.
2. Save a fresh cookie after logging in to Wealthy Exile, then run:
   ```bash
   ./target/release/stash-tui auth check
   ```
   Expect `OK lastSynced=... tabs=... items=...`. If `EXPIRED`, re-save the cookie.
3. Check which league names Wealthy Exile/poe.ninja show for PoE2 (for example a new challenge
   league plus `Standard`). Note the exact id.
4. Try the read-only PoE2 dump:
   ```bash
   ./target/release/stash-tui --source live --game poe2 --league <id> \
     --db /tmp/stash-tui-poe2-read.sqlite3 --dump
   ```
   If the league is omitted, live uses the league reported by the stash page; pass `--league` only
   to override it.
5. If it fails, send back: the exact `auth check` line, the dump header/error line, the league ids
   shown by the site, and whether the PoE2 stash page loads in a browser. Do **not** send the
   cookie.
6. A manual Sync triggers Wealthy Exile's own site sync by default. If you only want to re-read the
   last site sync, pass `--no-site-sync`.
