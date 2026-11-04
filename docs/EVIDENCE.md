# EVIDENCE — stash-tui

Requirement IDs come from `docs/SPEC.md` §9. A row is only filled when the command was run in the
session that added it and the output is pasted in the linked evidence file. Until then the row says
what is missing.

Last updated: 2026-11-04 (end of M0).

| ID | Requirement | Check / test | Command | Result | Date |
|---|---|---|---|---|---|
| M0-G1 | Recon docs exist | `docs/api-notes.md`, `docs/PROGRESS.md`, `docs/OPEN_QUESTIONS.md` | `find docs -type f \| sort` (output in `docs/evidence/M0.md`) | pass | 2026-11-04 |
| M0-G2 | Every external API described or listed as unknown | source-tagged endpoint tables + unknown list | `bash docs/evidence/m0-recon.sh` | pass; unknowns listed in `docs/api-notes.md` §2.5 | 2026-11-04 |
| M0-G3 | Reference implementation read and pinned | clone + `npm test` (reference repo) | `git -C reference/poe-flip-lab rev-parse HEAD`, `npm test` | HEAD `45478df…`; 21/21 reference tests pass | 2026-11-04 |
| M0-G4 | Fixture request presented | F1–F6 with capture commands | — | presented in `docs/OPEN_QUESTIONS.md` §A | 2026-11-04 |
| A13 | No secrets in repo | no credential/HTML captured; only public JSON metadata and docs | n/a for M0 — no credential or stash data was captured or written; `find docs -type f \| sort` lists the artifacts | pass for M0 (nothing secret exists; real scan due in M1) | 2026-11-04 |
| A1 | Fits 110×100 with no overlap | — | — | not started (M3) | — |
| A2 | Adapts 100×60 / 130×90; too-small message | — | — | not started (M3) | — |
| A3 | Mouse: toggles, ranges, chips, headers, checkboxes, Sync, Search, Filters; wheel | — | — | not started (M4) | — |
| A4 | Keyboard equivalent for every mouse action | — | — | not started (M4) | — |
| A5 | Wealth total + d/h for Lifetime/1D/7D/30D | — | — | not started (M2) | — |
| A6 | Breakdown by category, divines + percentage | — | — | not started (M2) | — |
| A7 | Table columns, sorting, search, filters | — | — | not started (M3/M4) | — |
| A8 | Formatting matches all golden examples | — | — | not started (M1) | — |
| A9 | Sync works, non-blocking, rate-limited, success/failure | — | — | not started (M5) | — |
| A10 | All fault kinds readable, last good data kept | — | — | not started (M5) | — |
| A11 | mock and poe1 flows; live fails clearly when unavailable | — | — | not started (M6) | — |
| A12 | Terminal restored, including after panic | — | — | not started (M1/M3) | — |
| A14 | `make check` + `make e2e` green; all requirements evidenced | — | — | not started (M7) | — |

Evidence files: `docs/evidence/M0.md` (and the re-runnable `docs/evidence/m0-recon.sh`).
