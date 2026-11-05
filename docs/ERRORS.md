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
| `Malformed` | `Could not read stash data: unexpected field` | Update the app or report the parser failure; no snapshot was written. |
| `Empty` | `Empty stash returned — snapshot ignored` | Check the Wealthy Exile stash sync; no snapshot was written. |
| `PartialTabs` | `11/12 tabs synced (Gem Stash stale)` | The stale tabs kept their previous items; sync again later. |
| `Unavailable` | `Wealthy Exile is unavailable — check your connection` | Start the source or check the network; no snapshot was written. |
| `ThrottledLocal` | `Next sync in 42s` | Wait for the countdown shown in the status bar. |
| `Suspicious` | `Suspicious sync result ignored — keeping the last good snapshot` | No snapshot was written; verify the source and sync again. |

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
