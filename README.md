# WealthyTUI

**A fast, local-first Path of Exile stash dashboard for your terminal.**

WealthyTUI reads your Path of Exile 1 stashes from Grinding Gear Games' official API, prices them with
poe.ninja, and shows what your stash is worth in Divine Orbs — right now, per hour, and over the last
day, week or month. It keeps its own snapshot history in SQLite, so your progress stays on your
machine.

It is inspired by the [Wealthy Exile](https://wealthyexile.com/stash) stash page, but it runs entirely
in the terminal and is built around a small, explicit sync model: **you** decide when it reads your
stash.

<p align="center">
  <img src="screenshot_main.png" width="900" alt="WealthyTUI showing total wealth, hourly progress chart, loot breakdown and the sortable item table">
</p>

> WealthyTUI is not affiliated with or endorsed by Grinding Gear Games. Path of Exile is a trademark
> of Grinding Gear Games.

---

## Highlights

- **Official GGG API** — OAuth 2.0 Authorization Code + PKCE, no password sharing, no cookie scraping.
- **Tracked tabs** — track up to 10 tabs per league so a sync stays small, fast and rate-limit friendly.
- **Manual sync only** — no background timer, no surprise requests. Press `s` or click `[⟳ Sync]`.
- **Wealth in Divine Orbs** — total value, divines per hour, and Lifetime / 1D / 7D / 30D ranges.
- **Hourly progress columns** — quantity-based gains, so market price changes do not look like farming.
- **Loot breakdown** — category tiles with item icons, hover labels and a divines/percentage toggle.
- **Sortable item table** — search, filter, exclude rows, copy item names, and see tab colours.
- **Local history** — snapshots live in SQLite under your data directory, not in the cloud.
- **Mouse and keyboard** — clickable controls, hover tooltips, wheel scrolling and keyboard shortcuts.
- **Optional item icons** — native images on Kitty-compatible terminals, coloured glyphs everywhere else.

## Screenshots

| **Tracked tabs** | **League picker** | **Threshold** |
|:---:|:---:|:---:|
| <img src="screenshot_track.png" width="420" alt="Tracked tabs popup with coloured tab rows and Save/Clear all/Show remove-only/Close buttons"> | <img src="screenshot_league.png" width="420" alt="League picker popup listing Standard, Hardcore and other leagues"> | <img src="screenshot_threshold.png" width="420" alt="Threshold popup with the minimum stack value field and Save/Clear/Close buttons"> |

## Requirements

- Rust (stable) and Cargo.
- A Path of Exile 1 account.
- `stash-tui` reads **PoE1** stashes only. PoE2 has no official stash API; use the offline mock source
  to explore the UI.

## Quick start

```bash
git clone https://github.com/jonjonjon-afk/WealthyTUI.git
cd WealthyTUI
cargo build --release
```

Try the app with synthetic data first — no account and no network needed:

```bash
./target/release/stash-tui --source mock --demo-history 30d
```

When you are ready for your real stash, connect your account once:

```bash
./target/release/stash-tui auth oauth login --oauth-contact you@example.com
./target/release/stash-tui
```

## Connect your Path of Exile account

WealthyTUI uses GGG's official OAuth flow. Your normal browser login (Steam or GGG) happens on the
Path of Exile website; the app only receives an access token for the two scopes it needs:
`account:leagues` and `account:stashes`.

1. Run:

   ```bash
   ./target/release/stash-tui auth oauth login --oauth-contact you@example.com
   ```

2. A browser tab opens at the GGG consent page. Approve the request.
3. The app saves the token and prints the account and granted scopes.

Check the token at any time without touching the database:

```bash
./target/release/stash-tui auth oauth check
# OK user=<account> league=Standard tabs=313 scopes=account:leagues account:stashes
# rate-limit: account 10/15/60 state 1/15/0
```

Force a specific league when checking:

```bash
./target/release/stash-tui --league Standard auth oauth check
```

Remove the local token when you no longer need it:

```bash
./target/release/stash-tui auth oauth logout
```

You can also revoke the grant itself on your
[Path of Exile applications page](https://www.pathofexile.com/my-account/applications).

### Token details

- Token file: `<config>/stash-tui/ggg-oauth.json`, mode `0600`.
- Access tokens last about 10 hours; refresh tokens about 7 days.
- GGG requires a contact address in the API `User-Agent`. Pass `--oauth-contact` once or set
  `GGG_API_CONTACT`.
- The default redirect URI is `http://localhost:8080`. It must match the URI registered for the OAuth
  client. If port 8080 is busy, register another local URI and pass `--oauth-redirect`.

## Using the app

### Track the tabs you care about

A large Standard stash can contain hundreds of tabs. Reading every tab would be slow and would hit
GGG's request limits, so WealthyTUI syncs **only the tabs you track**.

1. Open the tab tracker with `k`, or click the `[Track …]` button in the toolbar.
2. Tick up to 10 tabs. Use `↑`/`↓` to move, `Space` to toggle, and `Enter` to save.
3. Saving starts a sync of exactly those tabs.

If nothing is tracked, a sync reads no tabs. Open the tracker, choose some tabs, and save. The tracker
also has a league picker for switching between leagues.

### Sync

Sync is **manual**:

- Press `s` or click `[⟳ Sync]`.
- Saving tracked tabs also starts a sync of the new selection.
- There is no auto-sync timer or config option.

The app follows GGG's `X-Rate-Limit-*` and `Retry-After` headers, waits when a rate-limit window is
spent, and never retries auth failures. With 10 tracked tabs a normal sync is only a handful of
requests.

### Threshold

The `[Threshold]` button (or `t`) sets a minimum stack value in chaos. After prices load, items whose
whole stack is worth less than the threshold are dropped from the next snapshot. Leave it blank to
include everything. The value is stored in the local database and applies to the next manual sync.

### Controls

| Key | Action |
|---|---|
| `s` | Sync now |
| `k` | Open/close the tab tracker |
| `/` | Focus search |
| `f` | Open filters |
| `t` | Open the threshold popup |
| `m` | Switch the chart between Total and Hourly |
| `b` | Switch the breakdown between divines and percentage |
| `v` | Switch between Tabs and Snapshots |
| `1` / `2` / `3` / `4` | Lifetime / 1 day / 7 days / 30 days |
| `Tab` / `Shift+Tab` | Cycle tab chips |
| `↑` / `↓`, `PageUp` / `PageDown` | Move in the table |
| `Space` | Include/exclude the cursor row |
| `a` | Include/exclude every row |
| `o` / `r` | Cycle sort column / reverse sort |
| `c` | Copy the cursor item's name |
| `g` | Switch between PoE1 and PoE2 |
| `q` / `Esc` | Quit |

Inside the tracker:

| Key | Action |
|---|---|
| `↑` / `↓`, `PageUp` / `PageDown`, `Home` / `End` | Move |
| `Space` | Tick/untick |
| `Enter` | Save and sync |
| `Esc` | Close |

The league picker is a separate list over the tracker: click a league to choose it, scroll long lists
with the wheel, or use `↑`/`↓` and `Enter`.

### Mouse

- Click tab chips to filter the table; hover a chip to see that tab's total.
- Click column headers to sort, checkboxes to include/exclude rows, and rows to copy the item name.
- Wheel over the item table, tracker list, league picker or chart.
- Hover breakdown icons and chart columns for a readout.

## Prices, history and privacy

- Prices come from **poe.ninja**. Responses are cached for at least 5 minutes, and the app identifies
  itself with a descriptive `User-Agent`.
- Every sync stores a snapshot with the item quantities and the prices that were in effect. Historical
  totals do not silently change when the market moves.
- The Hourly chart compares **item quantities** between snapshots and values the gained/lost stacks at
  that interval's prices. Unchanged holdings contribute zero, so a divine-rate move is not reported as
  farming progress.
- Item icons are fetched only from `web.poecdn.com`, lazily and off the UI thread, and cached on disk.
  No session token or cookie is sent to the image host.
- Databases, logs, caches and the OAuth token live under your platform config/data directories. Logs
  never go to the screen while the TUI is running.

## CLI reference

```text
stash-tui [OPTIONS] [COMMAND]
```

| Flag | What it does |
|---|---|
| `--source ggg\|mock\|poe1\|live` | Data source. Default: `ggg` (official API). `live` is archived. |
| `--game poe1\|poe2` | Game. Default: `poe1`. |
| `--league <LEAGUE>` | Force a league instead of the account's current one. |
| `--db <PATH>` | Use a specific SQLite database. |
| `--all-tabs` | Read every tab once, ignoring the tracked selection. |
| `--no-icons` | Use coloured glyphs instead of terminal images. |
| `--dump` | Print a plain-text table and exit. |
| `--demo-history <N>d` | With `mock`, backfill N days of synthetic history (1–365). |

<details>
<summary>More flags, sources and maintenance commands</summary>

| Flag | What it does |
|---|---|
| `--seed <N>` | Seed for the deterministic mock data (default `1337`). |
| `--mock-items <N>` | Number of mock items (default `28`). |
| `--mock-divine-rate <CHAOS>` | Override the mock Divine Orb price. |
| `--mock-sync-delay <SECONDS>` | Make mock syncs take longer (0–120). |
| `--inject-fault auth\|ratelimit\|timeout\|malformed\|partial\|empty` | Make the mock source fail on purpose to test error UI. |
| `--login-timeout <SECONDS>` | Browser-login timeout (30–1800, default `300`). |
| `--oauth-contact <CONTACT>` | Contact string for the GGG User-Agent. |
| `--oauth-client-id <ID>` | GGG OAuth client id. |
| `--oauth-redirect <URL>` | Local OAuth redirect URI (default `http://localhost:8080`). |
| `--no-site-sync` | Archived; rejected outside the archived live source. |

**Sources**

| `--source` | Stash data | Prices | Network |
|---|---|---|---|
| `ggg` | Official GGG API (PoE1 only) | poe.ninja | Path of Exile and poe.ninja |
| `mock` | Generated synthetic data | Generated | None |
| `poe1` | A saved fixture in this repository | poe.ninja | poe.ninja only |
| `live` | Archived Wealthy Exile integration | — | — |

**Commands**

| Command | What it does |
|---|---|
| `stash-tui auth oauth login` | Open the GGG consent page and save the token. |
| `stash-tui auth oauth check` | Validate the token with two read-only requests. |
| `stash-tui auth oauth logout` | Delete the local token file. |
| `stash-tui tabs [--league <L>]` | List the league's tabs and which ones are tracked. |
| `stash-tui db compact [--apply]` | Report (or apply) database compaction. Keeps full detail for 7 days, hourly detail for 30 days, daily totals after that. |

**Environment variables**

| Variable | What it does |
|---|---|
| `GGG_API_CONTACT` | Contact for the official API `User-Agent` if `--oauth-contact` is omitted. |
| `XDG_CONFIG_HOME` | Where the OAuth token lives. |
| `XDG_DATA_HOME` | Where databases, logs and caches live. |
| `RUST_LOG` | Log level (default `info`). Logs are written to a file, never to the TUI. |

</details>

## Troubleshooting

| What you see | What to do |
|---|---|
| Nothing is read / `No tracked tabs` | Open the tracker (`k` or `[Track …]`) and tick up to 10 tabs, then save. |
| `auth oauth check` says `EXPIRED` | Run `stash-tui auth oauth login` again. |
| `FORBIDDEN` or `403` | The token was not granted `account:stashes`. Re-run `auth oauth login`; if GGG still omits it, the OAuth client needs the scope enabled. |
| `429` / rate limited | Wait; the app honors `Retry-After` and GGG's rate-limit windows. Tracking fewer tabs keeps syncs small. |
| Hourly/ranges show `n/a` | You need at least two snapshots, at least 15 minutes apart. |
| PoE2 is unavailable | There is no live PoE2 stash API. Use `--source mock` for offline PoE2. |
| No item icons | Use a Kitty-compatible terminal and make sure `--no-icons` is not set. |
| "Terminal too small" | Make the window bigger. 110×100 is the comfortable target; the minimum is 50×30. |
| Tests ask for a temporary `HOME` | Run `make check`; it sets temporary `HOME` / `XDG_*` roots for the test process. |

## Development

```bash
make check       # fmt + clippy -D warnings + all tests under temporary config/data roots
make demo        # cargo run -- --source mock --demo-history 30d
make e2e         # drive the real binary in tmux and save captures locally
make live-smoke  # ignored tests that touch the real network; never part of make check
```

The code is split into a library and a thin `main.rs`:

- `money`, `model`, `aggregate` — formatting, data model and range calculations.
- `store` — versioned SQLite schema, snapshots, tracked tabs, compaction.
- `providers` — GGG OAuth provider, poe.ninja prices, mock and fixture providers.
- `app`, `input`, `ui`, `tui` — Elm-style state (`event → action → update → render`), hit-testing,
  rendering and the non-blocking event loop.

All time goes through an injectable `Clock`, so history ranges are testable. Providers are traits, so
the UI never knows whether data is mock, a fixture or the official API. Planning and evidence notes
are kept locally under `docs/` and are not published.

## PoE2 and the archived integration

The official GGG stash API exposes **Path of Exile 1 stashes only**. For PoE2, use:

```bash
./target/release/stash-tui --source mock --game poe2
```

The old Wealthy Exile / Zen Browser cookie integration is preserved under `archived/` for reference
but is not compiled. `--source live` and the legacy `auth check|login|logout` commands report that they
are archived. See [`archived/README.md`](archived/README.md).
