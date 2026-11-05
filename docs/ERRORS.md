# Errors — every `SyncError` and what the user sees

The status bar shows exactly one line from `SyncError::status_text`. Raw bodies, cookies and
secrets are never shown or logged. A test (`every_variant_has_a_documented_row`) checks that every
variant below has a row and that the text matches the code.

| Variant | Status-bar text | What the user should do |
|---|---|---|
| `AuthExpired` | `Session expired — press L for login help` | Press `L` in the app (or run `stash-tui auth login`), log in at wealthyexile.com/stash, save the cookie with `scripts/we_cookie.py`, then retry. |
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

`AuthExpired` is triggered by **both** HTTP 401 and a redirect to `/login`. The redirect rule is
implemented in `errors::redirect_to_login`; it is **UNVERIFIED** for expired authenticated sessions
until the user captures a real response (see `docs/api-notes.md`).
