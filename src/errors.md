# Errors — every `SyncError` and what the user sees

The status bar shows exactly one line from `SyncError::status_text`. Raw bodies, cookies and
secrets are never shown or logged. A test (`every_variant_has_a_documented_row`) checks that every
variant below has a row and that the text matches the code.

| Variant | Status-bar text | What the user should do |
|---|---|---|
| `AuthExpired` | `Session expired — press L for login help` | Press `L`, then `b` to log in with the running Zen Browser (or run `stash-tui auth login`). Manual paste via `scripts/we_cookie.py` remains available. |
| `RateLimited` | `Rate limited — retrying in 42s` | Wait for the retry delay; the next sync is blocked until then. |
| `Timeout` | `Sync timed out — try again` | Check the connection and press Sync again. |
| `Server` | `Wealthy Exile server error (HTTP 503)` | Wait and retry; the server or upstream is failing. |
| `Market` | `poe.ninja market error (HTTP 502)` | Wait and retry; the stash read is unchanged. Missing categories fall back to the provider/previous prices. |
| `ApiServer` | `Path of Exile API server error (HTTP 503)` | Wait and retry; the official Path of Exile API is failing. |
| `Forbidden` | `Path of Exile refused the request: the token was not granted account:stashes (HTTP 403)` | Re-run `stash-tui auth oauth login` and make sure `account:stashes` was granted. |
| `Malformed` | `Could not read stash data: unexpected field` | Update the app or report the parser failure; no snapshot was written. |
| `Empty` | `Empty stash returned — snapshot ignored` | Check the Wealthy Exile stash sync; no snapshot was written. |
| `NoTrackedTabs` | `No stash tabs tracked — press T to choose tabs to read` | Open the tab tracker (`T`) and tick up to 10 tabs; no snapshot was written. |
| `PartialTabs` | `11/12 tabs synced (Gem Stash stale)` | The stale tabs kept their previous items; sync again later. |
| `Unavailable` | `Wealthy Exile is unavailable — check your connection` | Start the source or check the network; no snapshot was written. |
| `UnavailableDetail` | `Source unavailable — Path of Exile 2 is not available on the official API yet (HTTP 404)` | Read the detail; check the network, the league, or whether the API exposes this game yet. No snapshot was written. |
| `ThrottledLocal` | `Next sync in 42s` | Wait for the countdown shown in the status bar. |
| `Suspicious` | `Suspicious sync result ignored — keeping the last good snapshot` | No snapshot was written; verify the source and sync again. |

For `--source ggg`, `AuthExpired` means the official GGG token is missing or expired; run
`stash-tui auth oauth login`. The Wealthy Exile login prompt is not shown for that source.

A manual live Sync now also triggers Wealthy Exile's own site sync. When the site rejects it (for
example its own cooldown or a stale hourly-sync state), the error is shown as
`Could not read stash data: site sync: <sanitized reason>` (the `Malformed` variant). The last good
snapshot is kept; wait for the site's cooldown and retry, or use the site's own button. The app does
not bypass the site's cooldown.

`AuthExpired` is triggered by **both** HTTP 401 and a redirect to `/login`. The redirect rule is
implemented in `errors::redirect_to_login`; it is **UNVERIFIED** for expired authenticated sessions
until the user captures a real response (see `docs/api-notes.md`).

## Browser-login errors (not `SyncError`)

These are shown in the login modal or by `stash-tui auth login`. They never contain a cookie value.

| Situation | Text | What the user should do |
|---|---|---|
| No active Zen profile | `Zen Browser profile not found under ~/.zen; set STASH_TUI_ZEN_PROFILE` | Start Zen, or point `STASH_TUI_ZEN_PROFILE` / `--zen-profile` at the profile directory. |
| Ambiguous profiles | `multiple Zen profiles found (...); set STASH_TUI_ZEN_PROFILE` | Choose the profile that has the Wealthy Exile login. |
| Zen not installed | `Zen Browser was not found; install zen-browser or use manual cookie import` | Install Zen Browser or use `scripts/we_cookie.py --paste`. |
| Cookie DB unreadable | `the Zen cookie database could not be read: ...` | Make sure `cookies.sqlite` is readable; retry or use manual import. The app never writes to it. |
| Session rejected | `Login failed: Wealthy Exile rejected the session` | Complete the login in the Zen tab; the old saved session is kept. |
| Verification failed | `Could not verify the session: ...` | The old saved session is kept; retry after the network/server recovers. |
| Save failed | `could not save the session: ...` | Check the config directory permissions; the old session is kept. |
| Timeout | `Login timed out` | Retry; the tab can stay open. |
| Cancel | `Login cancelled` | Retry when ready. |
| Logout with nothing saved | `NO_SAVED_SESSION` | No saved file existed. |
| Logout with env credentials | `environment credentials are still set: ...` | Unset the named environment variables yourself; the app never modifies the environment. |

## Price-history popup errors (not `SyncError`)

These appear inside the right-click popup. They never change the status bar, the table, or the last
good snapshot.

| Situation | Popup text | What the user should do |
|---|---|---|
| poe.ninja has no line for the item (404 or empty history) | `No poe.ninja price history for <item>` | Pick another item; no data was fabricated. |
| Rate-limited | `poe.ninja rate-limited us; try again in 42s` | Wait, then click `[Retry]`. |
| Timeout | `poe.ninja timed out while loading price history` | Check the connection and click `[Retry]`. |
| 5xx | `poe.ninja market error (HTTP 502)` | Wait and click `[Retry]`; the table is unchanged. |
| Malformed detail response | `Could not read poe.ninja price history` | Update the app or report the parser failure. |
| Network/cache unavailable | `Price history unavailable: <detail>` | Check the network or data-directory permissions. |

Mock and PoE 1 fixture sources never show these: they generate deterministic synthetic history
locally.

## Public PoE 2 source status text

The temporary public source adds readable context/error lines while keeping the last good snapshot
in the table. These are not new `SyncError` variants:

| Situation | Status-bar text | What the user should do |
|---|---|---|
| Missing account | `No public account configured — click [Public] to enter Name#1234 and Save` | Click `[Public]`, enter the account handle and marker, Save. |
| No public listings | `No public listings found — make the marker tabs public and priced at the marker` | Make the marker tabs public premium/merchant tabs and price every item at the marker. |
| All listings vanished | `No public listings remained after fetching — retry the sync` | Retry the sync. |
| Incomplete scan | `public scan incomplete: ...` | Split the marked tabs or retry; no snapshot was written. |
| Public trade 5xx | `Path of Exile API server error (HTTP 500)` | Wait and retry; last good data stays visible. |
| Public warning | `N vanished listing(s) were skipped...` / category fallback | Read the warning; data may be slightly incomplete or use fallback categories. |

The wealth panel always shows the configured account, marker and the limitation "public tabs only;
private/unpriced tabs are not counted" while the public source is active.
