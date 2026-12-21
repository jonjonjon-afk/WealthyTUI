# WealthyTUI

**A local-first Path of Exile stash dashboard for your terminal.**

WealthyTUI reads your Path of Exile stashes from Grinding Gear Games' official API, prices them with
poe.ninja, and shows what your stash is worth in Divine Orbs. It keeps its own snapshot history in
SQLite, so your progress stays on your machine.

<p align="center">
  <img src="screenshot_main.png" width="900" alt="WealthyTUI showing total wealth, hourly progress chart, loot breakdown and the sortable item table">
</p>

> Not affiliated with or endorsed by Grinding Gear Games. Path of Exile is a trademark of Grinding
> Gear Games.

## What you get

- **Official GGG API** — OAuth 2.0 with PKCE. No password sharing, no cookie scraping.
- **Public PoE 2 trade-tab source** — temporary PoE 2 support through public premium/merchant tabs
  priced at ordered markers (`1:mirror` default; e.g. 1–4 mirror for separate tabs), configured
  in the app with `[Public]`.
- **Manual sync only** — no background timer. Press `s` or click `[⟳ Sync]`.
- **Tracked tabs** — sync up to 10 tabs per league.
- **Wealth in Divine Orbs** — total, per hour, and Lifetime / 1D / 7D / 30D ranges.
- **Loot breakdown** — category tiles with images (or coloured glyphs).
- **Sortable item table** — search, filter, exclude rows and copy item names.
- **Price-history popup** — right-click an item for its poe.ninja chart and volume.
- **Regex builder** — PoE 2 (Tablets, Waystones, Vendor) and PoE 1 (Vendor, Gems, Map mods).
- **Named saved regexes** — save the current regex and copy or delete it later.
- **Local history** — every sync is stored in SQLite with item quantities and prices.

## Requirements

