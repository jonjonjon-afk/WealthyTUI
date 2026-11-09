# EVIDENCE — stash-tui

Requirement IDs come from `docs/SPEC.md` §9. A row is only filled when the command was run in the
session that added it and the output is pasted in the linked evidence file. Until then the row says
what is missing.

Last updated: 2026-11-09 (M8.9 tab colours in the item table).

| ID | Requirement | Check / test | Command | Result | Date |
|---|---|---|---|---|---|
| M0-G1 | Recon docs exist | `docs/api-notes.md`, `docs/PROGRESS.md`, `docs/OPEN_QUESTIONS.md` | `find docs -type f \| sort` (output in `docs/evidence/ARCHIVE.md#m0`) | pass | 2026-11-04 |
| M0-G2 | Every external API described or listed as unknown | source-tagged endpoint tables + unknown list | `bash docs/evidence/m0-recon.sh` | pass; unknowns in `docs/api-notes.md` §2.5 | 2026-11-04 |
| M0-G3 | Reference implementation read and pinned | clone + `npm test` (reference repo) | `git -C reference/poe-flip-lab rev-parse HEAD`, `npm test` | HEAD `45478df…`; 21/21 reference tests | 2026-11-04 |
| M0-G4 | Fixture request presented | F1–F6 with capture commands | — | presented in `docs/OPEN_QUESTIONS.md` §A | 2026-11-04 |
| M1-G1 | `make check` green | fmt + clippy `-D warnings` + tests | `make check` | pass; 38 tests, 0 failed | 2026-11-04 |
| M1-G2 | Golden examples asserted | `every_golden_row_matches_the_screenshot`, `the_breakdown_cells_match_the_screenshot` | `cargo test --test format` | 4 passed | 2026-11-04 |
| M1-G3 | `--dump` prints a table and exits | `dump_prints_a_table_and_exits` | `cargo run -- --source mock --dump` | pass; 36-line table in `docs/evidence/M1-dump.txt` | 2026-11-04 |
| M1-G4 | Terminal guard + panic hook | `scripts/pty_smoke.py` (PTY, no tmux) | `python3 scripts/pty_smoke.py ./target/debug/stash-tui` | pass; alt screen + mouse capture restored on quit (0) and panic (101) | 2026-11-04 |
| M2-G1 | Lifetime/1D/7D/30D totals and rates | `aggregate::tests::ranges_select_the_right_snapshots_and_totals`, `demo::tests::backfill_writes_one_snapshot_every_thirty_minutes` | `cargo test` | pass; 1e-9 tolerance | 2026-11-04 |
| M2-G2 | `n/a` <2 snapshots, negative deltas, rate change | three named aggregate tests | `cargo test` | pass | 2026-11-04 |
| M2-G3 | duplicates, out-of-order, boundary, empty DB, migrations twice | store + aggregate tests | `cargo test` | pass | 2026-11-04 |
| M2-G4 | Data isolation (mock/poe1/live, `--db`) | 4 isolation integration tests + manual `XDG_DATA_HOME` run | `cargo test --test storage_isolation` | pass; no live DB created by mock or failed live | 2026-11-04 |
| M2-G5 | DB path in dump/status output | dump header + stub UI | `target/debug/stash-tui --source mock --dump` | pass (`database: ...`) | 2026-11-04 |
| M2-G6 | Per-item quantity + unit price stored | `store::tests::round_trips_items_tabs_and_prices`; sqlite counts | `cargo test`, sqlite query | pass; 40,348 item rows for 1,441 snapshots | 2026-11-04 |
| M2.1-G1 | Ranges anchored at `clock.now()`; stale window is n/a | `aggregate::tests::a_stale_latest_snapshot_makes_short_ranges_na` | `cargo test` | pass | 2026-11-04 |
| M2.1-G2 | 15-minute minimum rate span | `aggregate::tests::a_rate_needs_at_least_fifteen_minutes_of_span` | `cargo test` | pass (both sides) | 2026-11-04 |
| M2.1-G3 | Precomputed totals; range queries never sum item rows | `range_queries_use_precomputed_totals_and_never_sum_item_rows`, `v2_migration_backfills_totals_from_v1_rows` | `cargo test`; sqlite `EXPLAIN QUERY PLAN` | pass; plan uses `idx_snapshots_lookup` only | 2026-11-04 |
| M2.1-G4 | Hand-computed 45+ day timeline; Lifetime ≠ 30D | `a_hand_computed_45_day_timeline_matches_literal_constants` | `cargo test` | pass | 2026-11-04 |
| M3-G1 | All panels rendered at 110×100 | `tests/snapshots/ui__*_110x100.snap`, tmux `M3-screen.txt` | `cargo test --test ui`; `make e2e` | pass | 2026-11-04 |
| M3-G2 | Responsive + too-small | snapshots at 100×60, 130×90, 53×116, 60×20 | `cargo test --test ui` | pass | 2026-11-04 |
| M3-G3 | Mock and fixture at 394c | 8 source snapshots + fixture tmux capture | `cargo test --test ui`; `make e2e` | pass | 2026-11-04 |
| M3-G4 | `unicode-width` truncation, wide chars, long tabs | `src/text.rs` tests; `long_names_and_wide_characters_are_truncated_by_display_width` | `cargo test` | pass | 2026-11-04 |
| M3-G5 | Non-colour markers | `selected_controls_have_text_markers_not_just_colour` | `cargo test --test ui` | pass | 2026-11-04 |
| M3-G6 | Hit rects registered during render | `every_control_registers_a_hit_rect`, `the_topmost_rectangle_wins` | `cargo test --test ui` | pass | 2026-11-04 |
| M3-G7 | Real tmux captures at 110×100 and 53×116 | `M3-screen.txt`, `M3-tmux-mock-110x100.txt`, `M3-tmux-mock-53x116.txt` | `make e2e` | pass (100/116 lines) | 2026-11-04 |
| M4-G1 | Mouse + keyboard for every control | `mouse_clicks_reach_every_control`, `keyboard_reaches_every_control` | `cargo test` | pass | 2026-11-04 |
| M4-G2 | Wheel scroll; no-op clicks | `wheel_scrolls_only_over_the_table`, `empty_space_clicks_are_no_ops` | `cargo test` | pass | 2026-11-04 |
| M4-G3 | Real clicked e2e (7D, header, tab, scroll) | `M4-e2e-*.txt` | `make e2e` | pass | 2026-11-04 |
| M4-G4 | Breakdown 11/12/13 + sum tolerance + labels | four breakdown tests | `cargo test` | pass; 1e-9 chaos tolerance | 2026-11-04 |
| M4-G5 | Synthetic mock tabs + sort ties | `tab_names_are_synthetic_not_real_account_names`, `equal_sort_keys_break_ties_by_name_ascending` | `cargo test` | pass | 2026-11-04 |
| M4-G6 | Six non-default 110×100 snapshots | `non_default_state_snapshots` | `cargo test --test ui` | pass | 2026-11-04 |
| M4.1-G1 | Snapshot drill-in from SQLite, read-only, back to live | `selecting_a_snapshot_loads_it_directly_from_sqlite`, `snapshot_view_renders_read_only_with_a_back_button`, `snapshot_view_uses_historical_items_and_disables_sync` | `cargo test`; `make e2e` | pass; tmux drill/back captures | 2026-11-04 |
| M4.1-G2 | Real before/after/diff captures (checkbox, search, filters) | `M4.1-e2e-*.before/after/diff` | `make e2e` | pass | 2026-11-04 |
| M4.1-G3 | Robustness (focus, boundaries, right/middle, resize, modal, chart note) | named tests in `docs/evidence/ARCHIVE.md#m4-1` §C | `cargo test` | pass | 2026-11-04 |
| M4.1-G4 | `--mock-items 5000` measured | `five_thousand_items_sort_and_one_frame_render` | `cargo test --test performance -- --nocapture` | sort 2.32 ms, frame 15.19 ms | 2026-11-04 |
| M4.1-G5 | Fixture review + privacy | fixture tests listed in `M4.1.md` §D | `cargo test` | pass | 2026-11-04 |
| M5-G1 | Typed SyncError + documented rows | `every_variant_has_a_documented_row`, `auth_expired_covers_401_and_the_login_redirect` | `cargo test` | pass | 2026-11-04 |
| M5-G2 | No wealth dips on failed/empty/partial/suspicious | `failed_and_empty_syncs_write_no_snapshot`, `a_suspicious_result_writes_nothing`, `partial_sync_writes_once_and_does_not_dip_the_total` | `cargo test` | pass; points + 1D summary unchanged | 2026-11-04 |
| M5-G3 | Single sync, atomic write, prompt quit | app/sync/store tests | `cargo test` | pass | 2026-11-04 |
| M5-G4 | Responsive during slow sync | `input_is_processed_while_a_slow_sync_runs`; 10 Hz poll | `cargo test` | pass | 2026-11-04 |
| M5-G5 | Throttles, Retry-After, backoff | throttle tests | `cargo test` | pass | 2026-11-04 |
| M5-G6 | Selection preserved; scroll clamped | `applying_a_success_preserves_selection_and_updates_history` | `cargo test` | pass | 2026-11-04 |
| M5-G7 | Six faults: test + insta + tmux capture | `every_fault_maps_to_its_typed_error`; `ui__fault_*.snap`; `M5-fault-*.txt` | `cargo test`; `make e2e` | pass | 2026-11-04 |
| M5-G8 | Stale >1 h; expiring messages | `stale_marker_appears_after_one_hour`, `status_messages_expire_after_the_named_ttl` | `cargo test` | pass | 2026-11-04 |
| M5-G9 | 5000-item performance incl. filters+search | performance tests | `cargo test --test performance -- --nocapture` | 3.03/15.78/10.63 ms | 2026-11-04 |
| M5.1-G1 | Suspicious held, confirmed within 5 %, manual accept | sync/app/UI tests | `cargo test` | pass | 2026-11-04 |
| M5.1-G2 | Credentials re-read; 0600; Secret redaction; no CLI flags | credentials tests | `cargo test` | pass | 2026-11-04 |
| M5.1-G3 | AuthExpired retryable immediately | `auth_expired_does_not_start_the_read_throttle` | `cargo test` | pass | 2026-11-04 |
| M6-G1 | Capture read and facts tagged | `docs/api-notes.md` §6; `real_capture_replay` (ignored) | manual + capture files | pass (528 items, 9 tabs) | 2026-11-04 |
| M6-G2 | Wealthy auth/redirect/login-page rules | 10 `wiremock_*` tests | `cargo test` | pass | 2026-11-04 |
| M6-G3 | Credentials + secret redaction | credentials/UI tests + wiremock 500 file-log test | `cargo test` | pass; secret absent from log file and UI | 2026-11-05 |
| M6-G4 | PoE1 real prices + cache | `M6-poe1-dump.txt`, `M6-poe1-tmux.txt`, `M6-poe1-cache.txt` | manual run | pass (12/3, 36 cache files) | 2026-11-04 |
| M6-G5 | PoE2 typed unavailable | `M6-live-errors.txt` | manual run | pass | 2026-11-04 |
| M6-G6 | Read-only fallback / POST gate | provider warning + CLI flag | code + wiremock | fallback active; POST untested (action missing) | 2026-11-04 |
| M6-G7 | 3000-item timings | `M6-performance.txt` | `cargo test --test performance -- --nocapture` | parse 29.5 ms, write 10.7 ms, frame 8.2 ms | 2026-11-04 |
| M6.1-G1 | Complete Cookie header file, 0600, precedence | 9 `credentials::tests` | `cargo test --lib credentials::tests` | pass; fake values only | 2026-11-05 |
| M6.1-G2 | `auth check`: one GET, one line, no DB | `auth::tests` (wiremock `.expect(1)`), `auth_check_without_credentials...` | `cargo test`; manual isolated run | pass; `NO_CREDENTIAL`, no DB | 2026-11-05 |
| M6.1-G3 | Live `taken_at` = `lastSynced`; duplicates write nothing | `duplicate_live_observations_do_not_change_divines_per_hour`, `wealthy_observations_use_last_synced_while_mock_uses_now` | `cargo test` | pass; d/h equal before/after | 2026-11-05 |
| M6.1-G4 | Both clocks and re-read wording | `live_state_shows_both_clocks_and_the_re_read_hint`, `no_new_data_reports...`; snapshots | `cargo test --test ui` | pass | 2026-11-05 |
| M6.1-G5 | No secret in a real failing flow's log or UI | `a_failing_request_keeps_the_cookie_out_of_the_log_and_the_ui`, `provider_failures_never_reach_the_status_bar_with_a_secret` | `cargo test --test secret_leak`; `cargo test --test ui` | pass | 2026-11-05 |
| M6.1-G6 | poe.ninja 304 + `If-None-Match` | `a_304_reuses_the_cached_body_and_sends_if_none_match` | `cargo test --lib a_304` | pass | 2026-11-05 |
| M6.1-G7 | No account identifiers in fixtures/snapshots | `docs/evidence/M6.1-identifiers.txt` | Python scan of 184 files | 0 matches | 2026-11-05 |
| M6.1-G8 | State of authenticated live reads + first-run commands | `M6.1.md` §5–6 | — | app has made none; commands prepared | 2026-11-05 |
| M7-G1 | Auto-sync removed; manual only | `docs/SPEC.md`, `AGENTS.md`, README | `grep -rni "auto.sync"` | only “no auto-sync” statements | 2026-11-05 |
| M7-G2 | Tests never resolve real HOME/XDG | `tests/isolation_guard.rs`; `make check` temp env | `cargo test --test isolation_guard`; `make check` | guard fails outside temp, passes in check | 2026-11-05 |
| M7-G3 | Live league from the stash, `--league` wins | `the_stash_league_is_read_from_the_tabs_not_assumed`, `the_stash_league_wins_unless_the_cli_overrides_it`, `a_request_league_overrides_the_first_ninja_league_without_fetching` | `cargo test` | pass; fixture league is not leagues[0] | 2026-11-05 |
| M7-G4 | Kitty icons lazy/cached/allowlisted/cleared | 4 icon tests, 2 UI tests, icon frame test | `cargo test`; `cargo test --test performance icon_frames -- --nocapture` | pass; cold 5.8 ms / warm 5.5 ms | 2026-11-05 |
| M7-G5 | `db compact` policy, backup, VACUUM, unchanged ranges | `compact::tests`, `db_compact` | `cargo test`; 90-day run | 94,360 rows dropped; 12.5 MB → 5.0 MB | 2026-11-05 |
| M7-G6 | README quick-start followed literally | `M7-readme-quickstart.txt` | `cargo build --release`; 30d demo in tmux | pass | 2026-11-05 |
| M7-G7 | Clean-clone gate | `M7-clean-clone.txt` | `git clone … && make check && make e2e` | pass | 2026-11-05 |
| M7-G8 | Final report format (§10) | `docs/evidence/ARCHIVE.md#m7` | — | filled; unverified list + PoE2 switch steps | 2026-11-05 |
| M7-G9 | First authenticated read-only live check | user's `auth check` + partial dump | manual (user) | `OK lastSynced=2026-11-04T22:17:34Z tabs=9 items=528`; full dump truncated by a shell grep error | 2026-11-05 |
| M7.1-G1 | Official poe.ninja API read; full category lists | `POE1_EXCHANGE`, `POE1_ITEMS`, `POE2_EXCHANGE`, `POE2_ITEMS`; `documented_categories...` | `cargo test --lib documented_categories` | pass | 2026-11-05 |
| M7.1-G2 | PoE1 stash-currency endpoint as fallback | `documented_categories...` (Sacred Orb fills, Divine stays exchange) | `cargo test` | pass; 2 requests, no override | 2026-11-05 |
| M7.1-G3 | PoE2 item primary conversion; no PoE2 stash currency | `item_prices_use_the_game_specific_value_fields`; request-count assertion | `cargo test` | pass | 2026-11-05 |
| M7.1-G4 | Real live market smoke | `real_poe1_market_returns_prices`, `real_poe2_market_returns_prices` | `make live-smoke` | pass: 4,910/1,072 names, 411.2/9.32c | 2026-11-05 |
| M7.1-G5 | User live DB and Kitty icons | `/tmp/stash-tui-live-read.sqlite3` aggregate; user confirmation | manual | Allflame, 528 items, 8 tabs, 9042.9c; icons look correct | 2026-11-05 |
| M7.2-G1 | Auth failure opens the login prompt; `L` reopens it | `auth_failure_opens_the_login_prompt_and_retry_requests_a_sync`, `the_login_prompt_keys_work` | `cargo test` | pass | 2026-11-05 |
| M7.2-G2 | Prompt layout, buttons, hit registry, icons hidden | `the_login_prompt_renders_and_is_clickable`, `images_are_not...` | `cargo test --test ui` | pass | 2026-11-05 |
| M7.2-G3 | TUI suspend/resume + helper + auto-retry | fake-helper tmux run | manual (`M7.2-prompt.txt`) | helper ran; TUI resumed and retried | 2026-11-05 |
| M7.2-G4 | `auth login` opens the site and prints commands | fake `xdg-open` | manual (`M7.2-auth-login.txt`) | pass | 2026-11-05 |
| M7.3-G1 | poe.ninja 5xx labelled separately | `poe_ninja_server_errors_are_labelled_as_market_errors` | `cargo test` | pass | 2026-11-05 |
| M7.3-G2 | One failed market category does not fail the sync | `a_failed_market_category_does_not_fail_the_sync` | `cargo test` | pass | 2026-11-05 |
| M7.3-G3 | Transient Currency 5xx retried once | `a_transient_currency_500_is_retried_once` | `cargo test` | pass | 2026-11-05 |
| M7.3-G4 | Real live dump after the fix | `M7.3-live-dump.txt` | manual, read-only | 528 items, 9,555c, 22.8d | 2026-11-05 |
| M7.4-G1 | “no new data” and read-only warning explain the site-sync flow | `no_new_data_reports...`; provider warning text | `cargo test` | pass; no `--allow-sync-post` prompt | 2026-11-05 |
| M7.4-G2 | Gate after wording change | `M7.4-check.txt`, `M7.4-e2e.txt` | `make check`; `make e2e` | 248 passed, 3 ignored; e2e green | 2026-11-05 |
| M8-G1 | Active Zen profile discovered without reading other profiles | `profile_discovery_prefers_the_live_lock`, `live_zen_profile_is_discoverable` | `cargo test --lib zen::`; ignored live test | pass; `qbuay0mq.Default (release)` | 2026-11-05 |
| M8-G2 | Only WE `session`/`session-*` cookies; locked DB read via copy | `reads_only_wealthy_session_cookies`, `rejects_values...`, `a_locked_wal_database_is_read_from_a_copy` | `cargo test --lib zen::` | pass; 18 tests | 2026-11-05 |
| M8-G3 | Existing session validated, saved 0600, no value printed | live `auth login` with temp XDG; metadata check | `cargo run -- --login-timeout 30 auth login` | pass; `session-Allflame-1`, 315 bytes, 0600 | 2026-11-05 |
| M8-G4 | Saved header works against the real endpoint | `auth check` after 61 s | `cargo run -- auth check` | `OK lastSynced=2026-11-05T18:41:40Z tabs=9 items=528` | 2026-11-05 |
| M8-G5 | Logout clears files and reports env credentials | `auth logout` twice; no-credential check | `cargo run -- auth logout`; `auth check` | `removed ...`, `NO_SAVED_SESSION`, `NO_CREDENTIAL` | 2026-11-05 |
| M8-G6 | Read-only loads never download Next.js chunks; explicit POST still works | `read_only_loads_never_fetch_next_chunks`, `an_explicit_sync_post_still_discovers_and_posts` | `cargo test --lib providers::wealthy::tests` | pass; 0/1 chunk request assertions | 2026-11-05 |
| M8-G7 | Login modal phases, cancel, failure/retry | `the_login_prompt_shows_progress_and_cancel`, `the_login_prompt_shows_a_failure_and_a_retry_button` | `cargo test --test ui` | pass; snapshots reviewed | 2026-11-05 |
| M8-G8 | Full gate | `M8-zen-login.md` | `make check` | 242 passed, 5 ignored, exit 0 | 2026-11-05 |
| M8-G9 | Fresh GGG/Cloudflare login path | manual | `stash-tui auth login` | **pending user**: existing valid session used for the live run | 2026-11-05 |
| M8.1-G1 | Site action discovery finds the page chunk and the right action | `page_chunks_are_found_in_the_flight_payload`, `the_action_id_is_associated_with_its_quoted_label` | `cargo test --lib providers::wealthy::tests` | pass | 2026-11-05 |
| M8.1-G2 | Live `syncUser` POST body/response | live POST 19:40; `sync_result_variants_parse` | manual + `cargo test` | 200; 9 tabs, 0 failed, snapshotID | 2026-11-05 |
| M8.1-G3 | Escaped timestamps do not get a trailing backslash | `escaped_sync_timestamps_have_no_trailing_backslash`; live TUI retry | `cargo test` | pass; live sync accepted after fix | 2026-11-05 |
| M8.1-G4 | One TUI click triggers site sync and writes a new snapshot | temp DB: snapshot 1 19:40:38 → snapshot 2 19:59:46; 528 items | manual TUI run | pass | 2026-11-05 |
| M8.1-G5 | Five-minute site-sync throttle | `live_site_sync_is_throttled_to_five_minutes` | `cargo test --lib app::tests` | pass | 2026-11-05 |
| M8.1-G6 | Site sync success message | `a_site_sync_success_reports_completion` | `cargo test --lib app::tests` | pass | 2026-11-05 |
| M8.1-G7 | Mock e2e remains green | `M8-zen-login.md` §6 | `make e2e` | exit 0 | 2026-11-05 |
| M8.2-G1 | No-flag default is live PoE1 | `defaults_are_live_poe1_with_a_seed`; read-only dump header | `cargo test --lib cli::`; manual dump | source=wealthy-exile game=poe1 league=Allflame | 2026-11-05 |
| M8.2-G2 | Game toggle renders and is clickable | `the_game_toggle_is_rendered_and_clickable` | `cargo test --test ui` | pass | 2026-11-05 |
| M8.2-G3 | Switching loads the other game's snapshot | `switching_game_loads_that_games_latest_snapshot`, `switching_to_a_game_without_data_starts_empty` | `cargo test --lib tui::` | pass | 2026-11-05 |
| M8.2-G4 | UI snapshots reviewed after the toggle | `ui__*_110x100.snap`, `ui__fixture_53x116.snap` | `cargo test --test ui` | pass; `[PoE1]`/`[PoE2]` visible | 2026-11-05 |
| M8.3-G1 | Breakdown cells show icons instead of category text | `breakdown_uses_category_icons_instead_of_labels`, `breakdown_uses_the_most_valuable_item_icon_for_each_category`, `merged_other_cell_has_no_icon` | `cargo test --lib aggregate::tests`; `cargo test --test ui` | pass; value + glyph present, labels absent | 2026-11-09 |
| M8.3-G2 | Glyph fallback is distinct per category and images stay off overlays | `category_icons_are_distinct_and_fit_the_icon_column`, `category_colours_ignore_provider_capitalisation`, `images_are_not_drawn_under_the_filters_popup` | `cargo test --lib icons::tests`; `cargo test --test ui` | pass; 12 distinct glyphs | 2026-11-09 |
| M8.3-G3 | All target sizes reviewed; no regressions | updated `ui__*` snapshots; `make check`, `make e2e` | `make check`; `make e2e` | pass; 300 tests, e2e exit 0 | 2026-11-09 |
| M8.4-G1 | Hovering a Breakdown icon shows its category name | `hovering_a_breakdown_icon_shows_the_category_tooltip`, `moving_over_a_breakdown_icon_sets_and_clears_the_hover` | `cargo test --test ui`; `cargo test --lib input::tests` | pass; tooltip appears and clears | 2026-11-09 |
| M8.4-G2 | Tooltip stays on screen and hides under overlays | `tooltip_flips_and_clamps_at_edges`; overlay assertions in the UI test | `cargo test --lib ui::tests`; `cargo test --test ui` | pass; flips above at bottom, clamps right | 2026-11-09 |
| M8.4-G3 | Real mouse motion in tmux reveals and clears the tooltip | `M4-e2e-hover.txt` | `make e2e` | pass; “Divination Cards” visible then gone | 2026-11-09 |
| M8.5-G1 | Breakdown icons render 6×3 at 110×100 | `breakdown_icons_are_three_times_larger_at_110x100`, `ui__mock_110x100.snap` | `cargo test --test ui` | pass; hit rect is 6×3 | 2026-11-09 |
| M8.5-G2 | Layout adapts instead of dropping cells | `breakdown_icons_grow_to_three_rows_when_space_allows`; 100×60/53×116 snapshots | `cargo test --lib ui::tests`; `cargo test --test ui` | pass; 3 rows where it fits, 2/1 otherwise | 2026-11-09 |
| M8.5-G3 | Image protocols cached per size; large fallback fills the tile | `protocols_are_cached_per_icon_size`, `large_glyph_fallbacks_fill_the_whole_icon_area` | `cargo test --lib icons::tests` | pass; 2 protocols for same URL at different sizes | 2026-11-09 |
| M8.5-G4 | Real screen and hover still work | `M4-e2e-hover.txt`, `M3-tmux-*`; `make check`, `make e2e` | `make check`; `make e2e` | pass; 307 tests, e2e exit 0 | 2026-11-09 |
| M8.6-G1 | TUI POSTs the same server action as the website Sync stash button | `an_explicit_site_sync_posts_then_reads_the_new_page` (matches `Next-Action`, `Accept`, exact body) | `cargo test --lib an_explicit_site_sync_posts_then_reads` | pass; action `syncUser`, body `[1,"$D…","$D…"]` | 2026-11-09 |
| M8.6-G2 | Discovery chooses syncUser over queueFullSync/syncTabs | `the_action_id_is_associated_with_its_quoted_label` | `cargo test --lib the_action_id_is_associated` | pass | 2026-11-09 |
| M8.6-G3 | Threshold parsed from plain and escaped payloads | `the_price_threshold_is_read_from_plain_and_escaped_payloads` | `cargo test --lib the_price_threshold` | pass | 2026-11-09 |
| M8.6-G4 | Current live chunk still defines the same actions | `docs/api-notes.md` §9.6 re-check; `M8.6.md` | public page chunk fetch | pass; syncUser `7001717f…` | 2026-11-09 |
| M8.7-G1 | Inline sync refreshes with `?snapshotID=` immediately, not after 60 s | `an_inline_sync_reads_the_snapshot_without_the_background_read_delay` | `cargo test --lib an_inline_sync_reads` | pass; 3 s fallback delay bypassed, call <2 s | 2026-11-09 |
| M8.7-G2 | Fast path requests the action's snapshot id | `an_explicit_site_sync_posts_then_reads_the_new_page` (query matcher `snapshotID=8`) | `cargo test --lib an_explicit_site_sync_posts_then_reads` | pass | 2026-11-09 |
| M8.7-G3 | Fallback still respects the read interval and waits for `lastSynced` | fallback loop in `load_stash`; 60 s constant | code review + existing throttle tests | pass; fallback only | 2026-11-09 |
| M8.8-G1 | Clicking a row copies its exact item name | `clicking_an_item_row_copies_its_name`, `clicking_a_row_selects_it_and_requests_a_name_copy` | `cargo test --test ui`; `cargo test --lib app::tests` | pass; pending clipboard + status | 2026-11-09 |
| M8.8-G2 | OSC 52 encoding is correct and dependency-free | `osc52_is_base64_and_bel_terminated`, `base64_matches_known_vectors` | `cargo test --lib clipboard::tests` | pass; known base64 vectors | 2026-11-09 |
| M8.8-G3 | Keyboard equivalent and checkbox isolation | `c_copies_the_cursor_row_name`; checkbox assertion in the UI test | `cargo test --lib input::tests`; `cargo test --test ui` | pass | 2026-11-09 |
| M8.8-G4 | Real tmux click shows copy feedback | `M4-e2e-copy.txt` | `make e2e` | pass; `Copied Divine Orb · q quit` | 2026-11-09 |
| M8.9-G1 | Tab column uses the tab's own colour | `item_rows_use_the_tab_colour_for_the_tab_column` | `cargo test --test ui` | pass; buffer fg == tab hex | 2026-11-09 |
| A1 | Fits 110×100 with no overlap | 110 snapshots + tmux capture; reviewed | `cargo test --test ui`; `make e2e` | **pass** (see `docs/evidence/ARCHIVE.md#m3`) | 2026-11-04 |
| A2 | Adapts 100×60 / 130×90; too-small message | snapshots at both + 60×20, plus 53×116 | `cargo test --test ui` | **pass** (minimum 50×30 by user request) | 2026-11-04 |
| A3 | Mouse: toggles, ranges, chips, headers, checkboxes, Sync, Search, Filters; wheel | `mouse_clicks_reach_every_control`, `wheel_scrolls_only_over_the_table`; clicked tmux e2e | `cargo test`; `make e2e` | **pass** | 2026-11-04 |
| A4 | Keyboard equivalent for every mouse action | `keyboard_reaches_every_control`, `search_typing_and_escape_work`, `filter_keys_edit_min_category_and_tab` | `cargo test` | **pass** | 2026-11-04 |
| A5 | Wealth total + d/h for Lifetime/1D/7D/30D | range tests; wealth panel in 110/tmux captures | `cargo test`; `make e2e` | **pass** (model + rendered panel; selection-aware recompute lands M4) | 2026-11-04 |
| A6 | Breakdown by category, divines + percentage | 3 breakdown tests; rendered grid + mode toggle; 3-row category icons + hover tooltip (M8.3–M8.5) | `cargo test`; `cargo test --test ui` | **pass** (percentage mode; icon-first grid, tooltip since M8.4) | 2026-11-09 |
| A7 | Table columns, sorting, search, filters | interaction tests + tmux sort/scroll captures | `cargo test`; `make e2e` | **pass except icon/glyph** (icons M7) | 2026-11-04 |
| A8 | Formatting matches all golden examples | `every_golden_row_matches_the_screenshot`, `the_wealth_panel_shows_23_divines`, `the_breakdown_cells_match_the_screenshot` | `cargo test --test format` | **pass** (see `docs/evidence/ARCHIVE.md#m1` §3) | 2026-11-04 |
| A9 | Sync works, non-blocking, rate-limited, success/failure | sync/app/tui tests; fault captures | `cargo test`; `make e2e` | **pass** | 2026-11-04 |
| A10 | All fault kinds readable, last good data kept | `every_fault_maps_to_its_typed_error`; six captures | `cargo test`; `make e2e` | **pass** | 2026-11-04 |
| A11 | mock and poe1 flows; live fails clearly when unavailable | mock/poe1 runs + live PoE2 typed error + no-cookie error | `cargo test`; manual runs | **pass** (PoE1 real prices; live PoE2 typed; live auth needs cookie) | 2026-11-04 |
| A12 | Terminal restored, including after panic | PTY byte-level check with the real UI | `python3 scripts/pty_smoke.py ./target/debug/stash-tui` | **pass** (quit 0, panic 101) | 2026-11-04 |
| A13 | No secrets/account identifiers in fixtures or snapshots | 205-file scan + tracked-file check | `python3` scan (`M7-identifiers.txt`; `M6.1-identifiers.txt`); `git ls-files` | pass; 0 identifier/cookie matches; no credentials/db/logs tracked | 2026-11-05 |
| A14 | `make check` + `make e2e` green; all requirements evidenced | `make check`, `make e2e` from a clean clone | `git clone … && make check && make e2e` | **pass**: 248 tests, e2e green; see `M7.3-clean-clone.txt` (M7.4 is a wording-only change) | 2026-11-05 |

Evidence files: `docs/evidence/ARCHIVE.md` (M0–M7.4 details), the raw logs beside it
(`m0-*.sh`, `M1-*.txt` … `M7.4-*.txt`), plus current evidence `docs/evidence/M8-zen-login.md`,
`docs/evidence/M8.3.md`, `docs/evidence/M8.4.md`, `docs/evidence/M8.5.md`, `docs/evidence/M8.6.md`, `docs/evidence/M8.7.md`, `docs/evidence/M8.8.md`, `docs/evidence/M8.9.md`, `docs/evidence/M4-e2e-hover.txt`, `docs/evidence/M4-e2e-copy.txt`,
`docs/ERRORS.md`, `tests/snapshots/`, `docs/evidence/e2e-dump.txt`, `docs/evidence/e2e-demo.txt`.
