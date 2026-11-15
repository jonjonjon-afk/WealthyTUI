# HANDOVER — wealthytui

Last updated: 2026-11-14, end of the "official API + tab tracker" session.
Read this first, then `AGENTS.md`, `docs/SPEC.md`, `docs/PROGRESS.md` (M9/M10), `docs/api-notes.md` §10,
and `docs/evidence/M9.md`.

---

## 1. What the app is now

A Rust TUI that reads **Path of Exile 1 stashes from GGG's official OAuth API**, prices them with
**poe.ninja**, and shows wealth in Divine Orbs. The default source is now `--source ggg`.

The old **Wealthy Exile integration is archived, not deleted**:

```
archived/
├── providers/wealthy.rs   (HTML/RSC parser, site sync)
├── zen.rs                 (Zen browser cookie login)
├── login.rs               (cookie helper)
├── credentials.rs         (cookie store)
├── auth.rs                (auth check / session validation)
└── README.md              (what it did + how to restore it)
```

Nothing in `archived/` is compiled. `--source live` and `auth check|login|logout` fail with a clear
"archived" message pointing at `--source ggg` / `auth oauth login`.

**PoE2 has no live source.** The official stash API is PoE1-only; `--game poe2` points at
`--source mock` (offline synthetic data).

---

## 2. Current user workflow

Everything runs from the repo:

```bash
cd /home/wps/Projects/wealthy
cargo build --release          # IMPORTANT: rebuild; a stale release binary caused confusion before

./target/release/wealthytui     # default: --source ggg --game poe1
```

First-time login is automatic: the first run asks for a contact email (unless `--oauth-contact` or
`GGG_API_CONTACT` is set), opens the GGG consent page and saves the token before the TUI starts. If
you need to sign in again, the manual command is still available:

```bash
./target/release/wealthytui auth oauth login --oauth-contact <email>
./target/release/wealthytui auth oauth check
```

- Token: `~/.config/wealthytui/ggg-oauth.json`, mode `0600`.
- Database: `~/.local/share/wealthytui/ggg.sqlite3`.
- The OAuth client is the registered public PKCE client `archpoe2currencytracker`, redirect
  `http://localhost:8080`. If port 8080 is busy (qBittorrent Web UI was), stop that program or
  register another local URI and pass `--oauth-redirect http://localhost:PORT`.
- Granted scopes are `account:leagues account:stashes` (verified live).

### Tab tracker (the main UI model)

- Up to **10 tracked tabs per game + league**.
- A sync reads **only those tabs**; nothing tracked means **read no tabs**
  (`SyncError::NoTrackedTabs`, no snapshot written).
- The tracker reads the league + full tab list itself (one `/account/leagues` + one
  `/stash/<league>`), so it works before the first sync.
- On a first start with nothing tracked, the tracker opens automatically.
- The league is pinned when you press `Enter` (Save), so the next sync reads that league.

Keys:

| Key | Action |
|---|---|
| `/` | focus the search field |
| `s` | sync (manual only; no auto-sync) |
| `q` | quit |
| `Ctrl+C` | quit |

WealthyTUI is mouse-first. Everything else is clicked: `[Track …]`, tracker rows, `[Save]`,
`[Clear all]`, `[Show remove-only]`, `[Close]`, `[League: … ▾]`, `[Filters]`, `[Threshold]`,
`[⟳ Sync]`, chart/breakdown toggles and snapshot rows. Text fields accept typing/backspace; the
search field uses Esc/Enter to leave. Hover breakdown icons, chart columns and tab chips for
tooltips.

Tab chips only filter the table. They never change tracking and never start a sync; tracking is
changed in the tracker popup, and a sync starts only from `[⟳ Sync]` or from saving tracked tabs.
A manual sync always uses the league and tracked tabs currently shown in the app, not a stale
`config` value.
The `[Track <count>/10]` button now lives in the toolbar next to `[Threshold]`.

---

## 3. Rate limits (important, verified live)

GGG reports, per request:

```
X-Rate-Limit-Policy: stash-list-request-limit
X-Rate-Limit-Rules: Account
X-Rate-Limit-Account: 10:15:60,30:60:300
X-Rate-Limit-Account-State: <hits>:<period>:<restricted>
```

`src/providers/ratelimit.rs` implements a **sliding window** from those headers: it records every
request it sends and waits until each window can accept one more. Do not regress to "send then back
off"; the live server rejects the 11th hit in 15 s with `429` and `Retry-After`, and the 300 s rule
can outlast a shorter `Retry-After`. Live observations are in `docs/evidence/M9-rate-limits.md`.

Because of the limiter, **10 tabs + 2 list reads is fine**; a 315-tab read is paced over ~10 min.
This is why tracking exists.

---

## 4. Architecture map (where to change things)

| Area | Files |
|---|---|
| Core data | `src/model.rs` (`StashTab` now has optional `kind`) |
| Official provider | `src/providers/ggg.rs` (`leagues`, `tab_list`, `load_stash`, tab filter, null-stash handling) |
| Rate limiter | `src/providers/ratelimit.rs` |
| OAuth | `src/oauth.rs` (PKCE, loopback, token store, refresh, Zen/xdg-open launcher) |
| Tracker state | `src/tabs.rs` (`TabTracker`, remove-only filter, cap, scroll) |
| Store | `src/store.rs` (schema v7: `tracked_tabs.kind`, `snapshot_tabs.kind`) |
| State/actions | `src/app.rs` (`Action`, `AppState`, `update`; tracker/league actions) |
| TUI loop | `src/tui.rs` (background tracker fetch, save→sync, league pinning) |
| UI | `src/ui.rs` (`render_tracker`, `render_wealth`, key help) |
| Theme | `src/theme.rs` (rounded popup frames, dim backdrop, buttons) |
| CLI | `src/cli.rs` (global `--league`, `--oauth-*`, `--all-tabs`, `tabs` subcommand) |
| Archived | `archived/` (not compiled) |

