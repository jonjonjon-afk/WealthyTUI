# WealthyTUI

A terminal dashboard for your Path of Exile stash. It reads your stash, looks up prices, and tells
you what your stuff is worth in **Divine Orbs** — right now, per hour, and over the last day, week
or month. It also shows a loot breakdown and a sortable table of every item.

It works like the [Wealthy Exile](https://wealthyexile.com/stash) stash page, but it runs in your
terminal and keeps your history on your own machine.

> This product isn't affiliated with or endorsed by Grinding Gear Games in any way.

<img src="wealthytui.png" alt="stash-tui showing total wealth, a wealth chart, loot breakdown and item table" width="950">

## What you get

- **Total wealth** in Divine Orbs, plus **Divines per hour**.
- **History ranges**: Lifetime, 1 day, 7 days, 30 days.
- **Loot breakdown** by category (currency, divination cards, gems, maps, …).
- **Sortable item table** with prices, quantities and totals.
- Works with **mouse or keyboard**, and can show **item icons** in Kitty and similar terminals.
- Keeps its own snapshot history, so it gets more useful every time you sync.

**Syncing is manual.** There is no auto-sync timer or setting. Press `s` (or click `[⟳ Sync]`)
whenever you want fresh numbers.

## Quick start

You need [Rust](https://rustup.rs) installed. Then:

```bash
git clone <this-repository>
cd stash-tui
cargo build --release
```

Try it with pretend data first (no account, no network needed):

```bash
./target/release/stash-tui --source mock --demo-history 30d
```

When you're ready for your real stash:

```bash
./target/release/stash-tui auth oauth login --oauth-contact you@example.com   # once
./target/release/stash-tui                                                   # start the app
```

## Connecting to your real stash

The app reads your Path of Exile 1 stashes straight from **Grinding Gear Games' official API**
using a public OAuth client, with Authorization Code + PKCE. No password is entered in this app:
you approve the request in your browser.

1. Run `./target/release/stash-tui auth oauth login --oauth-contact <your email>`.
2. A tab opens in your running browser at the GGG consent page. Approve the request (your normal
   Steam/GGG login happens in the browser).
3. The app saves the token and prints the scopes it was granted.

```bash
./target/release/stash-tui auth oauth login --oauth-contact you@example.com
# Opening the Path of Exile authorization page…
# Logged in as <account>
# Granted scopes: account:leagues account:stashes
# Session saved to ~/.config/stash-tui/ggg-oauth.json
```

Check it at any time without touching your database:

```bash
./target/release/stash-tui auth oauth check
# OK user=<account> league=Standard tabs=313 scopes=account:leagues account:stashes
# rate-limit: account 10/15/60 state 1/15/0
```

To forget the saved token:

```bash
./target/release/stash-tui auth oauth logout
```

A few things worth knowing:

- The token file is readable only by you (`0600`). Access tokens last 10 hours; refresh tokens
  7 days.
- GGG requires a contact in the User-Agent. It is stored with the token, so later runs do not need
  the flag (or set `GGG_API_CONTACT`).
- `--oauth-redirect` changes the local redirect URI (default `http://localhost:8080`); it must match
  the URI registered with GGG.
- The official stash API is **PoE1 only**. Use `--source mock` to explore PoE2 offline.

### Archived: the Wealthy Exile login

The previous Wealthy Exile / Zen Browser integration (cookie scraping, site sync) is kept under
`archived/` but is not built. `--source live` and `auth check|login|logout` now report that they are
archived. See [`archived/README.md`](archived/README.md).

## Options

| Flag | What it does |
|---|---|
| `--source ggg\|live\|poe1\|mock` | Where stash data comes from (default `ggg`, the official API) |
| `--game poe1\|poe2` | Which game (default `poe1`) |
| `--league <LEAGUE>` | Use a specific league instead of the source's current one |
| `--db <PATH>` | Use a specific database file |
| `--all-tabs` | Read every tab once, ignoring the tracked tabs |
| `--no-icons` | Turn off item icons |
| `--dump` | Print the table and exit instead of opening the app |
| `--demo-history <N>d` | With `mock`, fill in N days of fake history (1–365) |

<details>
<summary>More flags, sources and maintenance commands</summary>

| Flag | What it does |
|---|---|
| `--seed <N>` | Seed for the mock data (default 1337) |
| `--mock-items <N>` | How many items the mock data has (default 28) |
| `--mock-divine-rate <CHAOS>` | Override the mock Divine Orb price |
| `--mock-sync-delay <SECONDS>` | Make mock syncs take longer (0–120) |
| `--inject-fault auth\|ratelimit\|timeout\|malformed\|partial\|empty` | Make the mock source fail on purpose, for testing error screens |
| `--login-timeout <SECONDS>` | How long to wait for the OAuth browser callback (default 300, 30–1800) |
| `--oauth-contact <CONTACT>` | Contact string for the official GGG API User-Agent |
| `--oauth-client-id <ID>` | GGG OAuth client id (default `archpoe2currencytracker`) |
| `--oauth-redirect <URL>` | Local redirect URI (default `http://localhost:8080`; must match the GGG client) |

**Sources**

| `--source` | Stash data | Prices | Network |
|---|---|---|---|
| `mock` | generated test data | generated | none |
| `poe1` | a saved snapshot from this repo | poe.ninja | poe.ninja only |
| `live` | **archived** Wealthy Exile | — | — |
| `ggg` | official GGG API (PoE1 only) | poe.ninja | Path of Exile and poe.ninja |

Each source gets its own database under your platform's data directory unless you pass `--db`.

**The official source is the default.** With no flags, `stash-tui` uses `--source ggg` and reads only
the tabs you track (click `[Track …]`). A fresh install has nothing tracked, so it shows instructions
instead of reading anything; choose up to 10 tabs once and every later sync is a handful of
requests. `--game poe2` is not available on this source (GGG exposes PoE1 stashes only); use
`--source mock` to explore PoE2 offline.

**Official GGG OAuth source (experimental)**

`--source ggg` reads PoE1 stashes directly from Grinding Gear Games' OAuth API instead of through
Wealthy Exile. It needs a one-time browser login:

```bash
stash-tui auth oauth login --oauth-contact you@example.com
stash-tui auth oauth check
stash-tui --league Covens auth oauth check   # force the current league
stash-tui --source ggg --league Covens --dump
```

The login opens a **new tab in your running Zen Browser** (the same launcher as the Wealthy Exile
login), so your existing Steam/GGG session is reused. If Zen is not installed, it falls back to
`xdg-open`; the authorization URL is always printed so you can open it manually.

The default redirect is `http://localhost:8080`. If that port is already used (for example by a
qBittorrent Web UI), either stop/change that program, or register another local URI on the GGG
applications page and pass it explicitly:

```bash
stash-tui auth oauth login --oauth-contact you@example.com \
  --oauth-redirect http://localhost:8081
```

The contact is required by GGG's User-Agent policy and is stored with the token, so later runs do
not need the flag (or set `GGG_API_CONTACT`). The token file is
`<config>/stash-tui/ggg-oauth.json` with mode `0600`; access tokens last 10 hours and refresh tokens
7 days. `auth oauth check` makes one `/account/leagues` read and one `/stash/<league>` read and
prints `OK`, `EXPIRED`, `NO_CREDENTIAL` or `FORBIDDEN`, plus the server's reported rate-limit
policy. Pass `--league Standard` (or `--league Covens`) to force a specific league. `auth oauth
logout` deletes the local token file; revoke the grant itself on GGG's
[applications page](https://www.pathofexile.com/my-account/applications) if you want it invalidated
server-side.

Limitations: GGG exposes **PoE1 stashes only**, and its item JSON has no poe.ninja category or unit
price. Prices still come from poe.ninja; unmatched items contribute nothing. The app follows the
server's `X-Rate-Limit-*` and `Retry-After` headers and never retries an auth failure.

A full official sync reads **every tab** (the tab list contains no items), so a large account is
slow: GGG's live account limit is 30 requests per minute, and a 300-tab account therefore takes
about 10 minutes. The app waits for the server's windows rather than exceeding them. Wealthy Exile
(`--source live`) remains much faster for frequent syncs.

**Other commands**

- `stash-tui auth check` — check the Wealthy Exile session with one request; no database is created.
- `stash-tui auth login` — open a Zen tab, wait for the login, verify and save it.
- `stash-tui auth logout` — delete the saved Wealthy Exile session file (environment variables are
  left alone).
- `stash-tui auth oauth login|check|logout` — the official GGG OAuth token used by `--source ggg`.
- `stash-tui db compact [--apply]` — shrink the database. It keeps full item detail for 7 days,
  hourly detail for 30 days and daily totals after that. Without `--apply` it only reports what it
  would do.

**Environment variables**

| Variable | What it does |
|---|---|
| `GGG_API_CONTACT` | Contact for the official API User-Agent (used if `--oauth-contact` is omitted) |
| `XDG_CONFIG_HOME` | Where the token file lives |
| `XDG_DATA_HOME` | Where databases, logs and caches live |
| `RUST_LOG` | Log level (default `info`); logs go to a file, never to the screen |

</details>

## About syncing

- **You are always in control.** A sync happens only when you press `s`.
- On `live`, a sync asks Wealthy Exile to refresh your stash (the same action as the site's own
  **Sync stash** button), waits for it, then reloads the page. The site's own cooldown still
  applies, and the app never tries to get around it.
- If the site is still cooling down, the status bar shows its message and your last good data stays
  on screen.
- If your stash hasn't changed, you still get fresh prices, but no duplicate history entry is saved.
- Past snapshots keep the prices they were recorded with, so your history doesn't quietly change.
- Prices from poe.ninja are cached for 5 minutes, and the app identifies itself with a proper
  User-Agent.
- **Threshold** (`[Threshold]` or `t`) sets a minimum stack value in chaos. After prices load, any
  item whose whole stack is worth less than the threshold is dropped from the next snapshot. This
  works on the official API (and the offline sources); it no longer depends on Wealthy Exile. Leave
  it blank to include every item. The value lives in the local database and changes take effect on
  the next manual sync.

## Troubleshooting

| What you see | What to do |
|---|---|
| `EXPIRED` | Your Wealthy Exile session ran out. Run `auth login` again (or press `L`). |
| `NO_CREDENTIAL` | No saved token. Run `auth oauth login`. |
| `FORBIDDEN ...` from `auth oauth check` | The token was not granted `account:stashes`. Re-run `auth oauth login`; if GGG's consent page still omits it, the client scope has not been enabled yet. |
| `UNEXPECTED status=429` | You're being rate limited. Wait a bit and try again. |
| `poe.ninja market error` | Prices failed to load, but your stash was read. Retry; a single failing category is skipped. |
| Wrong league shown | Pass `--league <name>`. |
| Totals show `n/a` | Ranges need at least two snapshots, at least 15 minutes apart, before per-hour numbers make sense. |
| PoE2 says it's unavailable | Wealthy Exile doesn't expose PoE2 stashes yet, and the official GGG stash API is PoE1 only. Use `--source mock` to explore offline. |
| No item icons | Use Kitty or a compatible terminal and make sure `--no-icons` isn't set. Icons covered by a popup show a glyph until it closes. |
| "Terminal too small" | Make the window bigger — 110×100 is the comfortable size. |
| Tests ask for a temporary HOME | Run `make check` instead of `cargo test`. |

## For developers

```bash
make check       # formatting, lints and tests (uses temporary config/data folders)
make e2e         # drive the real app in tmux and save terminal captures locally
make live-smoke  # tests that hit the real network; needs a session, never part of check
```

The code is split into a library (money, data model, aggregation, storage, providers, app state,
rendering, input) and a thin `main.rs`. The UI loop is `event → action → update(state) → render`,
and all time comes from an injectable clock so history ranges are testable. Providers are traits,
so the UI never knows whether data is mock, a fixture or live.

Planning, research and test-evidence notes are kept locally under `docs/` and are not published.

Icons come from `web.poecdn.com` only, are loaded lazily, decoded off the UI thread and cached on
disk. Nothing else is fetched, and no session is ever sent to the image host.

## Path of Exile 2: launch-day checklist

1. Update and build: `git pull && cargo build --release && make check`.
2. Run `./target/release/stash-tui auth check` and expect `OK lastSynced=… tabs=… items=…`.
3. Note the exact league names the site shows for PoE2.
4. Try a read-only dump with that league:
   ```bash
   ./target/release/stash-tui --source live --game poe2 --league <id> \
     --db /tmp/stash-tui-poe2-read.sqlite3 --dump
   ```
5. If it fails, share the `auth check` line, the dump error, the league names and whether the PoE2
   stash page loads in a browser. Never share the cookie.
