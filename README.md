# WealthyTUI

**A local-first Path of Exile stash dashboard for your terminal.**

WealthyTUI reads your Path of Exile 1 stashes from Grinding Gear Games' official API, prices them with
poe.ninja, and shows what your stash is worth in Divine Orbs. It keeps its own snapshot history in
SQLite, so your progress stays on your machine.

<p align="center">
  <img src="screenshot_main.png" width="900" alt="WealthyTUI showing total wealth, hourly progress chart, loot breakdown and the sortable item table">
</p>

> Not affiliated with or endorsed by Grinding Gear Games. Path of Exile is a trademark of Grinding
> Gear Games.

## What you get

- **Official GGG API** — OAuth 2.0 with PKCE. No password sharing, no cookie scraping.
- **Manual sync only** — no background timer. Press `s` or click `[⟳ Sync]`.
- **Tracked tabs** — sync up to 10 tabs per league, keeping requests small and rate-limit friendly.
- **Wealth in Divine Orbs** — total, per hour, and Lifetime / 1D / 7D / 30D ranges.
- **Loot breakdown** — category tiles with images (or coloured glyphs), hover labels and a divines/percentage toggle.
- **Sortable item table** — search, filter, exclude rows, copy item names and see tab colours.
- **Price-history popup** — right-click an item for its poe.ninja daily price chart and volume bars.
- **Regex builder for PoE 1 and PoE 2** — PoE 2 has Tablets, Waystones and Vendor; PoE 1 has Vendor, Gems and Map mods. Cached data with a manual `[Refresh]`, gem icons, and no trade/price/league clutter.
- **Named saved regexes** — save the current regex under a name, then copy or delete it from the `[Saved]` list. Lists are separate for PoE 1 and PoE 2 and persist in SQLite.
- **Release check** — at launch WealthyTUI asks GitHub for the latest release. If it is newer, a red `[Update Available]` button appears next to `[Regex]`; clicking opens the release page. Up-to-date builds show nothing. Use `--no-update-check` or `WEALTHYTUI_NO_UPDATE_CHECK=1` to skip the check.
- **Local history** — every sync is stored in SQLite with the item quantities and prices at that time.
- **Hourly progress** — quantity-based gains, so market moves do not look like farming.

## Requirements

