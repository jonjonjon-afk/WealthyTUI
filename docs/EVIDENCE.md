# EVIDENCE — stash-tui

Requirement IDs come from `docs/SPEC.md` §9. A row is only filled when the command was run in the
session that added it and the output is pasted in the linked evidence file. Until then the row says
what is missing.

Last updated: 2026-11-04 (end of M2.1).

| ID | Requirement | Check / test | Command | Result | Date |
|---|---|---|---|---|---|
| M0-G1 | Recon docs exist | `docs/api-notes.md`, `docs/PROGRESS.md`, `docs/OPEN_QUESTIONS.md` | `find docs -type f \| sort` (output in `docs/evidence/M0.md`) | pass | 2026-11-04 |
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
| A1 | Fits 110×100 with no overlap | — | — | not started (M3) | — |
| A2 | Adapts 100×60 / 130×90; too-small message | — | — | not started (M3) | — |
| A3 | Mouse: toggles, ranges, chips, headers, checkboxes, Sync, Search, Filters; wheel | — | — | not started (M4) | — |
| A4 | Keyboard equivalent for every mouse action | — | — | not started (M4) | — |
| A5 | Wealth total + d/h for Lifetime/1D/7D/30D | range tests incl. `a_hand_computed_45_day_timeline_matches_literal_constants`; dump ranges | `cargo test`; `--demo-history 30d --dump` | **pass at model layer** (now-anchored, 15-min minimum); UI wiring M3/M4 | 2026-11-04 |
| A6 | Breakdown by category, divines + percentage | 3 breakdown tests (top 11 + Other, shares) | `cargo test` | **partial**: model + tests; rendered in M3 | 2026-11-04 |
| A7 | Table columns, sorting, search, filters | — | — | not started (M3/M4) | — |
| A8 | Formatting matches all golden examples | `every_golden_row_matches_the_screenshot`, `the_wealth_panel_shows_23_divines`, `the_breakdown_cells_match_the_screenshot` | `cargo test --test format` | **pass** (see `docs/evidence/M1.md` §3) | 2026-11-04 |
| A9 | Sync works, non-blocking, rate-limited, success/failure | — | — | not started (M5) | — |
| A10 | All fault kinds readable, last good data kept | — | — | not started (M5) | — |
| A11 | mock and poe1 flows; live fails clearly when unavailable | `dump_prints_a_table_and_exits`, `unimplemented_sources_fail_loudly` | `cargo test` | **partial**: mock works offline; `live` fails clearly (`exit=1`, "Milestone 6"); `poe1` arrives in M6 | 2026-11-04 |
| A12 | Terminal restored, including after panic | PTY byte-level check, normal quit and panic | `python3 scripts/pty_smoke.py ./target/debug/stash-tui` | **pass for the M1 shell**; repeat after the real UI lands (M3) | 2026-11-04 |
| A13 | No secrets in repo | tracked-file scan | `git ls-files \| grep -Ei '…'`, `git grep` (output in `docs/evidence/M1.md` §7) | pass; no credentials/screenshots/db/logs tracked | 2026-11-04 |
| A14 | `make check` + `make e2e` green; all requirements evidenced | `make check`, `make e2e` | `make check && make e2e` | **partial**: both green; complete at M7 | 2026-11-04 |

Evidence files: `docs/evidence/M0.md`, `docs/evidence/m0-recon.sh`, `docs/evidence/M1.md`,
`docs/evidence/M1-dump.txt`, `docs/evidence/M2.md`, `docs/evidence/M2-dump.txt`,
`docs/evidence/M2.1.md`, `docs/evidence/M2-demo-30d.txt`, `docs/evidence/M2-rate-394.txt`,
`docs/evidence/e2e-dump.txt`, `docs/evidence/e2e-demo.txt`.
