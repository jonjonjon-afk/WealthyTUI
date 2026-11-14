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
| `login.rs` | ~120 lines | The `scripts/we_cookie.py` helper launcher (`--write` / `--paste`). |
| `credentials.rs` | ~790 lines | The full cookie credential module (env vars, the `0600` cookie file, the legacy file). The live code only needed `Secret`, `CredentialError` and the two private-file helpers, which now live in `src/private_file.rs`. |
| `auth.rs` | ~450 lines | `stash-tui auth check` and the session validation used by the Zen login. |

## Using this folder

Nothing loads these files. To restore one, move it back under `src/` and add the `mod` line; the
only edits that may be needed are the imports that changed while it was archived:

- `Self::write` in `zen.rs` calls `save_cookie_header`, which is now `save_private_file` in the live
  module. Change the `use crate::credentials::...` line to `crate::private_file::save_private_file`.
- `credentials.rs` depends on `crate::providers::wealthy` (restore that first).
- `auth.rs` depends on `crate::providers::wealthy`.
- `zen.rs` depends on `credentials.rs` and `auth.rs`.

The old code path is preserved in git history as well (commit `bf171db` and earlier).