- Rust (stable) and Cargo, when building from source.
- A Path of Exile account.
- Optional: a terminal with Kitty, iTerm2 or Sixel image support for item and gem icons.
  Without it the app shows coloured glyphs instead; see
  [Terminal images and icons](#terminal-images-and-icons).
- PoE 2 currently uses the temporary **public trade-tab source** (public premium/merchant tabs
  with a fixed marker price); GGG has not exposed the official PoE 2 stash realm yet. The PoE 2
  regex builder and the offline demo (`--source mock --game poe2`) also work.

## Quick start

```bash
git clone https://github.com/jonjonjon-afk/WealthyTUI.git
cd WealthyTUI
cargo build --release
```

Optionally install it on your `PATH`:

```bash
cargo install --path .
```

Try it with synthetic data — no account needed:

```bash
./target/release/wealthytui --source mock --demo-history 30d
```

For your real stash, start the app:

```bash
./target/release/wealthytui
```

The first launch opens GGG's consent page in your browser. Later launches reuse the saved token.

## Using WealthyTUI

### Track tabs

1. Click `[Track …]`.
2. Click up to 10 tabs.
3. Click `[Save]` to save the selection and sync those tabs.

Click `[League: … ▾]` in the tracker to switch leagues.

### Public PoE 2 tabs (temporary)

While GGG has not exposed the official PoE 2 stash realm, selecting PoE 2 (or
`--source public --game poe2`) uses the public trade2 listings of your account:

1. In Path of Exile 2, make the tabs you want counted **public premium/merchant tabs** and give
   every item in each tab a **fixed marker price**. You can use the same marker for several tabs
   or a different marker per tab (for example Currency `1 mirror`, Essence `2 mirror`, Ritual
   `3 mirror`, Delirium `4 mirror`).
2. In WealthyTUI, click `[Public]` in the toolbar.
3. Enter your account handle (`Name#1234`) and an ordered, comma-separated markers list such as
   `1:mirror=Currency, 2:mirror=Essence, 3:mirror=Ritual, 4:mirror=Delirium` (`amount:currency`
   or `amount:currency=Tab name`), then click `[Save]`. The optional `=Tab name` labels the tab
   and chip for listings matching that marker (without it the stash tab name from the API is
   used). The values are stored locally in SQLite (`public.sqlite3`) and apply on the next Sync.
   The **first marker has priority**: markers are searched and fetched in list order, and tab
   chips appear in marker order (Currency, Essence, Ritual, Delirium for that example).
   `[Clear]` clears the account and resets the markers list to `1:mirror`; `[Close]`, clicking
   outside, or `Esc` closes the popup.
4. Click `[⟳ Sync]` (or press `s`). Only public tabs/listings matching the configured account and
   exact configured markers are counted.

Limitations and warnings:

- Public listings are visible to other players and could receive whispers. Use a deliberately high
  marker (default `1:mirror`). The app does not modify your stash or listing prices.
- The listing/marker price is **not** item value. All values come from poe.ninja.
- **Public tabs only:** private tabs, unpriced items and tabs at any other price are not counted.
- An `=Tab name` label applies to every listing at that marker; use one marker per tab if you want
  a distinct chip name for each tab. Without a label the API's stash tab name is shown.
- A configured marker with no public listings is skipped with a warning; if a marker fails during
  a sync (for example rate limited), the whole sync aborts and keeps the last good snapshot
  (all-or-nothing, with the first marker tried first).
- Trade search/fetch results are capped per request (100 search IDs / 10 fetch IDs). The scanner
  splits queries to fetch all listings; stackable items are split by stack size first to avoid
  wasted facet queries. If a scan cannot be made complete it shows an error and writes no
  snapshot, keeping the last good data. Listings that vanish between search and fetch are skipped
  with a warning.
- No account configured, empty results, rate limits, timeouts, 403/500 and malformed responses show
  a readable status message while keeping the last good snapshot.
- PoE 1 stays on the official GGG API and `ggg.sqlite3`; switching back to PoE 1 from the game
  toggle returns to GGG. `--source public --game poe1` is a typed error.

### Sync

Press `s` or click `[⟳ Sync]`. Saving tracked tabs also starts a sync. There is no auto-sync timer.

### Threshold

Click `[Threshold]` to set a minimum stack value in chaos. Items below that value are skipped in the
next snapshot. Leave it blank to include everything.

### Regex builder

Click `[Regex]` in the toolbar to open the builder for the active game:

- **PoE 2:** Tablets, Waystones, Vendor.
- **PoE 1:** Vendor, Gems, Map mods.

Click the generated string or `[Copy]` to copy it. Every page has `[Copy] [Clear]` together; `Clear`
resets the active page and its search. Filters start unchecked. `[Refresh]` updates the catalogs.

`[Saved]` sits next to the last tab. `[Save current]` asks for a name and stores the regex in SQLite,
scoped to the active game. Saved rows have `[Copy]` and `[Del]`.

Gem rows use the gem's official icon when the terminal supports images; otherwise they use coloured
glyphs.

<p align="center">
  <img src="screenshot_regex.png" width="900" alt="WealthyTUI PoE 1 regex builder showing the map-mod filters, generated regex and copy controls">
</p>

### Price history

Right-click any item row for its poe.ninja market history: exchange rate, volume, a daily price
chart and volume bars. Hover the chart for a value readout. Close it by clicking outside, clicking
`[Close]`, or pressing `Esc`.

<p align="center">
  <img src="price-history.png" width="900" alt="WealthyTUI price-history popup showing the Divine Orb to Chaos Orb exchange rate, daily chart and volume bars">
</p>

### Controls

| Key | Action |
|---|---|
| `/` | Focus search |
| `s` | Sync |
| `q` | Quit |

The UI is mouse-first. Click chips to filter, headers to sort, checkboxes to include/exclude rows,
and rows to copy an item name. Right-click a row for price history. Wheel over the item table,
tracker, league picker or chart. `[Public]` opens the account/marker configuration modal for the
public PoE 2 source. `Ctrl+C` also quits.

## Terminal images and icons

Item icons and loot-breakdown images use the terminal's native graphics protocol:

- **Kitty graphics protocol** — Kitty, WezTerm, Ghostty.
- **iTerm2 inline images** — iTerm2.
- **Sixel** — terminals that advertise Sixel support.

If the terminal does not support one of these, images are disabled for the session and the app uses
coloured glyphs. Images are also disabled inside `tmux`; `--no-icons` forces text-only mode. A
failed icon download falls back to a glyph, so the UI never blocks. The PoE 1 Vendor regex page
also uses the embedded socket/link art: chains are composited per row with the link drawn over the
sockets, and text-only terminals keep the coloured glyph chain.

## Data, prices and privacy

- Prices come from **poe.ninja**, cached for at least 5 minutes. Price-history detail routes are
  cached for five minutes and only affect the popup if they fail.
- Public PoE 2 mode makes unauthenticated requests to the official trade2 endpoints using your
  configured account handle and ordered markers; listing prices are never used for valuation. No
  GGG credentials or browser cookies are sent. The account handle/markers are stored locally in
  the `settings` table of `public.sqlite3`.
- Snapshot history stays in a local SQLite database under your data directory.
- Item icons come only from `web.poecdn.com` and `assets.poe.ninja` (PoE 2) and are fetched off
  the UI thread.
- Logs stay in a local file and are never printed over the TUI.

## Troubleshooting

| What you see | What to do |
|---|---|
| `No tracked tabs` | Click `[Track …]`, tick up to 10 tabs and click `[Save]`. |
| `429` / rate limited | Wait; the app honours GGG's rate-limit windows. Fewer tracked tabs keep syncs small. |
| `n/a` for a range | You need at least two snapshots, at least 15 minutes apart. |
| `No poe.ninja price history for …` | poe.ninja has no detail line for that item/league. The table and snapshot are unaffected. |
| PoE 2 is unavailable | GGG has not exposed the `poe2` stash realm yet. The PoE 2 default path uses the public trade-tab source; see [Public PoE 2 tabs](#public-poe-2-tabs-temporary). |
| `No public account configured` | Click `[Public]`, enter your `Name#1234` account handle and comma-separated markers list, then click `[Save]`. |
| `No public listings found` | Make sure the marker tabs are public premium/merchant tabs and every listed item has exactly one of the configured marker prices. |
| `public scan incomplete` | Too many listings for the query budget/facets; split the marked tabs or retry. No partial snapshot is written. |
| Public trade rate limited | Wait for the retry delay; the app honours trade2 search/fetch rate-limit headers. Fewer marked listings makes scans smaller. |
| No item icons | Icons need terminal image support. Run outside `tmux` and make sure `--no-icons` is not set. |
| "Terminal too small" | Make the window bigger. 116×50 is the recommended size; the minimum is 50×30. |

## License

MIT. See [`LICENSE`](LICENSE).

Contributor notes live in [`CONTRIBUTING.md`](CONTRIBUTING.md); release steps are in
[`RELEASING.md`](RELEASING.md).