- Rust (stable) and Cargo.
- A Path of Exile 1 account.
- A terminal with graphics-protocol support for item and gem icons — Kitty, WezTerm, Ghostty,
  iTerm2, or a terminal that advertises Sixel support. Without one the app still works and shows coloured glyphs
  instead; see [Terminal images and icons](#terminal-images-and-icons).
- PoE2 stashes are not exposed by the official API yet (HTTP 404 as of 2026-11-28). The client is
  wired for the `poe2` realm and will use it automatically when GGG enables it; until then use the
  offline mock source (`--source mock --game poe2`) to explore the UI.

## Regex data and offline use

The `[Regex]` popup loads its modifier catalogs once and then works from the local cache. Use
`[Refresh]` to update them. Vendor pages need no data at all.

| Game | Pages | Cached data |
|---|---|---|
| PoE 2 | Tablets, Waystones, Vendor | `tablet/Generated.Tablet.ENGLISH.min.json`, `waystone/Generated.Waystone.ENGLISH.min.json` |
| PoE 1 | Vendor, Gems, Map mods | `gems/Generated.Gems.ENGLISH.min.json`, `mapmods/Generated.Map.ENGLISH.min.json` |

For a fully offline install, download those JSON files once and point `--regex-data` at a folder:

```bash
# PoE 1
mkdir -p ~/.local/share/wealthytui/regex-data/poe1
# save the files as poe1/gems.json and poe1/maps.json
wealthytui --game poe1 --regex-data ~/.local/share/wealthytui/regex-data

# PoE 2
mkdir -p ~/.local/share/wealthytui/regex-data/poe2
# save the files as poe2/tablet.json and poe2/waystone.json
wealthytui --game poe2 --regex-data ~/.local/share/wealthytui/regex-data
```

The original `Generated.*.ENGLISH.min.json` names and the older flat `tablet.json`/`waystone.json`
layout are accepted too.

poe.re is AGPL-3.0, so its generated data is never committed to this MIT repository. Gem icons use a
name → official `web.poecdn.com` art-path map in `assets/gem_icons.json`; the images themselves are
fetched on first view and cached under `<data>/cache/icons`, never vendored.

## Terminal images and icons

Item icons and the larger loot-breakdown images are drawn through the terminal's native graphics
protocol, not as Unicode characters. At startup WealthyTUI asks the terminal what it supports:

- **Kitty graphics protocol** — Kitty, WezTerm, Ghostty;
- **iTerm2 inline images** — iTerm2;
- **Sixel** — terminals whose environment advertises Sixel support.

If the terminal does not advertise one of these protocols, images are turned off for the session and
the app logs why. Inside `tmux` images are also disabled. In that text-only mode the item table drops
the icon column and the loot breakdown uses its coloured category glyphs; everything else works
normally. `--no-icons` forces the same mode. An individual icon that fails to download or decode
also falls back to a glyph, so a slow or offline network never blocks the UI.

## Quick start

```bash
git clone https://github.com/jonjonjon-afk/WealthyTUI.git
cd WealthyTUI
cargo build --release
```

Optionally install it on your `PATH` so you can run `wealthytui` from anywhere:

```bash
cargo install --path .
```

Try it with synthetic data first — no account or network needed:

```bash
./target/release/wealthytui --source mock --demo-history 30d
```

For your real stash, just start the app:

```bash
./target/release/wealthytui
```

On the first launch it uses the project URL as the GGG API `User-Agent` contact (override it with
`GGG_API_CONTACT` or `--oauth-contact`) and opens GGG's consent page in your browser. Later launches
reuse the saved token and do not open a browser unless the session has expired.

## Connecting your account

Your normal Steam/GGG login happens on the Path of Exile website. WealthyTUI only receives a token for
`account:leagues` and `account:stashes`.

The first launch opens the consent page automatically. GGG requires an identifiable User-Agent
contact for every API request (it is not your game login). WealthyTUI uses the project URL
`https://github.com/jonjonjon-afk/WealthyTUI` as that contact; `GGG_API_CONTACT` or
`--oauth-contact` overrides it, and an override is remembered in
`<config>/wealthytui/oauth-contact` with mode `0600`. If you prefer
the command-line flow, or need to sign in again later:

```bash
./target/release/wealthytui auth oauth login --oauth-contact you@example.com
./target/release/wealthytui auth oauth check
./target/release/wealthytui auth oauth check --game poe2   # PoE2 realm probe; 404 until GGG enables it
./target/release/wealthytui auth oauth logout
```

The token is stored in `<config>/wealthytui/ggg-oauth.json` with mode `0600` on Unix. On Windows it
inherits the ACL of your user profile directory instead. Access tokens last about 10 hours and
refresh tokens about 7 days. Revoke the grant on your
[Path of Exile applications page](https://www.pathofexile.com/my-account/applications) if needed.

If the default redirect (`http://localhost:8080`) is busy, register another local URI and pass
`--oauth-redirect`.

## Using WealthyTUI

### Track tabs

A large stash can have hundreds of tabs. Sync only the ones you care about:

1. Click `[Track …]`.
2. Click up to 10 tabs.
3. Click `[Save]` to save the selection and sync those tabs.

If nothing is tracked, a sync reads no tabs. Click `[League: … ▾]` in the tracker to switch leagues.

### Sync

- Press `s` or click `[⟳ Sync]`.
- Saving tracked tabs also starts a sync.
- No auto-sync timer or config option.

WealthyTUI follows GGG's rate-limit headers and never retries an auth failure. With 10 tracked tabs a
sync is only a few requests.

### Threshold

Click `[Threshold]` to set a minimum stack value in chaos. After prices load, items below that value
are skipped in the next snapshot. Leave it blank to include everything.

### Regex builder

Click `[Regex]` in the toolbar to open the builder for the active game:

- **PoE 2:** Tablets, Waystones, Vendor.
- **PoE 1:** Vendor, Gems, Map mods.

Click the generated string or `[Copy]` to copy it. `[Clear]` sits directly under `[Copy]` and resets
the active page only. `[Refresh]` updates the catalogs; Vendor pages need no data.

`[Saved]` sits next to the last tab. `[Save current]` asks for a name and stores the current regex in
SQLite, scoped to the active game. Saved rows have `[Copy]` and `[Del]`. The PoE 1 and PoE 2 lists are
completely separate.

Gem rows use the gem's official icon when the terminal supports images. Icons are fetched once and
cached; in tmux or with `--no-icons` they fall back to coloured glyphs.

### Price history

Right-click any item row for its poe.ninja market history. The popup shows the exchange rate and
volume, a daily price chart, and volume bars. Hover the chart for a value readout that follows the
cursor; close it by clicking outside, clicking `[Close]`, or pressing `Esc`.

<p align="center">
  <img src="price-history.png" width="900" alt="WealthyTUI price-history popup showing the Divine Orb to Chaos Orb exchange rate, daily chart and volume bars">
</p>

### Controls

The UI is mouse-first. Only three global keyboard shortcuts remain:

| Key | Action |
|---|---|
| `/` | Focus search |
| `s` | Sync |
| `q` | Quit |

Text fields accept normal typing and backspace; `Ctrl+C` also quits. Everything else is clicked:

- Click chips to filter; hover a chip to see its total.
- Click headers to sort, checkboxes to include/exclude rows, and rows to copy an item name.
- **Right-click a row** for its price-history popup. It shows the poe.ninja exchange rate, volume,
  daily line chart and volume bars. Close it by clicking outside, clicking `[Close]`, or pressing
  `Esc`; no other key acts while it is open.
- Click `[Filters]`, `[Threshold]`, `[Track …]`, `[⟳ Sync]` and the chart/breakdown toggles.
- In `[Regex]`, click a condition/gem/mod or the generated string to copy; `[Saved]` stores named
  regexes, and `[Clear]` under `[Copy]` resets the active page.
- Click tracker rows, `[Save]`, `[Clear all]`, `[Show remove-only]` and `[Close]`.
- Wheel over the item table, tracker list, league picker or chart.
- Hover breakdown icons and chart columns for a readout. Both the wealth chart and the price-history chart show a tooltip that follows the cursor horizontally and vertically.

## Data, prices and privacy

- Prices come from **poe.ninja**, cached for at least 5 minutes. The price-history popup calls
  poe.ninja's detail routes lazily, at most once per right-click, and caches each item for five
  minutes. Those detail routes are used by the website but are not part of poe.ninja's documented
  public API, so a failure there only affects the popup, never a sync.
- Snapshot history stays in a local SQLite database under your data directory. The tiny
  `detailsId`/type references needed for the popup are stored with the league so it keeps working
  after a restart.
- Item icons come only from `web.poecdn.com`, lazily and off the UI thread. No session token or cookie
  is sent to the image host.
- Logs go to a local file; they are never printed over the TUI.

## Troubleshooting

| What you see | What to do |
|---|---|
| `No tracked tabs` | Click `[Track …]`, tick up to 10 tabs and click `[Save]`. |
| `EXPIRED` from `auth oauth check` | Run `wealthytui auth oauth login` again. |
| `FORBIDDEN` / `403` | The token lacks `account:stashes`. Re-run `auth oauth login`; if GGG still omits it, the OAuth client scope needs enabling. |
| `429` / rate limited | Wait; the app honours `Retry-After` and GGG's windows. Fewer tracked tabs keep syncs small. |
| `n/a` for a range | You need at least two snapshots, at least 15 minutes apart. |
| `No poe.ninja price history for …` | poe.ninja has no detail line for that item/league. The table and snapshot are unaffected. |
| Price history says rate-limited | Wait for the countdown, then click `[Retry]` in the popup. |
| PoE2 is unavailable | GGG has not exposed the `poe2` stash realm yet (HTTP 404). The client will use it when it appears; use `--source mock --game poe2` meanwhile. |
| No item icons | Icons need terminal image support (Kitty, WezTerm, Ghostty, iTerm2, or a Sixel terminal). Run outside `tmux` and make sure `--no-icons` is not set. Without image support, the table omits the icon column and the breakdown shows coloured glyphs. |
| Gem icons missing | Same terminal-image requirement as item icons. Inside `tmux` or with `--no-icons`, gems use coloured glyphs. |
| "Terminal too small" | Make the window bigger. 110×100 is the comfortable size; the minimum is 50×30. |

## Development

```bash
make check       # fmt + clippy -D warnings + all tests under temporary config/data roots
make demo        # cargo run -- --source mock --demo-history 30d
make e2e         # drive the real binary in tmux and save captures locally
make live-smoke  # ignored network tests; never part of make check
```

The code is split into a library and a thin `main.rs`: money/model/aggregation, SQLite storage,
providers (GGG, poe.ninja, mock), app state, input, rendering and the non-blocking event loop. Time is
injected through a clock so history ranges are testable, and providers are traits so the UI does not
care which source is active.

Run `wealthytui --help` for advanced flags. Planning and evidence notes stay local under `docs/` and are
not published.

### Releasing

Release tags use `v<MAJOR>.<MINOR>.<PATCH>` — for example `v0.1.2`. The launch check reads GitHub's
`releases/latest` tag and accepts `v0.1.2`, `0.1.2`, `wealthytui-v0.1.2` and `wealthytui-0.1.2`;
prefixed forms are kept so an older convention cannot silently disable the `[Update Available]`
button. Prerelease tags are only offered to prerelease builds, and unrelated tags are ignored.
Bump `Cargo.toml`'s version to match the tag before publishing: the check compares the release
against the version compiled into the running binary.

## PoE2 and the legacy integration

PoE2 is expected to use the same official API with a `poe2` realm. The client already builds
`/account/leagues/poe2` and `/stash/poe2/<league>`, so no code change is needed when GGG enables it.
On 2026-11-28 those paths answer HTTP 404, and `wealthytui auth oauth check --game poe2` reports that
plainly. PoE2 pricing and the price-history popup already work against poe.ninja, and
`--source mock --game poe2` exercises the whole UI offline. The old Wealthy Exile / Zen Browser
cookie integration is no longer shipped; `--source live` and the legacy
`auth check|login|logout` commands report that they are archived.

## License

MIT. See [`LICENSE`](LICENSE).
