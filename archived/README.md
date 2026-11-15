# Archived: the Wealthy Exile integration

These files are **not compiled** and **not used** by the app. They are kept so the Wealthy Exile
path can be restored cheaply if the official source turns out to be insufficient (for example if
GGG ever exposes PoE2 stashes elsewhere, or if a site-sync behaviour is needed again).

The default source is now `--source ggg` (the official GGG API). Nothing in `src/` references
these modules, so deleting this folder is a safe follow-up once the official path has been in daily
use for a while.

## What is here

| File | Size | What it did |
|---|---|---|
| `providers/wealthy.rs` | ~1,580 lines | Wealthy Exile stash reader: session-cookie auth, HTML + RSC flight-payload parsing, tab colours, and the `syncUser` site-sync action discovery/POST. |
| `zen.rs` | ~1,770 lines | Zen Browser login: active-profile discovery, a read-only `cookies.sqlite` copy, a watcher for `session-*` cookies, and the login worker phases. |
| `login.rs` | ~120 lines | The `archived/we_cookie.py` helper launcher (`--write` / `--paste`). |
| `credentials.rs` | ~790 lines | The full cookie credential module (env vars, the `0600` cookie file, the legacy file). The live code only needed `Secret`, `CredentialError` and the two private-file helpers, which now live in `src/private_file.rs`. |
| `auth.rs` | ~450 lines | `wealthytui auth check` and the session validation used by the Zen login. |

## Using this folder

Nothing loads these files and `cargo` never looks at them. The dependencies between the archived
files are unchanged, so restoring the whole feature is a mechanical copy back into `src/`:

```bash
mv archived/providers/wealthy.rs src/providers/wealthy.rs
mv archived/zen.rs archived/login.rs archived/credentials.rs archived/auth.rs src/
mv archived/we_cookie.py scripts/we_cookie.py
```

then add the matching `pub mod ...;` lines to `src/lib.rs` (and `pub mod wealthy;` to
`src/providers/mod.rs`). What was removed or changed in the live code while these were archived —
and what to put back — is listed below.

### Live-code hooks the archived modules need

| Removed from live code | Put back |
|---|---|
| `Source::Live` branch in `providers::for_source` | Restore the `WealthyConfig`/`WealthyExileProvider` branch (see `git show bf171db:src/providers/mod.rs`). Until then `--source live` returns a clear "archived" error. |
| `crate::credentials` module | `credentials.rs` is itself archived; restoring it brings back `load_default`, `default_cookie_path`, `clear_default` and `env_credential_names`. |
| `SyncConfig { allow_sync_post, price_threshold }` | Still present (prefixed `_`) and threaded to `for_source`, so the provider keeps its flags. |
| `tui::run` login worker | The body of the old login/save-cookie block is in `git show bf171db:src/tui.rs`; it only needs `ZenLoginHandle`/`credentials`. |
| `app` login actions (`BrowserLogin`, `SaveCookie`, …) and `LoginUi`/`session_prompt` | In `git show bf171db:src/app.rs`. The Wealthy Exile prompt snapshot lives in `git show bf171db:tests/snapshots/ui__session_prompt_110x100.snap`. |

The private-file helpers in `src/private_file.rs` are the live version of the file I/O that
`credentials.rs` contained. They can coexist with a restored `credentials.rs` (different module
paths), or `oauth.rs` can be pointed back at `crate::credentials` — the behaviour is identical.

### Notes

- `archived/auth.rs` is written against the current `ProviderError`, which has both `Forbidden` and
  `NoTrackedTabs` variants; those two arms are harmless for Wealthy Exile but can be deleted.
- `archived/zen.rs` still imports `crate::credentials::{CredentialStore, FileCredentialStore,
  Secret}` and `crate::auth::validate_candidate` — both come back with the files above.
- The old code path is preserved in git history as well (commit `bf171db` and earlier).
