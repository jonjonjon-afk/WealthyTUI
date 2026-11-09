# AGENTS.md — stash-tui

Rules for any coding agent working in this repo. Re-read this file at the start of every milestone.

## Mission

Build a **Rust terminal app (TUI)** that syncs a Path of Exile 2 stash and shows wealth in Divine Orbs: total, per hour, and over Lifetime / 1 day / 7 days / 30 days, with a loot breakdown and a sortable item table. It is modelled on https://wealthyexile.com/stash. The full product spec is in `docs/SPEC.md`. **The spec is the source of truth for what to build; this file is the source of truth for how to work.**

## Read order at session start

1. `AGENTS.md` (this file)
2. `docs/SPEC.md`
3. `docs/PROGRESS.md` — what is done, what is next, open problems. Create it in Milestone 0 and keep it current. After a long session your memory drifts; this file does not.
4. `docs/api-notes.md` — verified facts about the external APIs (created in Milestone 0).

## Fixed stack

- Rust, stable toolchain, edition 2021 or newer.
- `ratatui` + `crossterm` (mouse capture enabled).
- `tokio` + `reqwest` (with `rustls`, no OpenSSL dependency) for networking.
- `serde` / `serde_json`, `rusqlite` (feature `bundled`) for local storage, `directories` for paths, `clap` for CLI, `anyhow` + `thiserror` for errors, `tracing` + `tracing-appender` for logging **to a file**.
- Test crates: `insta` (snapshots), `wiremock` (fake HTTP server), `tempfile`.
- Optional, last milestone only: `ratatui-image` for icons.
- Do not swap the stack without writing the reason in `docs/PROGRESS.md` and asking the user.
- **Never write crate APIs from memory.** Use `cargo add <crate>`, read the docs on docs.rs or with `cargo doc`, and let the compiler be the judge. Your knowledge of ratatui, crossterm, and reqwest APIs may be out of date; they change between versions. Commit `Cargo.lock`.

## Architecture rules (these keep it testable)

1. **Pure core, thin shell.** Put all logic in a library crate (`src/lib.rs` and modules); `src/main.rs` only wires things up. Core modules: `money`, `model`, `aggregate`, `store`, `providers`, `app` (state + update), `ui` (render only), `input` (event → Action).
2. **Elm-style loop.** `Event → Action → update(&mut AppState, Action) → render(&AppState, &mut Frame)`. `update` has no I/O. `render` has no side effects besides drawing and filling the hit-test registry.
3. **Hit-test registry for the mouse.** While rendering, each clickable widget registers `(Rect, Action)`. A mouse click finds the topmost matching rect and emits its `Action`. Scroll-wheel events go to the widget under the cursor. This makes mouse behaviour testable without a terminal.
4. **Providers are traits.** `StashProvider` (gives stash items with tab, quantity, unit price, category, icon URL) and `PriceProvider` (gives chaos↔divine rate and fallback prices). Implementations: `MockProvider`, `Poe1FixtureProvider`, `WealthyExileProvider`, `PoeNinjaProvider`. Selected at runtime by `--source mock|poe1|live` and `--game poe1|poe2`. The UI never knows which one is active.
5. **Injectable clock.** All time comes from a `Clock` trait. Tests must not call `now()` directly; this is how we test "7 days" and "30 days" in milliseconds.
6. **The UI thread never blocks.** Syncing runs in a background task and reports back through a channel. The UI shows "Syncing…" and stays responsive.
7. **Money model.** Store every value in chaos-equivalent plus the divine↔chaos rate in effect at that snapshot. Convert to divines only for display, through the one `money` module. Never format money anywhere else.
8. **Terminal hygiene.** Install a panic hook and a drop guard that restore the terminal (leave alt screen, disable raw mode, disable mouse capture). **Never `println!`/`eprintln!` while the TUI is running**; use `tracing` to a log file. No `unwrap()`/`expect()` outside tests and the very top of `main`.
9. **Fragile external code is quarantined.** The Wealthy Exile integration relies on unofficial, undocumented behaviour (see `reference/poe-flip-lab`). Keep it entirely inside `WealthyExileProvider`, make it fail with a clear typed error, and cover it with recorded-fixture tests so a site change shows up as one failing test, not a crash.

## Commands (create a `Makefile` in Milestone 1 with these targets)

| Target | What it runs |
|---|---|
| `make check` | `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test` |
| `make demo` | `cargo run -- --source mock --demo-history 30d` |
| `make e2e` | `scripts/e2e.sh` (drives the real binary in tmux, saves screen captures to `docs/evidence/`) |
| `make live-smoke` | `cargo test -- --ignored` (real network; needs credentials; never part of `check`) |

`make check` must be green before every commit.

## Testing rules

Every behaviour in `docs/SPEC.md` has at least one automated test. Use these layers:

1. **Unit tests** for `money` (formatting, conversion), `aggregate` (range totals, divines/hour, category breakdown), sorting, filtering, search.
2. **Render snapshot tests** with ratatui's `TestBackend` + `insta`, at these sizes: **110×100** (the target portrait monitor), 100×60, 130×90, and 60×20 (must show a clear "terminal too small" message, not panic or garble). Review snapshots by eye; do not blindly accept them.
3. **Input tests**: construct synthetic `crossterm` `MouseEvent`/`KeyEvent` values, render once to fill the hit-test registry, send the event, and assert the resulting state. Cover: click on every button/toggle/tab/header/row/checkbox, wheel scroll over the table, click on empty space (no-op), click outside any widget (no-op).
4. **Provider contract tests**: parse recorded fixtures in `tests/fixtures/` (real responses, with secrets and personal data redacted). Plus `wiremock` tests of the full sync flow including failures: HTTP 401 (expired session), 429 (rate limited, with backoff), 500, timeout, malformed body, empty stash, partial tab failure.
5. **Store tests**: SQLite in a `tempfile` dir; write snapshots across a fake 30-day timeline and check each range query.
6. **End-to-end**: `scripts/e2e.sh` launches the built binary in `tmux new-session -d -x 110 -y 100`, waits, sends keys and SGR mouse sequences with `tmux send-keys -l`, and saves `tmux capture-pane -p` output. If tmux is unavailable, use a PTY crate plus a terminal-emulator crate such as `vt100` in a Rust integration test. Check the captures for expected text.
7. **Fault injection for bugfixing**: `--inject-fault auth|ratelimit|timeout|malformed|partial` makes the mock source misbehave on demand so error UI can be developed and tested without the real APIs.
8. **Golden data**: the screenshot-derived rows in `docs/SPEC.md` (section "Golden examples") must be encoded as a test fixture and asserted exactly.
9. **Test isolation.** Tests must never resolve the real `HOME`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME` or open the real credential files/databases. `make check` sets those roots to fresh temp dirs; `tests/isolation_guard.rs` fails if a test process resolves the config directory outside a temp dir. Subprocess tests set temp env explicitly and remove cookie variables.

A bug fix starts with a failing test that reproduces it. Commit the test with the fix.

## Evidence rules (how you prove something works)

- You may only say a task is "done" or "passing" if you ran the command **in this session** and pasted the real output into `docs/evidence/<milestone>.md`. No "should work", no "I expect".
- If you could not run something (no network, no credentials, no tmux), say so explicitly and list what remains unverified. Never fabricate output, screenshots, or fixture data. Synthetic data must be labelled synthetic.
- At the end of each milestone, update `docs/EVIDENCE.md`: a table of `requirement ID → test name(s) → command → result → date`. Requirement IDs come from the acceptance checklist in `docs/SPEC.md`.
- A milestone is finished only when its **Gate** (in `docs/SPEC.md`) passes and you have pasted the proof.

## Working loop

1. State the milestone goal in one sentence and write a short plan (≤10 bullets) into `docs/PROGRESS.md`.
2. Work in small steps: write the test, make it fail, make it pass, refactor. Commit after each step with a clear message.
3. Run `make check` after every step. Fix warnings; do not silence them with `#[allow]` unless you write the reason in a comment.
4. At the end: run the Gate, record evidence, update `PROGRESS.md`, then **stop and report** (what is done, evidence, open questions). Wait for the user before starting the next milestone, unless the user said to continue.

## Hard don'ts

- Do not guess API response shapes. Verify against a recorded fixture, the reference repo, or a live response, and write the finding in `docs/api-notes.md` with its source. Mark anything unverified as `UNVERIFIED`.
- Do not hardcode terminal size. Layout must adapt; 110×100 is the primary target, not a constant.
- Do not commit secrets, cookies, tokens, or personal stash data. Credentials come from environment variables or a config file with `0600` permissions, are never logged, and are redacted from fixtures. `.gitignore` the config, database, and logs.
- Do not hit real APIs in `make check`. Real network tests are `#[ignore]` and live behind `make live-smoke`.
- Be a polite client: send a descriptive `User-Agent`, cache poe.ninja responses for at least 5 minutes, enforce at least **60 s between `/stash` reads** and at least **5 minutes between requests that trigger a real upstream stash sync**, back off exponentially on 429/5xx, and never retry auth failures. **Sync is manual only — there is no auto-sync timer or config option.** (Approved 2026-11-05; supersedes the earlier auto-sync note.) Wealthy Exile's private endpoints are unofficial; do not add anything that works around rate limits or access controls. **One explicit site-sync operation may do its initial page read and the immediate post-sync `?snapshotID=` reload inside 60 s**, because that is exactly the website's own Sync stash refresh path; fallback polling and every other `/stash` read keep the 60 s interval.
- Do not expand scope (no trading, no flipping analysis, no web UI) without asking.
- Do not rewrite large working modules to "clean up" while implementing something else.

## Stop and ask the user when

- You need credentials, a cookie, or a recorded response only the user can capture.
- The same bug survives three honest attempts: write what you tried in `docs/OPEN_QUESTIONS.md`, then ask.
- A spec item is ambiguous or two spec items conflict.
- You want to add a dependency that is not in the list above.
