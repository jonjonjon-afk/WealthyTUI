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
- PoE 2 stash sync will work once GGG exposes the official API. Until then, picking PoE 2 in the
  app uses the temporary [screen source](#poe-2-screen-source-temporary), which reads the fixed
  premium tabs from the game window. The PoE 2 regex builder and the offline demo
  (`--source mock --game poe2`) also work now.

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

### PoE 2 screen source (temporary)

GGG does not expose the PoE 2 stash realm yet. On Linux/XWayland the fixed premium tabs can be read
from the game window instead. The supported tabs are **Currency, Fragments, Essence, Delirium,
Ritual, Runes, Kalguuran Runes, Soul Cores, Idols and Ancient Augments**.

Start the app normally and click **PoE2** in the game toggle; that switches to the screen source and
its own `screen.sqlite3` database. Click **PoE1** to go back to the official API. You can also start
directly on it with `wealthytui --game poe2` or force it with `--source screen`.

The screen source is always Path of Exile 2. The league defaults to `Forbidden Rites`; pass
`--league "Other League"` if you play a different one (the screen database remembers the league of
its latest snapshot on later launches).

Open one of the supported tabs in game, focus WealthyTUI on your other monitor, and press `s` (or
click `[⟳ Sync]`). The normal `[Track]` popup and league picker are still there; the popup lists the
tabs seen so far and the current PoE 2 leagues from poe.ninja. GGG's PoE 2 league endpoint still
returns HTTP 404 (even with `account:leagues`), so the official API cannot supply this list yet.
Pick a league and press `s` to read the open tab into that league. The app captures the game window,
recognises the tab from its grid, reads the stack counts, prices them with poe.ninja and stores a
normal snapshot in `screen.sqlite3`.

Each sync reads the tab that is open and **merges** it into the snapshot for the league. Tabs that
were not read in that pass are carried forward and marked with `*` on the chip until you read them
again. A tab's first sighting is a baseline: its holdings are not counted as a one-off gain.

Requirements and limits:

- Linux with XWayland (the game runs through Steam/Proton), `xdotool` and ImageMagick's `import`.
- 2560×1440, 100% UI scale, borderless/windowed. The digit atlas is calibrated for this render.
- The nine owned premium tabs plus Currency. Expedition, Breach and Abyss are not owned, and the
  paged Tablets/Trials/Wombgifts tabs are out of scope. Variable/unnamed slots are not counted;
  Ancient Augments has five named fixed slots, and its other slots stay untracked until named.
- The read is passive: a screenshot read locally. No input is injected and nothing is sent to the
  game. There is no background watcher; a snapshot is written only when you press `s`.
- Every slot the reader sees gets a status. If a filled tracked stack cannot be counted, the status
  line names the slot(s) and says how many stacks are excluded; filled unnamed slots are reported
  separately. Nothing disappears silently.
- Item icons come from the poe.ninja price metadata (PoE 2 icons are served from
  `assets.poe.ninja`). Items that poe.ninja does not illustrate keep a blank icon cell. Every screen
  tab chip is purple (`#b06ad9`).
- When GGG exposes the official PoE 2 API, the app will use it for PoE 2 instead of the screen
  source (the PoE2 routing hook is one function). The screen history stays in its own database and
  is not mixed with the official one.

`--screen-fixture <PNG>` reads a saved screenshot instead of the live window (useful for testing);
`--screen-window "Path of Exile 2"` overrides the window match. `--screen-debug <DIR>` writes the
raw frame, an overlay, a per-slot JSON report and unresolved count masks for every scan.
`wealthytui screen-check --captures <DIR> --expected <JSON>` runs the same reader offline over a
folder of captures and prints correct / wrong / unresolved counts per tab. Attribution for the MIT
layout and frame assets is in [`THIRD_PARTY.md`](THIRD_PARTY.md).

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

## License

MIT. See [`LICENSE`](LICENSE).

Contributor notes live in [`CONTRIBUTING.md`](CONTRIBUTING.md); release steps are in
[`RELEASING.md`](RELEASING.md).
