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
- PoE 2 stash sync will work once GGG exposes the official API. The PoE 2 regex builder and the
  offline demo (`--source mock --game poe2`) work now.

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
tracker, league picker or chart. `Ctrl+C` also quits.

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
- Snapshot history stays in a local SQLite database under your data directory.
- Item icons come only from `web.poecdn.com` and are fetched off the UI thread.
- Logs stay in a local file and are never printed over the TUI.

## Troubleshooting

| What you see | What to do |
|---|---|
| `No tracked tabs` | Click `[Track …]`, tick up to 10 tabs and click `[Save]`. |
| `429` / rate limited | Wait; the app honours GGG's rate-limit windows. Fewer tracked tabs keep syncs small. |
| `n/a` for a range | You need at least two snapshots, at least 15 minutes apart. |
| `No poe.ninja price history for …` | poe.ninja has no detail line for that item/league. The table and snapshot are unaffected. |
| PoE 2 is unavailable | GGG has not exposed the `poe2` stash realm yet. Use the PoE 2 regex builder or `--source mock --game poe2` meanwhile. |
| No item icons | Icons need terminal image support. Run outside `tmux` and make sure `--no-icons` is not set. |
| "Terminal too small" | Make the window bigger. 116×50 is the recommended size; the minimum is 50×30. |

## Development

```bash
make check       # fmt + clippy -D warnings + all tests under temporary config/data roots
make demo        # cargo run -- --source mock --demo-history 30d
make e2e         # drive the real binary in tmux and save captures locally
make live-smoke  # ignored network tests; never part of make check
```

`wealthytui --help` lists the advanced flags. Planning and evidence notes stay local under `docs/`
and are not published.

### Releasing

Release tags use `v<MAJOR>.<MINOR>.<PATCH>`, for example `v0.1.3`. The launch check reads GitHub's
`releases/latest` tag and accepts `v0.1.3`, `0.1.3`, `wealthytui-v0.1.3` and
`wealthytui-0.1.3`; prefixed forms are kept so an older convention cannot silently disable the
`[Update Available]` button. Prerelease tags are only offered to prerelease builds, and unrelated
tags are ignored. Bump `Cargo.toml` to match the tag before publishing: the check compares the
release against the version compiled into the running binary.

## License

MIT. See [`LICENSE`](LICENSE).