Important implementation details:

- **`tracked_tabs` is authoritative for `--source ggg`.** `tracked_tab_filter` in `main.rs` returns
  `Some(vec![])` when nothing is tracked, and the provider answers with `NoTrackedTabs` after
  reading the tab list. `--all-tabs` restores "read everything".
- **`tracker_fetched`** in `AppState` distinguishes a full provider tab list from a tracker built
  from the synced snapshot. A snapshot only contains tracked tabs, so opening the tracker refetches
  the full list once per session. Do not remove this without retesting the "list shrank after 10
  tabs" bug.
- **Saving pins `config.league` and `config.request.league`.** Without that, the sync used the
  stored/current league (Covens) while the tabs were from Standard.
- **The tracker popup absorbs clicks and wheel events** on its whole rect; the table behind must not
  scroll or close it.
- **`kind`** (`CurrencyStash`, `MapStash`, …) is carried in `StashTab`, saved in `tracked_tabs` and
  `snapshot_tabs`, and shown in the tracker.
- **Remove-only tabs are hidden by default** (`TabTracker.hide_remove_only = true`); tracked hidden
  tabs stay tracked and count toward the 10. `h` toggles. The preference is **not persisted** yet.

---

## 5. How to test

```bash
make check     # fmt + clippy -D warnings + all tests under temp HOME/XDG. MUST be green.
make e2e       # tmux captures; mock/poe1 only
```

- Do **not** run bare `cargo test` without setting temp `HOME`/`XDG_CONFIG_HOME`/`XDG_DATA_HOME`
  (`tests/isolation_guard.rs` fails on purpose).
- `/tmp` is a 16 GB tmpfs. Use one reusable dir, e.g.
  `XDG_CONFIG_HOME=/tmp/wealthytui-test/config XDG_DATA_HOME=/tmp/wealthytui-test/data HOME=/tmp/wealthytui-test/home`,
  instead of a fresh `mktemp -d` per run (repeated cargo registry copies filled /tmp once).
- Live checks hit the real API and use the real token. `make check` must never hit the network.
- `scripts/tmux_m4.py` / `tmux_faults.py` drive the real screen with SGR mouse events; use them as
  templates for new e2e checks.

Current state (last run): `make check` **257 library tests**, 11 CLI, 51 UI, 2 ignored, exit 0;
`make e2e` exit 0. Commits: `437fae7`, `e94e63a` (tracker fixes), `1eec5d7` (league/tabs before
sync), `c3e3667` (tab kinds), `d1e3441` (archive), `bf171db` (default source).

---

## 6. Open items / next steps (in suggested order)

1. **Persist the remove-only preference** (currently resets each session). Add it to `settings`
   (`store.setting`/`set_setting`) or to the tracker load path.
2. **Verify a real 10-tab sync end-to-end.** 1-tab and 8/10 tick/list behavior were verified live;
   a full 10-tab save → sync should take a few seconds and may hit the 10/15 s window once. Confirm
   the limiter paces rather than 429s.
3. **Clean the remaining Wealthy Exile text in CLI help.** `--no-site-sync`,
   `auth check|login|logout` descriptions still say Wealthy Exile. The commands themselves already
   reject with "archived"; only the help text is stale.
4. **PoE2.** There is no live PoE2 stash API. Keep `--source mock` for offline PoE2. Do not invent a
   route.
5. **Delete `archived/`** only after the official path has been in daily use and the user is sure.
   `archived/README.md` lists what restoring needs.

The old dead Settings popup is gone: `t`/`[Threshold]` now sets a minimum stack value that is applied
to official-API items after pricing (`sync::apply_threshold`), and the tracker shows each tab's
provider colour.

Known cosmetic caveat: at 53 columns the tracker summary line truncates (`Nothing tracked = syncs
read no tabs. Tick u…`); the full hint is in the popup title/footer. Not a blocker.

---

## 7. User preferences / constraints from this session

- The user runs `./target/release/wealthytui` and expects **release rebuilds** after changes.
- They want **small, one-at-a-time changes with a report after each**.
- They use **Zen Browser** and log in with **Steam**; the OAuth login opens a Zen tab.
- They play **Standard** (current league is Covens but the real stash is Standard, 315 tabs, 276
  remove-only). Do not assume Covens has tabs.
- They specifically asked for:
  - max 10 tracked tabs, nothing tracked = read no tabs;
  - remove-only hidden as an option;
  - clickable shortcut labels;
  - no Wealthy Exile references in the UI;
  - preserving the old code in `archived/` rather than deleting it.
- Evidence rules still apply: only claim something works if the command was run and the output is in
  `docs/evidence/`. `docs/` is gitignored, so evidence is local to this machine.

---

## 8. Exact commands for the next live check

```bash
cd /home/wps/Projects/wealthy
cargo build --release
./target/release/wealthytui auth oauth check
# expect: OK user=<account> league=<current> tabs=<n> scopes=account:leagues account:stashes

./target/release/wealthytui tabs --league Standard | head
# lists tab ids/names/types and the tracked ones (0 = nothing tracked)

./target/release/wealthytui --league Standard
# k -> tick tabs -> Enter -> watch "Stash synced just now" and Items N
```

If the tracker ever shows only the tabs you already track, the session's full-list fetch was
skipped or failed: check the log in `<XDG_DATA_HOME>/wealthytui/logs/wealthytui.log.*`, press `r`
inside the tracker, and confirm `tracker_fetched` handling.
