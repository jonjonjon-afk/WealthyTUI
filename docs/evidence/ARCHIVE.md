# Evidence archive — milestones M0–M7.4

Consolidated on 2026-11-09 to keep `docs/evidence/` focused on current work. The milestone
files below were concatenated verbatim; each section keeps its original date, commands and
outputs. Current evidence lives in `docs/EVIDENCE.md` and the M8 files in `docs/evidence/`.
Cross-references inside the archived text still use the original milestone file names; use the
anchors below instead.

## Contents

- [M0 — recon and planning](#m0)
- [M1 — skeleton and core domain](#m1)
- [M2 — storage and aggregation](#m2)
- [M2.1 — range anchor, minimum span, precomputed totals](#m2-1)
- [M3 — static UI](#m3)
- [M4 — interaction and review fixes](#m4)
- [M4.1 — drill-in and review follow-ups](#m4-1)
- [M5 — sync, errors and data integrity](#m5)
- [M5.1 — suspicious confirmations and credential retry](#m5-1)
- [M6 — real providers](#m6)
- [M6.1 — cookie header file, auth check, snapshot semantics](#m6-1)
- [M7 — icons, retention, README, final report](#m7)
- [M7.1 — poe.ninja API update](#m7-1)
- [M7.2 — session/login prompt](#m7-2)
- [M7.3 — poe.ninja 5xx resilience](#m7-3)
- [M7.4 — no-new-data and read-only wording](#m7-4)

---

<a id="m0"></a>

# M0 evidence — recon and planning

Date: 2026-11-04. Session: Linux, `rustc 1.99.1`, `cargo 1.99.1`, `node v26.13.0`, `git 2.56.0`.
There is **no app code** at this milestone, so nothing here is an app test. This document records the
external facts the plan rests on and the exact commands that produced them.

Re-run everything with:

```bash
bash docs/evidence/m0-recon.sh
```

---

## Gate check (SPEC §8, M0)

| Gate item | Where it is proved |
|---|---|
| `docs/api-notes.md` exists, every endpoint/auth/shape described or marked unknown | `docs/api-notes.md` (source tags on every claim; §2.5 lists the unknowns) |
| `docs/PROGRESS.md` exists with the plan | `docs/PROGRESS.md` |
| `docs/OPEN_QUESTIONS.md` exists | `docs/OPEN_QUESTIONS.md` |
| Every external API the app needs is described or listed as unknown | §2–§3 of the raw run below, plus `docs/api-notes.md` |
| A list of requested fixtures is presented | `docs/OPEN_QUESTIONS.md` §A (F1–F6) |

---

## 1. Context observed at session start (real output, this session)

The reference repo the task referred to was **not** present:

```
$ ls -la reference
ls: cannot access 'reference': No such file or directory

$ git status
fatal: not a git repository (or any of the parent directories): .git
```

It is a public GitHub repository and the SPEC names commit `45478df`, so I cloned it read-only and
pinned that commit. The clone command and the resulting HEAD are in the raw run (§4, “reference repo
pinned commit”). The working tree was clean:

```
$ git -C reference/poe-flip-lab status --porcelain | head -5
(no output)
```

Docs directory casing: the checkout had `Docs/SPEC.md` while every path in `AGENTS.md`/`SPEC.md` is
`docs/`. I renamed `Docs/` → `docs/` (content unchanged); the rename is recorded in
`docs/OPEN_QUESTIONS.md` Q1.

---

## 2. poe.ninja — facts proved by the raw run

All of the following come from the JSON dumps in §4 (same session, same minute). Byte checksums are
included so a later reader can tell whether the service changed.

- **Leagues.** PoE 2 `Forbidden Rites` is the current temporary league; PoE 1 is `Allflame`. The
  values are the API `id`, not the web URL slug.
- **Divine rate, PoE 2.** `core.primary = "divine"`, `core.rates.chaos = 9.61`, divine line
  `primaryValue = 1`, chaos line `primaryValue = 0.104`. So 1 divine = 9.61 chaos.
- **Divine rate, PoE 1.** `core.primary = "chaos"`, `core.rates = {"divine": 0.002537}`, divine line
  `primaryValue = 394.2`. So 1 divine = 394.2 chaos — the same 394c implied by the golden screenshot.
- **PoE 1 divergence.** The stash-currency endpoint quotes Divine Orb at `340.2c`, the exchange
  endpoint at `394.2c`. We use the exchange endpoint.
- **PoE 2 item prices.** `primaryValue` is in divine: cheapest uniques `0.00146` (= 1 exalted at
  690 exalted/divine), median `0.01458`. The line's `category` is an equipment class (`"[Dagger]"`).
- **Outlier.** `Winter's Bite` has `primaryValue = 44485000` from `listingCount: 1` — proof that a
  naive price join can produce nonsense.
- **PoE 1 items.** `SkillGem` overview: 5,410 lines, 2.8 MB. `Thunderstorm` level 20 has
  `chaosValue = 394.2`, matching the golden row.
- **Error behaviour.** An unknown `type` returns HTTP **200** with `lines: []` (and `core.primary`
  silently flips to `chaos`). Status codes alone are not enough.
- **Caching.** `content-type: application/json`, `cache-control: no-cache`,
  `etag: W/33f8e847…`. The docs promise ~5 min HTTP caching and hourly/15-min data refresh, so local
  caching plus `If-None-Match` is required.

## 3. Wealthy Exile — facts proved by the raw run

- `GET https://wealthyexile.com/stash` without a cookie → **307** `location: /login`.
- `GET https://wealthyexile.com/login` → **307** to the official GGG OAuth authorize URL. Full
  location (one hop, captured this session):

```
location: https://www.pathofexile.com/oauth/authorize?client_id=wealthyexile&response_type=code&scope=account%3Aprofile+account%3Aleagues+account%3Acharacters+account%3Astashes+account%3Aguild%3Astashes+account%3Aleague_accounts+account%3Aitem_filter&state=123&redirect_uri=https%3A%2F%2Fwealthyexile.com%2Fsignin-poe&code_challenge=0HIWuSAmz14bQ4WwqVLbUNGXUb6UZ-lQ2kcAnyRgViE&code_challenge_method=S256
```

  That answers the SPEC's open question (“authentication is not visible in that commit”): the site
  uses Path of Exile OAuth with PKCE and then its own session cookie.
- `GET https://wealthyexile.com/api/stash` → **404**. The legacy JSON route the reference falls back
  to no longer exists.
- Public routes linked from the homepage: `/`, `/stash`, `/dust`, `/economy`, `/trade`,
  `/strategies/public`, `/login`, `/privacy-policy`, `/services`. No `/poe2` route.

---

## 4. Raw run (verbatim output)

Command:

```bash
cd /home/wps/Projects/wealthy
bash docs/evidence/m0-recon.sh
```

Output:

```text

== toolchain ==
rustc 1.99.1 (58cf8f9c3 2026-10-13) (Arch Linux rust 1:1.99.1-1)
cargo 1.99.1 (5f94df478 2026-08-27) (Arch Linux rust 1:1.99.1-1)
v26.13.0
git version 2.56.0

== reference repo pinned commit ==
45478dfd2980d17a71105f63472df13c2b1c5c37 2026-08-22 10:33:37 -0300 fix: update Wealthy Exile stash sync integration

== reference parser unit tests (reference repo, not this app) ==
ℹ tests 21
ℹ suites 0
ℹ pass 21
ℹ fail 0
ℹ cancelled 0
ℹ skipped 0
ℹ todo 0
ℹ duration_ms 81.955072

== poe.ninja PoE2 leagues ==
[{"id":"Forbidden Rites","name":"Forbidden Rites"},{"id":"Runes of Aldur","name":"Runes of Aldur"},{"id":"HC Forbidden Rites","name":"HC Forbidden Rites"},{"id":"HC Runes of Aldur","name":"HC Runes of Aldur"},{"id":"Standard","name":"Standard"},{"id":"Hardcore","name":"Hardcore"}]

== poe.ninja PoE1 leagues ==
[{"id":"Allflame","name":"Allflame"},{"id":"Hardcore Allflame","name":"Hardcore Allflame"},{"id":"Standard","name":"Standard"},{"id":"Hardcore","name":"Hardcore"}]

== poe.ninja PoE2 exchange Currency -> headers ==
HTTP/2 200 
content-type: application/json
cache-control: no-cache
etag: W/33f8e847d768e7c4277bc91ce4d7fa4a

== poe.ninja facts parsed from the responses above ==
poe2 exchange: bytes=25985 lines=51 top_level_items=51
  core.primary='divine' core.secondary='chaos' core.rates={'exalted': 690.2, 'chaos': 9.61}
  divine line: primaryValue=1 maxVolumeRate=0.104 maxVolumeCurrency=chaos
  chaos  line: primaryValue=0.104  maxVolumeRate=9.61
poe1 exchange: bytes=46568 lines=100 core.primary='chaos' core.rates={'divine': 0.002537}
  divine line: primaryValue=394.2 maxVolumeRate=0.002537
  chaos  line: primaryValue=1 maxVolumeRate=394.2
poe1 stash currency: lines=6 divine.chaosEquivalent=340.2
poe2 item overview UniqueWeapons: lines=148 core.primary='divine' core.rates={'exalted': 686.1, 'chaos': 9.43}
  primaryValue min=0.00146 median=0.01458 max=44485000
  max outlier: name="Winter's Bite" primaryValue=44485000 listingCount=1
  line fields: ['baseType', 'category', 'corrupted', 'detailsId', 'explicitModifiers', 'flavourText', 'icon', 'id', 'itemId', 'levelRequired', 'listingCount', 'name', 'primaryValue', 'propertyModifiers', 'sparkLine']
poe1 item overview UniqueWeapon: lines=510 keys=['lines']
poe2 exchange Fragments: lines=26
poe2 exchange UncutGems: lines=42
poe2 exchange Runes: lines=130
poe1 item overview SkillGem: lines=5410 keys=['lines']
  Thunderstorm L20: gemQuality=None corrupted=None chaosValue=394.2 divineValue=1.0

== poe.ninja unknown type: HTTP status is 200 with empty lines ==
http=200 body={"core":{"items":[],"rates":{},"primary":"chaos","secondary":"divine"},"lines":[],"items":[]}

== Wealthy Exile: unauthenticated GET /stash ==
HTTP/2 307 
cache-control: private, no-cache, no-store, max-age=0, must-revalidate
content-type: text/html; charset=utf-8
location: /login

== Wealthy Exile: /login first redirect hop (auth entry point) ==
HTTP/2 307 
location: https://www.pathofexile.com/oauth/authorize?client_id=wealthyexile&response_type=code&scope=account%3Aprofile+account%3Aleagues+account%3Acharacters+account%3Astashes+account%3Aguild%3Astash

== Wealthy Exile: legacy /api/stash ==
http=404

== Wealthy Exile: public routes on the home page ==
href="/"
href="/apple-icon.png?6a4091b65260b763"
href="/dust"
href="/economy"
href="/favicon.ico?4a9843c0b06380d7"
href="/icon.png?6a4091b65260b763"
href="/login"
href="/_next/static/chunks/webpack-ee8bbaee75d5b944.js?dpl=dpl_9p61iPUunSHkKxGNgo7kg5wasXQm"
href="/_next/static/css/8a9ff7c1a78e1335.css?dpl=dpl_9p61iPUunSHkKxGNgo7kg5wasXQm"
href="/privacy-policy"
href="/services"
href="/stash"
href="/strategies/public"
href="/trade"

== poe.ninja PoE1 DivinationCard category naming ==
lines 150 items[0] {'id': 'a-chilling-wind', 'name': 'A Chilling Wind', 'category': 'Cards'}

== checksums of the captured poe.ninja samples ==
1854e137fa68dee1c6a5f6d56888f14d9240b4cd3583ab0eef0ef2ee656b2a1f  bogus.json
b59fc7f0c3c0e81d94ade95b50de487fef79b9a5ad8b8437d85096392d67dbe4  poe1_exchange.json
9c9cc592e9d49b4b4415d3ce9242fe29f8c2892f7fa92107151eeb842b92b5ff  poe1_gems.json
a3e2729da79fca4cc09ceaa92de3c70319f6ef91aa4eb9f339c98fe158ca56f8  poe1_stash_currency.json
e12a6ea7b74376bb38613126e8182e53f62dff5a0e5475290c96090cfbcdbaef  poe1_uniques.json
0daa8a18a7d2c4cfeb553326fcde64509e3ee1c979208699a4dbc2c8e5fec375  poe2_currency.json
a4d25cce895388968238c168c880bc49465a494cb014168aa04f038ab6fc68db  poe2_Fragments.json
dbbd84305d4b8401c3858944291d29ad23dd3fc17fd1d3f2fcc045f1e5b7caf6  poe2_Runes.json
ce640954adefd8f28b5822610520bef4c52c6e8ea6b9795cbe107d1fb4d48eeb  poe2_UncutGems.json
fa2eeafb146ccf073167811b16c257cad64031964d6ae5e07cefbc9b0a49ea94  poe2_uniques.json
3957058 total
```

Notes:

- The `/login` location in the script output is truncated to 200 characters on purpose; the full
  value is quoted in §3.
- The “reference parser unit tests” block is the **reference project's** test suite, run to prove the
  behaviour I am porting is green at that commit. It is not evidence about `stash-tui`.
- The `poe1 item overview SkillGem` line proves the response has no `core` object (`keys=['lines']`).

---

## 5. What remains unverified (explicitly, per the evidence rules)

These are **not** claims; they are open items. They all require a logged-in session (see
`docs/OPEN_QUESTIONS.md` §A):

- The authenticated `/stash` HTML: table columns, flight payload, tab names/colours/order, “Synced …
  ago” text, sync-state fields.
- `tabID → tab name/colour` mapping.
- The JS chunk that contains the `syncUser`/`syncTabs` server-action id, and whether it still exists
  in the current deployment.
- The sync POST body/response on the current deployment.
- The cookie name (`session` is reference-only) and session lifetime.
- Whether Wealthy Exile exposes PoE 2 stashes and how the game is selected.
- Any 429/5xx behaviour and rate limits on Wealthy Exile.

No credential, cookie, token, or personal stash row was captured, stored, or committed in this
milestone.

---

<a id="m1"></a>

# M1 evidence — skeleton and core domain

Date: 2026-11-04. Commit with the code for this milestone: `8b429de`.

Everything below was run in this session from `/home/wps/Projects/wealthy`. No app behaviour is
claimed beyond what is pasted here.

## Gate check (SPEC §8, M1)

| Gate item | Proof |
|---|---|
| `make check` green (fmt, clippy `-D warnings`, tests) | §2 below |
| `tests/format.rs` asserts all golden examples | §3; `cargo test --test format` |
| `cargo run -- --source mock --dump` prints a plain-text table and exits | §4 |
| Terminal guard + panic hook (AGENTS M1 requirement) | §5, PTY byte-level check |

---

## 1. Repository state

```text
$ git log --oneline -1
8b429de feat: M1 skeleton, money model, mock provider and dump gate
```

`.gitignore` excludes `reference/` (nested read-only checkout), `target/`, the SQLite DB, logs,
credentials, private fixture captures, and the user's design screenshot (it contains personal tab
names).

---

## 2. `make check` (verbatim)

Command:

```bash
make check
```

Output (exit status 0):

```text
cargo fmt --check
cargo clippy --all-targets -- -D warnings
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.11s
cargo test
    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.12s
     Running unittests src/lib.rs (target/debug/deps/stash_tui-15ad7fd25d49d196)

running 31 tests
test clock::tests::system_clock_is_after_the_2020s ... ok
test clock::tests::fake_clock_is_controllable ... ok
test dump::tests::header_names_source_game_and_league ... ok
test dump::tests::numbers_use_the_money_module_and_thousands_separators ... ok
test model::tests::games_and_sources_have_stable_strings ... ok
test dump::tests::empty_stash_renders_without_panicking ... ok
test logging::tests::log_directory_is_under_a_data_directory ... ok
test dump::tests::rows_are_sorted_by_total_descending ... ok
test model::tests::item_totals_are_quantity_times_unit_price ... ok
test money::tests::divine_values_use_one_decimal_and_drop_trailing_zero ... ok
test money::tests::chaos_values_follow_the_three_bands ... ok
test cli::tests::defaults_are_mock_poe2_with_a_seed ... ok
test cli::tests::the_gate_command_parses ... ok
test money::tests::divines_helper_formats_rates ... ok
test money::tests::exactly_one_divine_stays_in_chaos_because_the_screenshot_wins ... ok
test money::tests::negative_values_keep_their_sign ... ok
test money::tests::non_finite_values_are_not_money ... ok
test money::tests::quantities_use_thousands_separators ... ok
test money::tests::rates_are_plain_numbers ... ok
test money::tests::unusable_rate_falls_back_to_chaos ... ok
test providers::mock::tests::chaos_is_always_one_chaos_and_divine_matches_the_rate ... ok
test providers::mock::tests::different_seeds_produce_different_quantities ... ok
test providers::mock::tests::every_tab_matches_at_least_one_item_and_every_item_has_a_tab ... ok
test providers::mock::tests::price_provider_reports_the_game_rate ... ok
test providers::tests::request_falls_back_to_the_game_default_league ... ok
test providers::mock::tests::quantities_and_prices_are_positive ... ok
test providers::mock::tests::prices_drift_between_hours ... ok
test providers::tests::unimplemented_sources_fail_with_a_clear_message ... ok
test providers::mock::tests::loading_is_deterministic_for_the_same_clock_and_seed ... ok
test cli::tests::unknown_sources_and_games_are_rejected ... ok
test cli::tests::every_fault_kind_parses ... ok

test result: ok. 31 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running unittests src/main.rs (target/debug/deps/stash_tui-276132544111bc2f)

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running tests/cli_dump.rs (target/debug/deps/cli_dump-7ca734398eabe321)

running 3 tests
test dump_honours_game_and_league ... ok
test dump_prints_a_table_and_exits ... ok
test unimplemented_sources_fail_loudly ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s

     Running tests/format.rs (target/debug/deps/format-ca22f1c01d2b2151)

running 4 tests
test the_wealth_panel_shows_23_divines ... ok
test divines_per_hour_uses_the_divines_formatter ... ok
test every_golden_row_matches_the_screenshot ... ok
test the_breakdown_cells_match_the_screenshot ... ok

test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

   Doc-tests stash_tui

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

Total: 38 tests (31 unit + 3 binary + 4 golden), 0 failed.

---

## 3. Golden examples (`tests/format.rs`)

The test encodes all ten rows from SPEC §6 plus the wealth panel (`23d`) and the twelve breakdown
cells, using the implied rate 394c. It passed in the `make check` run above:

```text
test every_golden_row_matches_the_screenshot ... ok
test the_wealth_panel_shows_23_divines ... ok
test the_breakdown_cells_match_the_screenshot ... ok
test divines_per_hour_uses_the_divines_formatter ... ok
```

One rule needed a decision, recorded in `src/money.rs`: the golden row
`Thunderstorm - 20/0 | 394c | 394c` is exactly one divine at the implied 394c rate, yet the
screenshot shows chaos. Per SPEC §6 (“the screenshot examples win”), `format_value` only switches to
divines when the value is **strictly greater** than one divine. That behaviour is pinned by
`money::tests::exactly_one_divine_stays_in_chaos_because_the_screenshot_wins`.

---

## 4. The gate command

```bash
cargo run --quiet -- --source mock --dump
```

Output (exit status 0; byte-identical to `docs/evidence/M1-dump.txt`):

```text
stash-tui dump — synthetic data, no network
source=mock  game=poe2  league=Forbidden Rites  divine_rate=9.61c  items=28
total: 130.3d (1252c)

NAME                           TAB    CATEGORY             QTY      UNIT   TOTAL
--------------------------------------------------------------------------------
Chaos Orb                      $$$    Currency             720        1c   74.9d
Breach Splinter                FRAGS  Fragments          3,557    0.029c   10.9d
Divine Orb                     $$$    Currency               7      9.6c      7d
Simulacrum Splinter            FRAGS  Fragments            230      0.2c    4.7d
Perfect Essence of Flames      ESS    Essences               4      8.8c    3.7d
Uncut Skill Gem (Level 19)     GEM    Skill Gems             5      5.7c      3d
Liquid Emotion (Ire)           DELI   Delirium Orbs         69      0.4c    2.8d
Greater Essence of Haste       ESS    Essences              14      1.9c    2.8d
Liquid Emotion (Guilt)         DELI   Delirium Orbs         25        1c    2.7d
Thunderstorm - 20/0            GEM    Skill Gems             2        1d      2d
Artificer's Orb                $$$    Currency             103      0.2c      2d
Essence of the Body            ESS    Essences              61      0.3c    1.8d
Orb of Annulment               $$$    Currency              15      1.1c    1.7d
Waystone (Tier 15)             MAP    Maps                  28      0.5c    1.4d
Harvest Scarab of Doubling     FRAGS  Scarabs                4      3.3c    1.4d
Regal Orb                      $$$    Currency             308     0.04c    1.3d
Exalted Orb                    $$$    Currency             833    0.014c    1.2d
Prismatic Catalyst             dump   Currency               5        2c      1d
Precursor Tablet (Irradiated)  MAP    Tablets                3        3c      9c
Expedition Logbook             FRAGS  Fragments              4      1.4c    5.7c
The Journalist                 dump   Divination Cards       1      5.2c    5.2c
Morior Invictus                Uniq   Unique Armours         1      4.8c    4.8c
Rogue's Marker                 dump   Currency          27,544  0.00015c    4.1c
Uncut Support Gem (Level 18)   GEM    Skill Gems             4      0.8c    3.4c
Scroll of Wisdom               dump   Currency             688   0.0048c    3.3c
Chromatic Orb                  dump   Currency              19      0.1c    2.1c
The Three Dragons              Uniq   Unique Armours         2      0.2c    0.4c
Widowhail                      Uniq   Unique Weapons         4    0.014c  0.057c

28 items across 8 tabs
```

Milestone 1 note: exactly one divine renders as chaos (`Divine Orb ... 9.6c` at a 9.61c rate), the
same rule that makes the screenshot's 394c unit price correct. This is intentional; the M3 review can
confirm it still looks right next to the real layout.

The unimplemented sources fail loudly rather than silently using mock data:

```text
$ cargo run --quiet -- --source live --dump; echo "exit=$?"
error: source live is not available yet (arrives in Milestone 6)
exit=1
```

(stdout was 0 bytes; the error went to stderr before any TUI was entered.)

---

## 5. Terminal restore, including after a panic

`tmux` is **not installed** in this environment, so per AGENTS.md the fallback is a PTY test. I used
only the Python standard library (`scripts/pty_smoke.py`) rather than adding Rust dependencies.
It checks the raw byte stream for the alternate-screen and mouse-capture sequences and the exit code.

```bash
python3 scripts/pty_smoke.py ./target/debug/stash-tui
```

Output (exit status 0):

```text
normal quit (q): ok exit=0
  alt_screen_on=yes alt_screen_off=yes mouse_on=yes mouse_off=yes restore_after_enter=yes marker=yes exit_code=yes quit_key_seen=yes
panic restore: ok exit=101
  alt_screen_on=yes alt_screen_off=yes mouse_on=yes mouse_off=yes restore_after_enter=yes marker=yes exit_code=yes panic_message=yes
```

The panic is triggered by the debug-only `STASH_TUI_TEST_PANIC` test hook in the stub UI (documented
in `src/stub_ui.rs`); it exists so the panic hook can be proved rather than assumed.

`make e2e` runs both the dump and this PTY check:

```text
scripts/e2e.sh
e2e: dump ok (36 lines in docs/evidence/e2e-dump.txt)
normal quit (q): ok exit=0
  alt_screen_on=yes alt_screen_off=yes mouse_on=yes mouse_off=yes restore_after_enter=yes marker=yes exit_code=yes quit_key_seen=yes
panic restore: ok exit=101
  alt_screen_on=yes alt_screen_off=yes mouse_on=yes mouse_off=yes restore_after_enter=yes marker=yes exit_code=yes panic_message=yes
```

---

## 6. CLI surface (real output)

```text
$ cargo run --quiet -- --help
Path of Exile stash wealth in Divine Orbs

Usage: stash-tui [OPTIONS]

Options:
      --game <GAME>            Game whose stash and prices to use [default: poe2] [possible values: poe1, poe2]
      --source <SOURCE>        Where the data comes from [default: mock] [possible values: mock, poe1, live]
      --league <LEAGUE>        League id (for example "Forbidden Rites"). Defaults to the current league
      --seed <SEED>            Seed for the deterministic mock source [default: 1337]
      --demo-history <WINDOW>  Backfill mock history, e.g. 30d (implemented in Milestone 2)
      --inject-fault <KIND>    Make the mock source misbehave on demand (Milestone 5) [possible values: auth, ratelimit, timeout, malformed, partial]
      --dump                   Print a plain-text table and exit instead of starting the TUI
      --no-icons               Disable category icons (icons arrive in Milestone 7)
  -h, --help                   Print help
  -V, --version                Print version
```

---

## 7. Secret scan (A13)

```text
$ git ls-files | grep -Ei '(^|/)(\.env|credentials|secrets?|private)|\.(sqlite|sqlite3|db|log)$'
none
$ git grep -nE '(WEALTHY_EXILE_(COOKIE|TOKEN)[[:space:]]*=|Cookie:[[:space:]]*session=)' -- . \
    ':!docs/api-notes.md' ':!docs/OPEN_QUESTIONS.md' ':!docs/evidence/M0.md' ':!docs/evidence/M1.md'
none outside documentation
```

No credentials, cookies, stash data, databases or logs are tracked. `reference/` and the user's
screenshot are gitignored.

---

## 8. Not verified in this milestone

- No network provider is implemented (`--source poe1|live` fails with a typed error, by design).
- The stub screen is **not** the product UI; the real layout/behaviour is M3/M4.
- No storage/aggregation yet (M2).
- `--demo-history` and `--inject-fault` parse but do nothing yet (M2/M5).
- The log file is created lazily; no log content is claimed here.

---

<a id="m2"></a>

# M2 evidence — storage and aggregation

Date: 2026-11-04. Commits: `919a0ee` (feature), `b217cf1` (isolation test). Everything below was
run in this session from `/home/wps/Projects/wealthy`.

> Historical note: M2.1 (see `docs/evidence/M2.1.md`) changed the range anchor to `clock.now()` and
> upgraded the schema to v2 with precomputed totals. The M2 numbers below remain valid for the
> 30-day demo because it ends at the clock; the v1 schema description is superseded.
Per the approved rule, **all timeline unit tests use `FakeClock` and temporary databases**; real
clock/data-dir paths are only exercised by the isolation integration tests, which use a private
`XDG_DATA_HOME`/`--db`.

Note on process: the PTY checks from M1 only prove terminal state (alternate screen / mouse capture),
not rendered content. For M3 the user will install tmux so screen captures are real; no M2 claim
depends on terminal output.

## Gate check (SPEC §8, M2)

| Gate item | Proof |
|---|---|
| Lifetime / 1D / 7D / 30D totals and rates correct | §2 tests, §4 demo output |
| `n/a` with fewer than 2 snapshots | §2, §4 (`M2-dump.txt`) |
| Negative deltas allowed | §2 |
| Rate change: each snapshot at its own rate; old snapshots never recomputed | §2 |
| Duplicate and out-of-order timestamps handled | §2 |
| Range boundary exactly on a snapshot | §2 |
| Empty database | §2 |
| Migrations applied twice (idempotent) | §2, §3 (`user_version = 1`) |
| Per-item quantity + unit price stored for the later constant-prices figure | §3 |
| Data isolation (mock/poe1/live separate DBs, `--db` override) | §5 |
| DB path in dump/status output | §4, §5 |
| `--mock-divine-rate` | §4 |
| `STASH_TUI_TEST_PANIC` compiled out of release | §6 |

---

## 1. `make check` (verbatim, exit 0)

```text
cargo fmt --check
cargo clippy --all-targets -- -D warnings
    Checking stash-tui v0.1.0 (/home/wps/Projects/wealthy)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.26s
cargo test
    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.07s
     Running unittests src/lib.rs (target/debug/deps/stash_tui-1ea3d58cae6178c8)

running 60 tests
test aggregate::tests::a_rate_change_uses_each_snapshots_own_rate ... ok
test aggregate::tests::breakdown_of_nothing_is_empty_and_shares_are_finite ... ok
test aggregate::tests::breakdown_groups_sorts_and_caps_at_eleven_plus_other ... ok
test aggregate::tests::breakdown_with_eleven_or_fewer_categories_has_no_other ... ok
test aggregate::tests::a_range_boundary_is_inclusive_and_excludes_one_millisecond_earlier ... ok
test aggregate::tests::negative_deltas_are_allowed ... ok
test aggregate::tests::fewer_than_two_snapshots_means_na_rates ... ok
test aggregate::tests::ranges_select_the_right_snapshots_and_totals ... ok
test aggregate::tests::out_of_order_input_is_sorted_before_calculation ... ok
test aggregate::tests::identical_timestamps_cannot_divide_by_zero ... ok
test clock::tests::fake_clock_is_controllable ... ok
test clock::tests::system_clock_is_after_the_2020s ... ok
test demo::tests::timestamps_are_aligned_to_the_step ... ok
test cli::tests::a_custom_database_path_parses ... ok
test dump::tests::empty_stash_renders_without_panicking ... ok
test dump::tests::numbers_use_the_money_module_and_thousands_separators ... ok
test dump::tests::header_names_source_game_league_database_and_snapshot ... ok
test cli::tests::defaults_are_mock_poe2_with_a_seed ... ok
test logging::tests::log_directory_is_under_a_data_directory ... ok
test dump::tests::rows_are_sorted_by_total_descending ... ok
test dump::tests::ranges_show_na_below_two_snapshots ... ok
test model::tests::games_and_sources_have_stable_strings ... ok
test model::tests::item_totals_are_quantity_times_unit_price ... ok
test money::tests::chaos_values_follow_the_three_bands ... ok
test cli::tests::the_gate_command_parses ... ok
test cli::tests::unknown_sources_and_games_are_rejected ... ok
test money::tests::divine_values_use_one_decimal_and_drop_trailing_zero ... ok
test money::tests::divines_helper_formats_rates ... ok
test money::tests::exactly_one_divine_stays_in_chaos_because_the_screenshot_wins ... ok
test money::tests::negative_values_keep_their_sign ... ok
test money::tests::non_finite_values_are_not_money ... ok
test money::tests::quantities_use_thousands_separators ... ok
test money::tests::rates_are_plain_numbers ... ok
test cli::tests::every_fault_kind_parses ... ok
test money::tests::the_divine_boundary_has_an_epsilon_on_both_sides ... ok
test money::tests::unusable_rate_falls_back_to_chaos ... ok
test paths::tests::each_source_gets_its_own_database_file ... ok
test paths::tests::override_wins_for_every_source ... ok
test providers::mock::tests::chaos_is_always_one_chaos_and_divine_matches_the_rate ... ok
test providers::mock::tests::a_rate_override_is_used_for_both_games ... ok
test providers::mock::tests::different_seeds_produce_different_quantities ... ok
test cli::tests::mock_rate_and_demo_window_are_validated ... ok
test providers::mock::tests::every_tab_matches_at_least_one_item_and_every_item_has_a_tab ... ok
test providers::mock::tests::price_provider_reports_the_game_rate ... ok
test providers::mock::tests::loading_is_deterministic_for_the_same_clock_and_seed ... ok
test providers::tests::request_falls_back_to_the_game_default_league ... ok
test providers::mock::tests::quantities_and_prices_are_positive ... ok
test providers::mock::tests::prices_drift_between_hours ... ok
test providers::tests::unimplemented_sources_fail_with_a_clear_message ... ok
test store::tests::duplicate_timestamps_replace_instead_of_duplicating ... ok
test store::tests::round_trips_items_tabs_and_prices ... ok
test store::tests::each_point_carries_its_own_rate_and_divines ... ok
test store::tests::empty_database_has_no_points_or_latest ... ok
test store::tests::saving_many_writes_everything_in_one_call ... ok
test store::tests::migrations_are_idempotent_and_preserve_data ... ok
test store::tests::out_of_order_inserts_are_read_back_in_time_order ... ok
test demo::tests::the_divine_orb_always_equals_the_snapshot_rate ... ok
test demo::tests::backfill_writes_one_snapshot_every_thirty_minutes ... ok
test demo::tests::backfill_is_idempotent ... ok
test demo::tests::backfill_produces_growth_over_the_window ... ok

test result: ok. 60 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.33s

     Running unittests src/main.rs (target/debug/deps/stash_tui-d7052c6b264b9ee5)

running 0 tests
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running tests/cli_dump.rs (target/debug/deps/cli_dump-603907325f03cb11)

running 5 tests
test demo_history_is_rejected_for_real_sources ... ok
test dump_prints_a_table_and_exits ... ok
test dump_honours_game_league_and_the_divine_rate_override ... ok
test unimplemented_sources_fail_loudly_and_without_writing_data ... ok
test demo_history_produces_ranges_and_snapshots ... ok

test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s

     Running tests/format.rs (target/debug/deps/format-ff94e08531cf9906)

running 4 tests
test divines_per_hour_uses_the_divines_formatter ... ok
test the_wealth_panel_shows_23_divines ... ok
test the_breakdown_cells_match_the_screenshot ... ok
test every_golden_row_matches_the_screenshot ... ok

test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running tests/storage_isolation.rs (target/debug/deps/storage_isolation-76554825b537a963)

running 4 tests
test a_failed_live_run_creates_no_database_at_all ... ok
test a_mock_run_does_not_touch_the_live_or_poe1_database ... ok
test a_db_override_is_used_instead_of_the_source_path ... ok
test a_dump_persists_a_readable_snapshot_in_the_source_database ... ok

test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s

   Doc-tests stash_tui

running 0 tests
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

Total: **73 tests**, 0 failed. Tolerance in range tests is `1e-9` (see `close`/`close_opt` in
`src/aggregate.rs`).

## 2. Which test covers which M2 requirement

| Requirement | Test(s) |
|---|---|
| Lifetime/1D/7D/30D selection and totals | `aggregate::tests::ranges_select_the_right_snapshots_and_totals`, `demo::tests::backfill_writes_one_snapshot_every_thirty_minutes` |
| `n/a` under two snapshots | `aggregate::tests::fewer_than_two_snapshots_means_na_rates`, `dump::tests::ranges_show_na_below_two_snapshots` |
| Negative deltas | `aggregate::tests::negative_deltas_are_allowed` |
| Rate change, own rate, no recomputation | `aggregate::tests::a_rate_change_uses_each_snapshots_own_rate`, `store::tests::each_point_carries_its_own_rate_and_divines` |
| Duplicate timestamps | `store::tests::duplicate_timestamps_replace_instead_of_duplicating` |
| Out-of-order timestamps | `store::tests::out_of_order_inserts_are_read_back_in_time_order`, `aggregate::tests::out_of_order_input_is_sorted_before_calculation` |
| Range boundary exactly on a snapshot | `aggregate::tests::a_range_boundary_is_inclusive_and_excludes_one_millisecond_earlier` |
| Empty DB | `store::tests::empty_database_has_no_points_or_latest`, `aggregate::tests::fewer_than_two_snapshots_means_na_rates` |
| Migrations twice / idempotent | `store::tests::migrations_are_idempotent_and_preserve_data` |
| Per-item quantity + price stored | `store::tests::round_trips_items_tabs_and_prices`, `tests/storage_isolation.rs::a_dump_persists_a_readable_snapshot_in_the_source_database` |
| Breakdown (11 + Other, percentage) | `aggregate::tests::breakdown_groups_sorts_and_caps_at_eleven_plus_other`, `..._with_eleven_or_fewer_categories_has_no_other`, `..._of_nothing_is_empty_and_shares_are_finite` |
| Divine boundary epsilon | `money::tests::the_divine_boundary_has_an_epsilon_on_both_sides` |
| Data isolation | `tests/storage_isolation.rs` (4 tests) |

## 3. Stored data (real query output)

```text
$ python3 - <<'PY'
import sqlite3
c = sqlite3.connect('/tmp/opencode/m2e/demo30.sqlite3')
q = lambda sql, *a: c.execute(sql, a).fetchone()
print("user_version:", q("pragma user_version")[0])
print("snapshots/items/tabs:", q("select count(*) from snapshots")[0], q("select count(*) from snapshot_items")[0], q("select count(*) from snapshot_tabs")[0])
print("duplicate timestamps:", q("select count(*) from (select taken_at,game,league,count(*) c from snapshots group by 1,2,3 having c>1)")[0])
print("first sample item:", q("select name,quantity,unit_price_chaos from snapshot_items order by id limit 1"))
print("divine at first snapshot:", q("select i.unit_price_chaos, s.divine_rate_chaos from snapshot_items i join snapshots s on s.id=i.snapshot_id where i.name='Divine Orb' order by s.taken_at limit 1"))
PY
```

Output:

```text
user_version: 1
snapshots/items/tabs: 1441 40348 11528
duplicate timestamps: 0
first sample item: ('Divine Orb', 5, 9.61)
divine at first snapshot: (9.61, 9.61)
```

So each snapshot stores every item's quantity and unit price (40,348 rows for 1,441 snapshots), plus
the tab metadata (11,528 rows). The "at constant prices" figure needs nothing more.

## 4. Dump output (DB path, ranges, rate override)

Single snapshot — rate is `n/a`, not `0` (full file: `docs/evidence/M2-dump.txt`):

```text
$ target/debug/stash-tui --source mock --db /tmp/.../single.sqlite3 --dump
...
28 items across 8 tabs
ranges:
  Lifetime      130.3d           n/a  (1 snapshot)
  1D            130.3d           n/a  (1 snapshot)
  7D            130.3d           n/a  (1 snapshot)
  30D           130.3d           n/a  (1 snapshot)
```

`--demo-history 30d` — 1,441 snapshots at 30-minute steps (full file:
`docs/evidence/M2-demo-30d.txt`):

```text
$ target/debug/stash-tui --source mock --db /tmp/.../demo30.sqlite3 --demo-history 30d --dump
...
28 items across 8 tabs
ranges:
  Lifetime      130.3d      0.067d/h  (1441 snapshots)
  1D            130.3d      0.067d/h  (49 snapshots)
  7D            130.3d      0.069d/h  (337 snapshots)
  30D           130.3d      0.067d/h  (1441 snapshots)
```

Re-running the same demo twice against the same fresh database kept the row count at 1,441
(idempotent aligned timestamps). Real output:

```text
$ for i in 1 2; do target/debug/stash-tui --source mock --db /tmp/.../demo.sqlite3 \
      --demo-history 30d --dump | tail -5 > run$i.txt; done
$ cat run1.txt
ranges:
  Lifetime      130.3d      0.067d/h  (1441 snapshots)
  1D            130.3d      0.067d/h  (49 snapshots)
  7D            130.3d      0.069d/h  (337 snapshots)
  30D           130.3d      0.067d/h  (1441 snapshots)
$ cat run2.txt
ranges:
  Lifetime      130.3d      0.067d/h  (1441 snapshots)
  1D            130.3d      0.067d/h  (49 snapshots)
  7D            130.3d      0.069d/h  (337 snapshots)
  30D           130.3d      0.067d/h  (1441 snapshots)
$ python3 -c "import sqlite3; print('snapshots after two runs:', sqlite3.connect('/tmp/.../demo.sqlite3').execute('select count(*) from snapshots').fetchone()[0])"
snapshots after two runs: 1441
```

`--mock-divine-rate` (full file: `docs/evidence/M2-rate-394.txt`) shows both formatting branches:

```text
$ target/debug/stash-tui --source mock --game poe1 --mock-divine-rate 394 --db /tmp/.../r394.sqlite3 --dump
source=mock  game=poe1  league=Allflame  divine_rate=394c  items=28
Divine Orb                     $$$    Currency               7     394c     7d
Thunderstorm - 20/0            GEM    Skill Gems             2       1d     2d
Scroll of Wisdom               dump   Currency             688     0.2c    136c
```

The dump header also records the database path:

```text
database: /tmp/opencode/m2e/single.sqlite3
snapshot: id=1 taken_at=1793824709161
```

## 5. Data isolation (real run, private `XDG_DATA_HOME`)

```text
$ XDG_DATA_HOME=/tmp/opencode/m2iso ./target/debug/stash-tui --source mock --dump | sed -n '1,4p'
stash-tui dump — synthetic mock data, no network
source=mock  game=poe2  league=Forbidden Rites  divine_rate=9.61c  items=28
database: /tmp/opencode/m2iso/stash-tui/mock.sqlite3
snapshot: id=1 taken_at=1793824798543

$ find /tmp/opencode/m2iso -name '*.sqlite3' | sort
/tmp/opencode/m2iso/stash-tui/mock.sqlite3

$ XDG_DATA_HOME=/tmp/opencode/m2iso ./target/debug/stash-tui --source live --dump
error: source live is not available yet (arrives in Milestone 6)
exit=1

$ find /tmp/opencode/m2iso -name '*.sqlite3' | sort
/tmp/opencode/m2iso/stash-tui/mock.sqlite3
```

No `live.sqlite3` or `poe1.sqlite3` was created, by the demo run or by the failed live run. The
integration tests assert the same with temporary data dirs, plus the `--db` override case.

## 6. `STASH_TUI_TEST_PANIC` is absent from release builds

The panic hook trigger is inside `#[cfg(debug_assertions)]` in `src/stub_ui.rs`. After rebuilding
both profiles:

```text
$ cargo build --release
    Finished `release` profile [optimized] target(s) in 1.93s

$ echo "debug: deliberate=$(grep -a -c 'deliberate panic' target/debug/stash-tui) env=$(grep -a -c 'STASH_TUI_TEST_PANIC' target/debug/stash-tui)"
debug: deliberate=1 env=1

$ echo "release: deliberate=$(grep -a -c 'deliberate panic' target/release/stash-tui) env=$(grep -a -c 'STASH_TUI_TEST_PANIC' target/release/stash-tui)"
release: deliberate=0 env=0
```

Both the panic message and the environment-variable name are compiled out of the release binary.

## 7. `make e2e` (exit 0)

```text
scripts/e2e.sh
e2e: dump ok (43 lines in docs/evidence/e2e-dump.txt)
e2e: demo history ok (5 range lines in docs/evidence/e2e-demo.txt)
normal quit (q): ok exit=0
  alt_screen_on=yes alt_screen_off=yes mouse_on=yes mouse_off=yes restore_after_enter=yes marker=yes exit_code=yes quit_key_seen=yes
panic restore: ok exit=101
  alt_screen_on=yes alt_screen_off=yes mouse_on=yes mouse_off=yes restore_after_enter=yes marker=yes exit_code=yes panic_message=yes
```

As noted at the top, these PTY checks prove terminal state only; rendered-content captures wait for
M3/tmux.

## 8. Not verified in this milestone

- The real UI still does not exist; the wealth panel/table display arrives in M3/M4. A5/A6 are proved
  at the model layer here.
- No real providers (M6); `--source poe1|live` still fail with the typed M6 error.
- The "at constant prices" figure is stored-for but not rendered (approved deferral).
- No `--inject-fault` behaviour yet (M5).

---

<a id="m2-1"></a>

# M2.1 evidence — range anchor, minimum span, precomputed totals

Date: 2026-11-04. Follow-up fixes approved after M2. All commands were run in this session from
`/home/wps/Projects/wealthy`.

## What changed

1. **Ranges are anchored at the injected clock (`now`)**, not at the latest snapshot. Nothing inside
   the window means `n/a`; future snapshots are ignored. The new test sets the clock 3 days after the
   last snapshot: 1D is empty/`n/a`, 7D still has the last snapshot.
2. **`MIN_RATE_SPAN_MS = 15 * 60 * 1000`** (named constant). Fewer than 15 minutes between the first
   and last snapshot in the window makes the **rate** `n/a`; the total and the change are still
   shown. Tests cover exactly 15 minutes (rate available) and 15 minutes − 1 ms (rate `n/a`).
3. **Schema v2** adds `snapshots.total_chaos` and `snapshot_tabs.total_chaos`. The migration also
   backfills existing v1 rows. `Store::points` (used by ranges and the chart) reads only
   `snapshots.total_chaos`; it never joins or sums `snapshot_items`. A test corrupts the item rows
   after insert and asserts the range total does not change, and asserts the query plan does not
   mention `snapshot_items`.
4. Hand-computed aggregation test (`a_hand_computed_45_day_timeline_matches_literal_constants`):
   30D expected values are literal constants (`118.0d`, `108.0d`, `600h`, `0.18d/h`), not derived
   from the implementation. The same test has a 60-day-old point so Lifetime (3 snapshots) and 30D
   (2 snapshots) differ.

Retention/downsampling is recorded as an M7 to-do in `docs/PROGRESS.md`.

---

## `make check` (exit 0)

```text
$ make check
test result: ok. 66 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.31s
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

Total: **79 tests**, 0 failed. The targeted tests (verbatim lines from the same run):

```text
test aggregate::tests::a_stale_latest_snapshot_makes_short_ranges_na ... ok
test aggregate::tests::a_rate_needs_at_least_fifteen_minutes_of_span ... ok
test aggregate::tests::a_hand_computed_45_day_timeline_matches_literal_constants ... ok
test store::tests::v2_migration_backfills_totals_from_v1_rows ... ok
test store::tests::range_queries_use_precomputed_totals_and_never_sum_item_rows ... ok
test store::tests::tab_totals_are_stored_per_tab ... ok
```

## Schema v2 and the query plan (real SQLite output)

```bash
target/debug/stash-tui --source mock --db /tmp/opencode/m21/demo.sqlite3 --demo-history 30d --dump
python3 - <<'PY'
import sqlite3
c = sqlite3.connect('/tmp/opencode/m21/demo.sqlite3')
q = lambda sql: c.execute(sql).fetchall()
print("user_version:", q("pragma user_version")[0][0])
print("snapshots columns:", [r[1] for r in q("pragma table_info(snapshots)")])
print("snapshot_tabs columns:", [r[1] for r in q("pragma table_info(snapshot_tabs)")])
print("snapshots with non-zero total:", q("select count(*) from snapshots where total_chaos > 0")[0][0])
print("tabs with non-zero total:", q("select count(*) from snapshot_tabs where total_chaos > 0")[0][0])
print("query plan:")
for row in q("""
EXPLAIN QUERY PLAN
SELECT s.id, s.taken_at, s.divine_rate_chaos, s.total_chaos
FROM snapshots s
WHERE s.game = 'poe2' AND s.league = 'Forbidden Rites'
ORDER BY s.taken_at ASC, s.id ASC
"""):
    print(" ", row[3])
PY
```

Output:

```text
user_version: 2
snapshots columns: ['id', 'taken_at', 'game', 'league', 'divine_rate_chaos', 'total_chaos']
snapshot_tabs columns: ['id', 'snapshot_id', 'tab_id', 'name', 'colour', 'position', 'item_count', 'total_chaos']
snapshots with non-zero total: 1441
tabs with non-zero total: 11528
query plan:
  SEARCH s USING INDEX idx_snapshots_lookup (game=? AND league=?)
```

The plan touches only the `snapshots` index; `snapshot_items` does not appear.

The demo still produces the expected ranges with the new `now` anchor (the demo's clock is aligned to
the last step):

```text
ranges:
  Lifetime      130.3d      0.067d/h  (1441 snapshots)
  1D            130.3d      0.067d/h  (49 snapshots)
  7D            130.3d      0.069d/h  (337 snapshots)
  30D           130.3d      0.067d/h  (1441 snapshots)
```

## Not verified

- The M2 UI does not exist yet; the range changes are proved at the model layer and in `--dump`.
- Retention/downsampling is deferred to M7 (recorded in `docs/PROGRESS.md`).

---

<a id="m3"></a>

# M3 evidence — static UI

Date: 2026-11-04. Full test log: `docs/evidence/M3-check.txt`. Full e2e log:
`docs/evidence/M3-e2e.txt`.

> M4 note: mock tab names and category labels changed after this milestone (synthetic `Currency
> Stash` etc., `Div. Cards`). The authoritative current 110×100 snapshots are the M4 ones; this file
> is the M3 record.

## Gate check (SPEC §8, M3)

| Gate item | Proof |
|---|---|
| Every panel rendered from mock data | `tests/snapshots/ui__mock_*.snap`, tmux capture `M3-screen.txt` |
| Responsive layout | 110×100, 100×60, 130×90, **53×116**, plus 60×20 too-small |
| Too-small screen | `ui__too_small_60x20.snap` |
| `insta` snapshots at all required sizes, reviewed | 9 snapshots in `tests/snapshots/` |
| Both mock and screenshot-derived fixture at 394c | 8 source snapshots + fixture tmux capture |
| `make demo` visibly shows all panels | real tmux capture `docs/evidence/M3-screen.txt` |
| Hit-test rects registered during render | `every_control_registers_a_hit_rect`, `the_topmost_rectangle_wins` |
| Truncation by display width (unicode-width) | `src/text.rs` tests; `long_names_and_wide_characters...` |
| No colour-only state | selected toggles use `[...]`, selected tab `▸`, sort `▲`/`▼`, checkboxes `[x]/[ ]/[-]` |

`make check`: **107 tests**, 0 failed. `make e2e`: exit 0.

```text
test result: ok. 86 passed   (lib)
test result: ok.  6 passed   (tests/cli_dump.rs)
test result: ok.  4 passed   (tests/format.rs)
test result: ok.  4 passed   (tests/storage_isolation.rs)
test result: ok.  7 passed   (tests/ui.rs)
```

## 110×100 snapshot (mock, 394c, pasted for review)

This is `tests/snapshots/ui__mock_110x100.snap` (the chart history here is a deterministic daily
series built by the test harness; the real app uses stored snapshots).

```text
┌ Wealth ─────────────────────────────────────────┐┌ Breakdown ──────────────────────────────────────────────┐
│[Total]  Hourly    Lifetime   1D  [7D]  30D      ││[Divines]  Percentage                                    │
│56.4d  0.024d/h                                  ││17.1d         15.5d         8.1d          5.5d           │
│Synced 2 min ago                                 ││Currency      Fragments     Essences      Delirium Orbs  │
│57.5d│                                           ││                                                         │
│     │                                           ││                                                         │
│     │                                     ⢀⣀⠤⠔⠒⠉││                                                         │
│     │                               ⢀⣀⠤⠔⠒⠉⠁     ││5.3d          1.4d          1.4d          357c           │
│     │                         ⢀⣀⠤⠔⠒⠉⠁           ││Skill Gems    Scarabs       Maps          Tablets        │
│     │                 ⢀⣀⡠⠤⠔⠒⠊⠉⠁                 ││                                                         │
│     │           ⢀⣀⠤⠔⠒⠉⠁                         ││                                                         │
│     │     ⢀⣀⠤⠔⠒⠉⠁                               ││                                                         │
│     │⣀⠤⠔⠒⠉⠁                                     ││221c          217c          2.4c                         │
│     │                                           ││Divination C… Unique Armou… Unique Weapo…                │
│51.1d│                                           ││                                                         │
│     └───────────────────────────────────────────││                                                         │
│Jan 08                                     Jan 15││                                                         │
└─────────────────────────────────────────────────┘└─────────────────────────────────────────────────────────┘
▸All    dump     $$$     FRAGS     MAP     GEM     Uniq     DELI     ESS                                      
[Tabs]  Snapshots                                                                                             
[ / Search… ] [Filters]                                                             Synced 2 min ago  [⟳ Sync]
┌ Items 28 ──────────────────────────────────────────────────────────────────────────────────────────────────┐
│[x] Name                                                              Tab        Qty     Price     Total▼   │
│────────────────────────────────────────────────────────────────────────────────────────────────────────────│
│[x] Breach Splinter                                                   FRAGS        3,557      1.2c     10.4d│
│[x] Divine Orb                                                        $$$              7      394c        7d│
│[x] Simulacrum Splinter                                               FRAGS          230      7.6c      4.4d│
│[x] Perfect Essence of Flames                                         ESS              4      345c      3.5d│
│[x] Uncut Skill Gem (Level 19)                                        GEM              5      236c        3d│
│[x] Greater Essence of Haste                                          ESS             14       78c      2.8d│
│[x] Liquid Emotion (Guilt)                                            DELI            25       44c      2.8d│
│[x] Liquid Emotion (Ire)                                              DELI            69       16c      2.7d│
│[x] Artificer's Orb                                                   $$$            103      7.9c      2.1d│
│[x] Thunderstorm - 20/0                                               GEM              2      382c      1.9d│
│[x] Orb of Annulment                                                  $$$             15       49c      1.9d│
│[x] Essence of the Body                                               ESS             61       12c      1.8d│
│[x] Chaos Orb                                                         $$$            720        1c      1.8d│
│[x] Harvest Scarab of Doubling                                        FRAGS            4      142c      1.4d│
│[x] Waystone (Tier 15)                                                MAP             28       19c      1.4d│
│[x] Regal Orb                                                         $$$            308      1.5c      1.2d│
│[x] Exalted Orb                                                       $$$            833      0.6c      1.2d│
│[x] Prismatic Catalyst                                                dump             5       81c        1d│
│[x] Precursor Tablet (Irradiated)                                     MAP              3      119c      357c│
│[x] Expedition Logbook                                                FRAGS            4       60c      242c│
│[x] The Journalist                                                    dump             1      221c      221c│
│[x] Morior Invictus                                                   Uniq             1      201c      201c│
│[x] Rogue's Marker                                                    dump        27,544   0.0059c      163c│
│[x] Scroll of Wisdom                                                  dump           688      0.2c      140c│
│[x] Uncut Support Gem (Level 18)                                      GEM              4       35c      139c│
│[x] Chromatic Orb                                                     dump            19      4.2c       81c│
│[x] The Three Dragons                                                 Uniq             2      7.8c       16c│
│[x] Widowhail                                                         Uniq             4      0.6c      2.4c│
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
│                                                                                                            │
└────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
stash-tui · mock · poe2 · Forbidden Rites · db /tmp/stash-tui-evidence/mock.sqlite3 · q quit
```

### What I checked by eye (110×100)

- **No overlap**: the panels come from `Layout::vertical` / `Layout::horizontal`; the wealth and
  breakdown borders touch but never cross. Tabs, toolbar, table and status each get their own row
  band. The chart stays inside the wealth inner rect and its axis labels sit above the bottom border.
- **No truncation of controls**: `[Total]`, `[7D]`, `[Divines]`, `[Tabs]`, the search/filters/sync
  controls and the sort marker `Total▼` are all fully visible. `Lifetime`/`30D` are plain (not
  selected) but present.
- **Breakdown grid**: 4 columns × 3 rows, 11 categories. Cells have a one-column gap and are padded,
  so values/categories do not run together. Long category names end in `…`.
- **Table**: header and rows share the same column widths; checkbox column, Name, Tab, Qty, Price and
  Total line up. `Rogue's Marker` quantity `27,544` and the 1,356/48,213 style quantities are intact.
- **Long names** (`Uncut Skill Gem (Level 19)`) fit; longer ones are ellipsized, never wrapped.
- **Chart**: line, date labels and y-axis labels are inside the panel; the current value matches the
  last point.

### Other sizes and the fixture

- `ui__mock_53x116.snap` / `ui__fixture_53x116.snap`: wealth and breakdown stack vertically, the
  breakdown uses 3 columns, chips wrap to two rows, the table shrinks to Name/Tab/Qty/Price/Total with
  ellipses. The 27,544 quantity still fits.
- `ui__fixture_100x60.snap` / `ui__mock_100x60.snap`: 4-column breakdown, compact table.
- `ui__fixture_130x90.snap` / `ui__mock_130x90.snap`: wider name column, full 28/15 rows.
- `ui__too_small_60x20.snap`: centred `Terminal too small`, `minimum 50×30, current 60×20`, no hit
  rects registered.
- The screenshot fixture at 394c shows chips (`▸All dump $$$ FRAGS MAP DIVINATION GEM Uniq DELI ESS`)
  and chaos cells such as `212c`, `205c`, `100c`, `394c`, `0.2c`.

The user's terminal `53 x 116` is treated as **columns × rows** (the same convention as the SPEC's
110×100). If it was meant as rows × columns, say so and I will add/substitute a 116×53 snapshot.

## Real tmux captures

`make e2e` runs the binary directly in a detached tmux session with the status bar off, waits for the
UI, and captures the pane:

```text
e2e: tmux 110x100 capture ok (100 lines in docs/evidence/M3-tmux-mock-110x100.txt)
e2e: tmux 53x116 capture ok (116 lines in docs/evidence/M3-tmux-mock-53x116.txt)
e2e: tmux 110x100 capture ok (100 lines in docs/evidence/M3-tmux-fixture-110x100.txt)
```

`docs/evidence/M3-screen.txt` is a copy of the 110×100 mock capture (the SPEC's gate name). The
fixture capture shows the single-snapshot state (`n/a` for the chart and d/h) because a real
`--source poe1` run has no history yet; the insta fixture snapshot uses a synthetic history series so
the chart layout can be reviewed.

Captures are text only (`tmux capture-pane -p`); they prove layout and content, not colours. The UI
never relies on colour for state (see the markers above).

## Unicode width and long names

`src/text.rs` truncates by **display width** using `unicode-width`, not `char` count:

- `古古古古` (8 columns) at width 5 → `古古…`; at width 4 → `古…` (never a half cell).
- combining marks (`e` + U+0301) count as one column.
- width 0/1 do not panic.
- `long_names_and_wide_characters_are_truncated_by_display_width` renders a 16-CJK-character tab name
  at 53 columns, asserts an ellipsis appears and that no wide character sits in the last column.

## Hit registry (M4 wiring ready)

`src/hit.rs` stores `(Rect, Action)` and returns the topmost match. Render registers: chart mode and
range toggles, breakdown mode, view toggle, every tab chip (including `All`), sort headers, the
header checkbox, every row checkbox, search, filters, and Sync.
`every_control_registers_a_hit_rect` asserts the actions; `the_topmost_rectangle_wins` clicks the Sync
rect through the registry.

## Not done / not verified

- Interaction (clicks, keys, scrolling, search text, filters, tab selection) is M4; M3 only renders
  and registers rects.
- Colours are not verified by text captures; the tab colours are parsed from the fixture hex values.
- The fixture chart history in snapshots is synthetic; a real PoE 1 fixture run has one snapshot and
  shows `n/a`.

---

<a id="m4"></a>

# M4 evidence — interaction and review fixes

Date: 2026-11-04. Full test log: `docs/evidence/M4-check.txt`. Full e2e log:
`docs/evidence/M4-e2e.txt`.

## Gate check (SPEC §8, M4)

| Gate item | Proof |
|---|---|
| Hit-test registry drives mouse actions | `the_topmost_rectangle_wins`, `mouse_clicks_reach_every_control` |
| Mouse + keyboard for every control | `mouse_clicks_reach_every_control`, `keyboard_reaches_every_control`, `search_typing_and_escape_work`, `filter_keys_edit_min_category_and_tab`, `snapshot_rows_can_be_selected_with_keys` |
| Wheel scroll over the table | `wheel_scrolls_only_over_the_table`; e2e `M4-e2e-scroll.txt` |
| No-op click on empty space | `empty_space_clicks_are_no_ops`, `clicking_outside_the_filters_popup_closes_it` |
| e2e clicks 7D, a header, a tab chip, scrolls, captures each change | `M4-e2e-7d.txt`, `M4-e2e-sort.txt`, `M4-e2e-tab.txt`, `M4-e2e-scroll.txt` |

`make check`: **124 tests**, 0 failed. `make e2e`: exit 0, including real SGR mouse clicks in tmux.

```text
test result: ok. 97 passed   (lib: aggregate, app, input, store, providers, money, ui)
test result: ok.  6 passed   (tests/cli_dump.rs)
test result: ok.  4 passed   (tests/format.rs)
test result: ok.  4 passed   (tests/storage_isolation.rs)
test result: ok. 13 passed   (tests/ui.rs)
```

## The five review items

### 1. Breakdown: all categories up to 12, top 11 + Other above

- `<= 12` categories: every category gets a cell (including exactly 12).
- `> 12`: 11 cells + "Other".
- Tests: `breakdown_shows_all_categories_up_to_twelve` (11 and 12),
  `breakdown_merges_only_above_twelve_categories` (13), and
  `breakdown_cells_sum_to_the_wealth_total_within_tolerance` (1, 11, 12, 13 and 40 categories).

The sum test asserts **1e-9 chaos-equivalent tolerance** on the aggregate values. Display values
are rounded separately by `money`; the underlying cell values add up exactly to the visible total
(filters and checkbox exclusions included — see
`excluding_a_row_removes_it_from_the_total_and_breakdown`).

### 2. Short, distinguishable category labels

`aggregate::short_label` abbreviates before cell truncation:

| Category | Label |
|---|---|
| Divination Cards | `Div. Cards` |
| Divination Card | `Div. Card` |
| Unique Armour | `Uniq. Armour` |
| Unique Armours | `Uniq. Armours` |
| Unique Weapon | `Uniq. Weapon` |
| Unique Weapons | `Uniq. Weapons` |
| Allflame Embers | `Allflame` |
| Enshrouding Crystals | `Enshroud Cryst.` |

`unique_labels` disambiguates any remaining collisions with a numeric suffix. Tests:
`long_category_labels_stay_distinguishable` (12 categories, all labels unique, including the three
named examples) and `unknown_collisions_are_disambiguated` (`Foo`, `Foo #2`). The UI uses the label,
not the raw category, for the cell text.

### 3. Mock tabs are synthetic

Mock tabs are now `Misc Stash`, `Currency Stash`, `Fragment Stash`, `Map Stash`, `Gem Stash`,
`Unique Stash`, `Delirium Stash`, `Essence Stash`. Test:
`tab_names_are_synthetic_not_real_account_names` asserts none of `dump, $$$, FRAGS, MAP, GEM, Uniq,
DELI, ESS` appear. The screenshot fixture intentionally keeps the screenshot's tab names.

### 4. Sort ties break by name

`AppState::visible_items` applies the primary comparison, then `name` **ascending** regardless of the
primary direction. Test: `equal_sort_keys_break_ties_by_name_ascending` (three equal totals in
reverse insertion order; both sort directions produce Alpha, Beta, Zeta).

### 5. Non-default 110×100 snapshots

All six exist and are generated by `non_default_state_snapshots`:

| State | Snapshot file |
|---|---|
| Hourly chart | `tests/snapshots/ui__state_hourly_110x100.snap` |
| Percentage breakdown | `tests/snapshots/ui__state_percentage_110x100.snap` |
| Snapshots view | `tests/snapshots/ui__state_snapshots_110x100.snap` |
| Filters popup open | `tests/snapshots/ui__state_filters_110x100.snap` |
| Stale-data marker | `tests/snapshots/ui__state_stale_110x100.snap` |
| Error status + last good data | `tests/snapshots/ui__state_error_110x100.snap` |

The error snapshot contains `ERROR: Session expired — update WEALTHY_EXILE_COOKIE` in the status bar
while the wealth panel, breakdown and item table still show the last good data (asserted, not just
snapshotted).

## Interaction implemented

| Control | Mouse | Keyboard |
|---|---|---|
| Range Lifetime/1D/7D/30D | click toggles | `1`–`4` |
| Total/Hourly | click | `m` |
| Divines/Percentage | click | `b` |
| Tabs/Snapshots | click | `v` |
| Tab chips | click | `Tab`/`Shift+Tab` |
| Sort header | click (same column reverses) | `o` cycles column, `r` reverses |
| Row checkbox | click | `↑`/`↓` + `Space` |
| Header checkbox (all) | click | `a` |
| Sync | click | `s` (shows a placeholder message until M5) |
| Search | click + type | `/`, type, `Backspace`, `Enter`/`Esc` |
| Filters popup | click `[Filters]`, category/tab rows, `[Clear]`, `[Close]` | `f`; digits/`.` min, `c`/`t` cycle, `x` clear, `Esc` close |
| Table scroll | wheel over the table | `PageUp`/`PageDown`, `Home`/`End` |
| Snapshot row | click | `↑`/`↓` in the Snapshots view |

The filter popup's minimum is in **chaos-equivalent** units (label says so).
Selecting a tab recomputes the wealth total, breakdown and table; the d/h and chart use the
per-tab history loaded from `snapshot_tabs` (see `Store::tab_points`). Search/filter/checkbox
narrowing updates the current total and breakdown, and the d/h line gets a visible `filtered`
marker because history is not stored per arbitrary filter.

## Real tmux mouse e2e (verbatim)

`make e2e` starts the app at 110×100, sends SGR mouse events, and captures before/after:

```text
M4 capture: docs/evidence/M4-e2e-initial.txt
M4 capture: docs/evidence/M4-e2e-30d.txt
M4 click 30D: ok
M4 capture: docs/evidence/M4-e2e-7d.txt
M4 click 7D: ok
M4 capture: docs/evidence/M4-e2e-sort.txt
M4 header sort: ok (│[x]▸Chaos -> │[x]▸Artificer's)
M4 capture: docs/evidence/M4-e2e-tab.txt
M4 tab chip: ok (▸Gem Stash)
M4 capture: docs/evidence/M4-e2e-scroll.txt
M4 wheel scroll: ok (│[x]▸Artificer's -> │[x])
```

The tab capture shows the selection-aware panel: `5.5d  0.0019d/h  ·  tab Gem Stash`, a one-category
breakdown and only that tab's rows. The scroll capture (resized to 110×36 so the table overflows)
shows a different first row after two wheel events.

## Known limitations / deferred

- Snapshot drill-in: selecting a snapshot highlights it and shows a read-only status message, but the
  table still shows the current stash. Loading historical item rows into the view needs the
  background/store plumbing planned for M5/M6.
- `Sync` is a placeholder message in M4; M5 implements the background sync, throttle and errors.
- Colours are still not verified by text captures; all state markers are textual.
- Icons/glyphs remain M7.

## Not verified

- Real providers and error/fault states (M5/M6).
- Historical per-category history (not stored); only per-tab history exists.

---

<a id="m4-1"></a>

# M4.1 evidence — drill-in and review follow-ups

Date: 2026-11-04. Full test log: `docs/evidence/M4.1-check.txt`. Full e2e log:
`docs/evidence/M4.1-e2e.txt`.

`make check`: **142 tests**, 0 failed. `make e2e`: exit 0, including the new M4.1 captures.

```text
test result: ok. 110 passed   (lib)
test result: ok.   6 passed   (CLI/dump)
test result: ok.   4 passed   (golden formatting)
test result: ok.   1 passed   (performance, 5000 items)
test result: ok.   4 passed   (storage isolation)
test result: ok.  17 passed   (UI snapshots + input)
```

## A. Snapshot drill-in — **done**

Selecting a snapshot row loads that snapshot directly from SQLite
(`tui::load_pending_snapshot` → `Store::load_snapshot`), switches to the table and shows:

- a banner `VIEWING SNAPSHOT <UTC time> · read-only`;
- that snapshot's items, tabs, tab chips, wealth total and breakdown at the snapshot's own rate;
- `[Sync disabled]` in the toolbar (the Sync action is also guarded and reports "Sync is disabled
  while viewing a snapshot");
- chart and d/h show `n/a` (a single historical snapshot has no series);
- `[◀ Live]` in the toolbar plus `Esc` / `l` return to live data.

Tests:
`snapshot_view_uses_historical_items_and_disables_sync`,
`snapshot_view_renders_read_only_with_a_back_button`,
`selecting_a_snapshot_loads_it_directly_from_sqlite`.
Insta: `tests/snapshots/ui__state_snapshot_view_110x100.snap`.

Real tmux evidence (older snapshot, different total): `M4.1-e2e-snapshot-drill.before/after` and
`.diff`, `M4.1-e2e-snapshot-back.*`. The after capture contains
`VIEWING SNAPSHOT 2026-11-04 18:00 · read-only` and `[◀ Live]  [Sync disabled]`; the back capture has
no banner and `[⟳ Sync]` again.

## B. Real tmux before/after + diffs — **done**

`scripts/tmux_m4_1.py` drives the running app with real SGR mouse events and keystrokes, saving
before/after captures and unified diffs:

| Scenario | Files | Diff size |
|---|---|---|
| Checkbox toggle | `M4.1-e2e-checkbox.before/after.txt`, `.diff` | 44 lines |
| Search typing (`divine`) | `M4.1-e2e-search.*` | 89 lines |
| Filters open | `M4.1-e2e-filters-open.*` | 27 lines |
| Filters close | `M4.1-e2e-filters-close.*` | 27 lines |
| Snapshot drill-in | `M4.1-e2e-snapshot-drill.*` | 106 lines |
| Back to live | `M4.1-e2e-snapshot-back.*` | 100 lines |

The search after-capture shows `Items 1` and only `Divine Orb`; the checkbox diff changes the row
checkbox `[x]` to `[ ]` and the wealth/breakdown totals; the filter diffs show the popup appearing
and disappearing.

## C. Robustness items

| Item | Status | Test/evidence |
|---|---|---|
| Search focus captures `q`, `s`, digits (no shortcuts) | done | `search_focus_captures_q_s_and_digits_without_actions` |
| 0-based first cell / last cell / one outside | done | `first_and_last_cells_are_inside_and_one_past_is_outside`, `zero_based_boundaries_first_last_and_one_outside` |
| Right/middle click ignored | done | `right_and_middle_clicks_are_ignored` |
| Shrink clamps scroll + cursor | done | `shrink_while_scrolled_clamps_scroll_and_cursor`; the TUI resize handler calls `clamp_viewport(table_capacity(...))` |
| Filters modal is topmost | done | `a_modal_control_wins_over_the_full_screen_background` |
| Visible note that the chart ignores row exclusions | done | `chart_exclusion_note_and_single_synced_line`; text `chart: all rows (row exclusions ignored)` |
| `--mock-items 5000` measured | done | `five_thousand_items_sort_and_one_frame_render` |

Measured with `cargo test --test performance -- --nocapture` (debug build):

```text
5000 items: sort 2.317517ms, one 110x100 frame 15.190098ms
```

`--mock-items` accepts 1–100000, repeats the catalogue with unique `#N` names, and is mock-only.
The test asserts generous 2 s guards; the measured numbers are the point.

## D. Fixture review items

| Item | Status | Test / evidence |
|---|---|---|
| Totals 306c / 100c / 267c / 68c | done | `reviewed_totals_are_reproduced_exactly` |
| Full item names (no ellipses) | done | `fixture_names_are_complete_without_ellipses` (`Vivid Crystallised Lifeforce`, `Automation - 1/23 corrupted`) |
| Padded hit rects | done | checkbox width 5; `padded_checkbox_and_row_cursor_are_visible` |
| Visible non-colour row cursor | done | `▸` marker; same test |
| No duplicate "Synced … ago" | done | `chart_exclusion_note_and_single_synced_line` (`matches("Synced ").count() == 1`) |
| Labelled status bar | done | same test: `source=mock`, `game=poe2` |
| Packed 2-line breakdown cells | done | `breakdown_cells_pack_to_two_lines_when_there_is_room` |
| One-decimal tie rounding rule | done | `one_decimal_rounding_does_not_reorder_cells` — 1.24 and 1.21 both show `1.2d`; ordering uses exact values |
| Privacy: no real tab names in committed fixture | done | `committed_fixture_uses_synthetic_tab_names`; fixture tabs are `Currency Stash`, `Gem Stash`, … |

The real tab names remain only in the gitignored screenshot (`wealthyexile layout.png`); the
committed fixture and mock use synthetic names.

## Notes

- The drill-in is read-only for sync purposes; view filters/search/tab chips still work on the
  historical snapshot.
- Performance numbers are debug-build numbers; release is not claimed.
- No `/tmp/opencode/we-capture` access.

---

<a id="m5"></a>

# M5 evidence — sync, errors and data integrity

Date: 2026-11-04. Full test log: `docs/evidence/M5-check.txt`. Full e2e log:
`docs/evidence/M5-e2e.txt`.

`make check`: **170 tests**, 0 failed. `make e2e`: exit 0, including six real fault captures.

```text
test result: ok. 133 passed   (lib)
test result: ok.   6 passed   (CLI/dump)
test result: ok.   4 passed   (golden)
test result: ok.   2 passed   (performance)
test result: ok.   4 passed   (storage isolation)
test result: ok.  21 passed   (UI)
```

## Open item from M4.1: one-decimal tie rule — done

Test `money::tests::one_decimal_ties_round_half_away_from_zero`; run with
`cargo test --lib one_decimal_ties -- --nocapture`:

```text
4.25c  -> 4.3c
0.25d  -> 0.3d
-4.25c -> -4.3c
126.5c -> 127c
test result: ok. 1 passed; 0 failed; ...
```

`money.rs` documents the rule: one-decimal renderings round exact ties away from zero instead of
Rust's default ties-to-even. The same helper also handles whole-chaos rounding (`126.5c -> 127c`).

## Error surface — done

- `src/errors.rs` defines `SyncError` with `AuthExpired`, `RateLimited{retry_after}`, `Timeout`,
  `Server(status)`, `Malformed(reason)`, `Empty`, `PartialTabs{ok,failed}`, `Unavailable`,
  `ThrottledLocal{wait}`, plus `Suspicious`.
- `docs/ERRORS.md` maps every variant to one exact status-bar line and an action.
- `errors::tests::every_variant_has_a_documented_row` fails if a variant or its status text is
  missing from the document.
- `Malformed` details are stripped of control characters and capped at 80 chars
  (`malformed_details_are_single_line_and_capped`); no bodies/cookies are rendered or logged.
- **Auth expiry:** `auth_expired_covers_401_and_the_login_redirect` proves 401 **and**
  `3xx + Location: /login` map to `AuthExpired`. The redirect helper is
  `errors::redirect_to_login` and is marked **UNVERIFIED** in `docs/api-notes.md` §2.5 until a real
  expired-session response is captured. Changing the rule is a one-line edit.
- Named HTTP timeouts: `CONNECT_TIMEOUT = 10s`, `TOTAL_TIMEOUT = 30s`
  (`timeout_constants_are_named`).

## Data integrity — done

| Case | Behaviour | Test |
|---|---|---|
| Failure (auth/timeout/malformed/unavailable) | no snapshot written; last good data stays | `failed_and_empty_syncs_write_no_snapshot` |
| Empty | no snapshot written; typed `Empty` | same test + `every_fault_maps_to_its_typed_error` |
| Partial | failed tabs' items carried from the previous snapshot, tabs marked `stale`, snapshot `partial=true` | `partial_carry_forward_keeps_failed_tab_items_and_marks_them_stale`, `partial_sync_writes_once_and_does_not_dip_the_total` |
| Suspicious (zero or <10 % of previous) | no snapshot written; `Suspicious` status | `suspicious_drop_is_ten_percent_of_the_previous_total`, `a_suspicious_result_writes_nothing` |

The failure/empty test asserts **the points and the `1D` summary are byte-identical before and after**
(so d/h and the chart cannot move). The partial test asserts the new total does not dip.

The status line comes from the actual failed tabs: the mock capture shows
`7/8 tabs synced (Essence Stash stale)` (the example 11/12 is illustrative).

## Concurrency — done

- Second Sync while running: `a_second_sync_press_is_a_noop_and_throttle_shows_a_countdown`
  (message "A sync is already running", no second worker).
- Snapshot write is one transaction: `store::tests::snapshot_write_is_one_transaction` forces an
  insert failure with a SQLite trigger and asserts no snapshot row remains.
- Quit during a sync: `cancel_during_delay_writes_nothing_and_returns_promptly` cancels during the
  5 s delay, returns in <2 s and leaves the history untouched. The TUI also calls
  `SyncHandle::cancel_and_join` on quit.

## Responsiveness — done

- TUI uses `event::poll(100 ms)` and draws on every tick, so it redraws at ~10 Hz and processes input
  immediately; no busy loop.
- `--mock-sync-delay <secs>` (0–120) delays the mock worker in 50 ms cancellable steps.
- `input_is_processed_while_a_slow_sync_runs` starts a 3 s sync, changes the range, presses
  PageDown, resizes/clamps, and asserts both the state change and that it all happens in <1 s before
  cancelling.
- `syncing_state_has_a_spinner` checks the animated `|/-\` Sync label.

## Throttles — done

Constants: `READ_THROTTLE = 60s`, `REAL_SYNC_THROTTLE = 5 min`, `BACKOFF_BASE = 5s`,
`BACKOFF_MAX = 5 min`.

- `read_throttle_is_sixty_seconds` incl. `Next sync in 42s` via `next_read_in`.
- `real_post_throttle_is_five_minutes`.
- `rate_limit_honours_retry_after_and_server_backs_off`: 429 + `Retry-After` blocks exactly that
  long; 5xx backs off 5 s, 10 s, … capped; `AuthExpired` sets **no** retry.
- App test shows "Next sync in 60s" and refuses to start. A **failed** sync also counts as a read
  (`a_failed_sync_still_throttles_the_next_read`), so auth failures cannot trigger a retry storm.

## State preservation — done

`applying_a_success_preserves_selection_and_updates_history`: tab selection, search, sort,
name+tab exclusions and scroll survive a successful sync; scroll is clamped afterwards
(`state.clamp_viewport`). Exclusions are keyed by **(name, tab)**.

## Fault injection — done

`sync::tests::every_fault_maps_to_its_typed_error` covers auth, ratelimit, timeout, malformed,
empty and partial. Six insta snapshots exist:

`ui__fault_auth_110x100.snap`, `fault_ratelimit`, `fault_timeout`, `fault_malformed`, `fault_empty`,
`fault_partial`.

Real tmux captures (`make e2e`, each seeded with a good snapshot first):

```text
M5 fault auth: ok      -> docs/evidence/M5-fault-auth.txt
M5 fault ratelimit: ok -> docs/evidence/M5-fault-ratelimit.txt
M5 fault timeout: ok   -> docs/evidence/M5-fault-timeout.txt
M5 fault malformed: ok -> docs/evidence/M5-fault-malformed.txt
M5 fault empty: ok     -> docs/evidence/M5-fault-empty.txt
M5 fault partial: ok   -> docs/evidence/M5-fault-partial.txt
```

Each capture contains the readable error/message **and** `Divine Orb` from the last good snapshot.
Examples:

```text
ERROR: Session expired — update WEALTHY_EXILE_COOKIE · q quit
ERROR: Rate limited — retrying in 42s · q quit
7/8 tabs synced (Essence Stash stale) · q quit
```

## Stale + expiring messages — done

- `stale_marker_appears_after_one_hour`: 1 h + 1 ms shows `STALE >1h`; exactly 1 h does not.
- `status_messages_expire_after_the_named_ttl`: `STATUS_MESSAGE_TTL = 8s`.

## Performance with 5000 items

`cargo test --test performance -- --nocapture`:

```text
5000 items: sort 3.025716ms, one 110x100 frame 15.780152ms
5000 items, filters open + search: one 110x100 frame 10.634776ms
```

(Debug build; the tests also guard at 2 s each.)

## Not verified / deferred

- No real HTTP client yet (M6); 401/redirect classification is unit-tested, the `/login` rule is
  marked UNVERIFIED.
- Optional auto-sync timer (config, default off) is not implemented; Sync is manual only.
- Server-5xx injection is covered by the throttle unit test, not by a CLI fault kind.
- No `/tmp/opencode/we-capture` access.

---

<a id="m5-1"></a>

# M5.1 evidence — suspicious confirmations and credential retry

Date: 2026-11-04. Full log: `docs/evidence/M5.1-check.txt`. E2E log:
`docs/evidence/M5.1-e2e.txt`.

`make check`: **180 tests**, 0 failed. `make e2e`: exit 0.

## 1. Suspicious results no longer get stuck — done

- A suspicious result is returned as `SyncOutcome::Suspicious` and **held in memory** on
  `AppState::suspicious`; it is never written at detection time.
- The next sync can confirm it: `SUSPICIOUS_CONFIRM_TOLERANCE = 5 %`. If the new total is within 5 %
  of the held total it is written and the message is
  `Suspicious result confirmed by a second sync`.
- Manual acceptance: key `y` and toolbar button `[Accept suspicious]`; message
  `Suspicious result accepted manually`. The held result is written from SQLite only on that action.
- The status message explicitly says `Suspicious result held (...) — press y to accept`.

Tests:
- `suspicious_results_are_held_until_confirmed_or_accepted` (held → no write; outside tolerance
  still held; within tolerance writes exactly once and sets `suspicious_confirmed`).
- `a_suspicious_result_writes_nothing` (held variant, history unchanged).
- `a_suspicious_result_is_held_and_can_be_accepted` (AppState + key action).
- `suspicious_result_has_a_manual_accept_button` (render + click).
- `accepting_a_suspicious_result_writes_it_manually` (temp SQLite store, snapshot written, message).

## 2. Credentials re-read and AuthExpired retry — done

`src/credentials.rs`:
- Loads `WEALTHY_EXILE_COOKIE` (alias `WEALTHY_EXILE_TOKEN`) first, then the config file
  (`<config>/stash-tui/credentials`), **on every call** — not cached in `AppState`/`SyncConfig`.
- `run_sync` calls the loader at the start of every `--source live` sync.
- Config files must be `0600`; group/other-readable files are refused
  (`a_world_readable_file_is_refused`).
- `Secret` Debug/Display print `[redacted]` (`secret_debug_and_display_are_redacted`).
- No credential CLI flags (`credential_cli_flags_are_not_accepted`).
- Re-read test: rewrite the file between two loads, second load returns the new value
  (`credentials_are_re_read_on_every_call`); env and alias tests.

Auth retry: `apply_sync_failure` does **not** apply the 60 s read throttle for `AuthExpired`, so
fixing the cookie can be retried immediately:
`auth_expired_does_not_start_the_read_throttle` asserts the next Sync sets `pending_sync`.

The full "secret absent from logs/UI while a request fails" test belongs with the real HTTP client
(M6); the Secret wrapper and sanitized error text are already in place.

## M6 blocker — capture missing

The approved capture directory `/tmp/opencode/we-capture` **does not exist** on this machine (searched
`/tmp` and `/home/wps`). The message also contains unfilled placeholders:
`<NAME>`, `<ROUGHLY>`, `<PoE1 / PoE2 / both>`, `<HOW>`, `<YES/NO>`, `<WHAT YOU SAW>`.

Per the M6 rules, I did not guess Wealthy Exile response shapes or commit anything derived from a
capture. M6 is paused until the capture is restored/given and the placeholders are filled.

---

<a id="m6"></a>

# M6 evidence — real providers

Date: 2026-11-04. Full test log: `docs/evidence/M6-check.txt`. Full e2e log:
`docs/evidence/M6-e2e.txt`.

`make check`: **202 tests**, 0 failed, **1 ignored** (the real-capture replay, run manually below).
`make e2e`: exit 0.

```text
test result: ok. 162 passed   (lib)
test result: ok.   5 passed   (CLI)
test result: ok.   4 passed   (golden)
test result: ok.   3 passed   (performance)
test result: ok.   4 passed   (storage isolation)
test result: ok.  24 passed   (UI)
```

## Capture facts (read first)

Source: `/home/wps/Projects/wealthy/captures/` (raw captures are gitignored). Full table in
`docs/api-notes.md` §6.

- `GET /stash` authenticated: `200 text/html` (Next.js/Vercel) `[CAPTURE]`.
- Bad cookie: `307 location: /login` `[CAPTURE]`.
- 9 tabs, league **Allflame** (PoE1), colours/names/positions in the tabs JSON `[CAPTURE]`.
- 565 flight item rows (528 aggregated by tab+name); shape
  `{quantity,tabID,price:{icon,name,value,category,url}}`; prices in **chaos** `[CAPTURE]`.
- `lastSynced = 2026-11-04T22:09:17Z`; “Synced 6 minutes ago” `[CAPTURE]`.
- Parser replay on the real redacted page:
  `cargo test --lib real_capture_replay -- --ignored --nocapture` →
  `real capture: 528 items, 9 tabs` (ignored test, manual only).
- Sync POST response: **headers only**; body was not captured. Sync action id not in the HTML and
  the stash JS chunk was not captured. Cookie name/lifetime were not captured
  (`<NAME>`/`<ROUGHLY>` placeholders were not filled). All remain **UNVERIFIED**.

Synthetic derivatives committed: `tests/fixtures/wealthy/{stash,partial,login,empty}.html` and
`tests/fixtures/poeninja/*.json`. No raw capture, username, cookie or personal tab name is committed.

## Implemented

### Wealthy Exile client

- `reqwest` blocking with **rustls**, gzip/brotli/deflate, redirect policy **NONE**, named
  connect/total timeouts, 4 MB body cap, descriptive UA.
- Auth: HTTP 401, 3xx to a **same-host** `/login`, and a 200 page detected as a login page all map
  to `SessionExpired` (→ `AuthExpired`). The cookie is only sent to the configured base host; redirects
  are never followed.
- Parser: tabs JSON (with `$D` dates), flight payload item extraction, table/price units, `lastSynced`
  ISO parsing, tab totals/counts.
- Sync-action discovery scans the HTML and same-origin `/_next/static/chunks/*.js`. If no id is found
  (this capture), the provider is **read-only** with the warning
  `Read-only: sync action not discovered; refresh from the Wealthy Exile site`. The sync POST is
  implemented but only with `--allow-sync-post`; it is not exercised by this capture.
- PoE2: returns the typed
  `provider does not expose PoE2 stashes yet (captured account shows PoE1 league Allflame)`.
- Wiremock tests: `wiremock_good_page_parses`, `wiremock_401_is_auth_expired`,
  `wiremock_login_redirect_is_auth_expired`, `wiremock_200_login_page_is_auth_expired`,
  `wiremock_429_honours_retry_after`, `wiremock_500_is_server_error`,
  `wiremock_timeout_is_typed`, `wiremock_malformed_and_empty_pages`,
  `wiremock_partial_page_keeps_empty_tabs`, `wiremock_redirect_to_another_host_is_not_followed`.

### Credentials

- Env (`WEALTHY_EXILE_COOKIE`/`TOKEN`) or `<config>/stash-tui/credentials`, re-read on every sync;
  0600 required; `Secret` Debug/Display redact; no credential CLI flags.
- Tests: `credentials_are_re_read_on_every_call`, `a_world_readable_file_is_refused`,
  `secret_debug_and_display_are_redacted`, `env_wins_and_aliases_work`,
  `credential_cli_flags_are_not_accepted`, `secrets_never_reach_the_status_bar`.
- Log-file secret assertion is still pending a real failing request (no live cookie supplied).

### poe.ninja

- Real JSON endpoints (documented in `docs/api-notes.md`), PoE1 and PoE2 exchange + item overviews,
  5-minute disk cache with ETag/If-Modified-Since and conditional requests, UA
  `stash-tui/0.1 (local Path of Exile wealth viewer)`.
- PoE1 real run: `divine_rate=400.5c`, **12** poe.ninja matches / **3** fallback, `divine Δ +0.00 %`.
  Cache: 36 files under `~/.local/share/stash-tui/cache/poe-ninja/` (bodies + `.meta.json`).
- Q5/Q6: poe.ninja prices override matching items; the snapshot keeps the poe.ninja divine rate;
  counts and cross-check are in the status bar.
- Q8: single-listing prices >10× the category median are ignored (`single_listing_outliers_are_rejected`).
- Q9: exact name first, then base name before ` - L/Q` (`poe_ninja_prices_override...`); variant
  selection by listing count is still simplified.
- Q10: `lastSynced` parsed (`iso8601_parsing`).
- Q13: provider uses the requested league or the first league from `/economy/leagues`.

### Live safety

- First live run is GET-only; `--allow-sync-post` is an explicit flag. With this capture the action is
  undiscoverable, so the provider stays read-only with a clear warning.
- A missing cookie gives `Session expired — update WEALTHY_EXILE_COOKIE` and creates no DB file.
- PoE2 gives the typed unavailable error and creates no DB file.

### Real PoE1 evidence

`M6-poe1-dump.txt`:

```text
source=poe1  game=poe1  league=Allflame  divine_rate=400.5c  items=15
total: 15.2d (6079c)
```

`M6-poe1-tmux.txt` status line:

```text
stash-tui · source=poe1 · game=poe1 · league=Allflame · prices 12/3 · divine Δ+0.00% · db ...
```

`M6-poe1-cache.txt` lists the 36 cache files. `M6-live-errors.txt`:

```text
error: wealthy-exile is unavailable: provider does not expose PoE2 stashes yet ...
error: Session expired — update WEALTHY_EXILE_COOKIE
```

### Performance (debug build)

`M6-performance.txt`:

```text
5000 items: sort 2.035616ms, one 110x100 frame 15.981962ms
5000 items, filters open + search: one 110x100 frame 10.151997ms
3000 items: parse 29.532339ms, snapshot write 10.676428ms, one 110x100 frame 8.239859ms
```

## Still UNVERIFIED / blocked

- Authenticated live read with a real cookie; no cookie was supplied.
- Cookie name and lifetime (placeholders unfilled).
- Sync action discovery / sync POST body and success parsing (chunk/body not captured); read-only
  fallback is active and tested at the parser/wiremock level.
- Whether Wealthy Exile exposes PoE2 stashes or how the account switches games.
- ETag conditional-request integration against wiremock — **closed in M6.1** (304 test).
- Log-file secret test on a real failing request — **closed in M6.1** (wiremock 500 + file log + UI).

No raw capture or personal data is committed; `/captures/` is gitignored.

---

<a id="m6-1"></a>

# M6.1 evidence — cookie header file, `auth check`, snapshot semantics

Date: 2026-11-05. **Post-M6.1 update:** the user's first read-only live run returned
`OK lastSynced=2026-11-04T22:17:34Z tabs=9 items=528`; see `M7.md`. The statements below describe
the state during M6.1. Full gate logs: `docs/evidence/M6.1-check.txt`,
`docs/evidence/M6.1-e2e.txt`. Focused test logs: `M6.1-credentials.txt`,
`M6.1-auth-check.txt`, `M6.1-snapshots.txt`, `M6.1-gates.txt`,
`M6.1-auth-no-credential.txt`, `M6.1-live-no-cookie.txt`,
`M6.1-identifiers.txt`.

## Gate

`make check` → **222 passed, 0 failed, 1 ignored** (the ignored test is the manual
real-capture replay). `make e2e` → exit 0.

```text
test result: ok. 178 passed; 0 failed; 1 ignored   (lib)
test result: ok.   6 passed; 0 failed             (CLI)
test result: ok.   4 passed; 0 failed             (golden)
test result: ok.   3 passed; 0 failed             (performance)
test result: ok.   1 passed; 0 failed             (secret leak)
test result: ok.   4 passed; 0 failed             (storage isolation)
test result: ok.  26 passed; 0 failed             (UI)
```

## 1. Credential file

`src/credentials.rs` now reads, in order:

1. `WEALTHY_EXILE_COOKIE_HEADER` — complete header.
2. `WEALTHY_EXILE_COOKIE` — complete header when it contains `;` or starts with
   `Cookie:`, otherwise a bare value.
3. `WEALTHY_EXILE_TOKEN` — bare value.
4. `<config>/stash-tui/wealthy-exile.cookie` — complete header, mode `0600`.
5. `<config>/stash-tui/credentials` — legacy `COOKIE=value` file.

A missing file falls through. An existing file that is world/group readable,
empty, multi-line, or has no `=` is a typed error; it never silently falls back.
A header is sent verbatim as `Cookie:` and never gets a `name=` prefix. The
provider only sends it to its configured base; redirects are policy `NONE`.

Tests (fake values only, `M6.1-credentials.txt`):

```text
test credentials::tests::the_cookie_header_file_is_read_verbatim_and_wins_over_legacy ... ok
test credentials::tests::env_wins_over_the_cookie_file ... ok
test credentials::tests::env_cookie_aliases_and_forms_work ... ok
test credentials::tests::a_malformed_header_file_is_refused ... ok
test credentials::tests::a_world_readable_file_is_refused ... ok
test credentials::tests::credentials_are_re_read_on_every_call ... ok
test result: ok. 9 passed; 0 failed
```

The cookie file's contents were never printed, logged or copied by the agent.
All credential tests use `tempfile` directories with synthetic values such as
`alpha=one; beta=two`. The CLI and isolation tests now set `XDG_CONFIG_HOME` and
`HOME` to a temp directory and remove the cookie environment variables, so
`make check` cannot open the real file.

One caveat for full disclosure: before that isolation fix, one CLI test
(`--source live` with the default PoE2 game) could load the real file into
memory; it stopped at the PoE2 check before building a request, so no cookie was
sent and nothing was printed. The test is isolated now, and this was not
repeated.

## 2. `stash-tui auth check`

One `GET /stash` through the real client (redirect NONE), then one line. No
database path is computed, no sync POST, no JS asset discovery. The wiremock
helper mounts the route with `.expect(1)` and calls `server.verify()`, so the
"exactly one GET" property is asserted (`M6.1-auth-check.txt`):

```text
test auth::tests::ok_reports_last_sync_tabs_and_items ... ok
test auth::tests::auth_and_login_pages_are_expired ... ok
test auth::tests::other_failures_are_unexpected_without_secrets ... ok
test auth::tests::missing_credentials_are_reported_without_a_request ... ok
test result: ok. 5 passed; 0 failed
```

Manual no-credential run (isolated `XDG_CONFIG_HOME`/`HOME`, no cookie env;
`M6.1-auth-no-credential.txt`):

```text
$ ... ./target/debug/stash-tui --db /tmp/opencode/m61/must-not-exist.sqlite3 auth check
exit=1
stdout:
NO_CREDENTIAL
stderr:
no DB written
```

Output forms:

- `OK lastSynced=2026-11-04T22:09:17Z tabs=9 items=528` (fixture run in the test)
- `EXPIRED`
- `NO_CREDENTIAL`
- `UNEXPECTED status=500`, `UNEXPECTED timeout`, `UNEXPECTED malformed`,
  `UNEXPECTED empty`, `UNEXPECTED unavailable`, `UNEXPECTED credential_file`

No path, cookie name or cookie value is printed. `NO_CREDENTIAL`/`EXPIRED`/
`UNEXPECTED` exit non-zero; `OK` exits zero.

## 3. Snapshot semantics

- For the live provider, `taken_at` is Wealthy Exile's `lastSynced`; mock/`poe1`
  keep the read time (`wealthy_observations_use_last_synced_while_mock_uses_now`).
- A live read whose `lastSynced` is not newer than the latest stored snapshot
  writes **no** row. The UI message is
  `no new data from Wealthy Exile since YYYY-MM-DD HH:MM`.
- The UI shows `Wealthy Exile synced X ago · read Y ago` and, for live,
  `Sync re-reads Wealthy Exile's last sync`. Pressing Sync says
  `Re-reading Wealthy Exile's last sync…`.

FakeClock timeline (`M6.1-snapshots.txt`): two stored snapshots two hours and one
hour before `NOW`; a duplicate read one hour later returns `AlreadyCurrent`, the
store still has two points, and the 7-day `divines_per_hour` is exactly equal
before and after.

```text
test sync::tests::duplicate_live_observations_do_not_change_divines_per_hour ... ok
test sync::tests::wealthy_observations_use_last_synced_while_mock_uses_now ... ok
test app::tests::no_new_data_reports_the_last_sync_time_without_changing_totals ... ok
test live_state_shows_both_clocks_and_the_re_read_hint ... ok
```

`--dump` uses the same rule for live: it writes only when `lastSynced` is newer
and prints `note: no new data from Wealthy Exile since ...` otherwise. Its
`snapshot: ... taken_at=` line now prints the snapshot observation time, not the
read time.

## 4. Closed gates

### Secret leak on a real failing request (wiremock)

`tests/secret_leak.rs` sends a request with the synthetic header
`session=super-secret; other=hidden` to a wiremock server returning HTTP 500.
It installs a real file subscriber, flushes the log, and asserts:

- the log contains the `wealthy-exile` error line;
- the log contains neither `super-secret`, `hidden`, nor `cookie=`;
- the rendered UI status line contains `server error` and neither secret.

```text
test a_failing_request_keeps_the_cookie_out_of_the_log_and_the_ui ... ok
test provider_failures_never_reach_the_status_bar_with_a_secret ... ok
```

### poe.ninja 304

Wiremock is mounted with a matcher requiring `If-None-Match: "v1"`; a request
without the header would 404. The server returns 304 and the cached JSON body is
reused; the cache metadata timestamp is refreshed.

```text
test providers::poeninja::tests::a_304_reuses_the_cached_body_and_sends_if_none_match ... ok
```

### Identifier scan of committed fixtures/snapshots

`M6.1-identifiers.txt` scanned **186** text files under `tests/fixtures`,
`tests/snapshots`, `src`, `docs`, `scripts`, `tests` for:

- account discriminators (a name followed by a four-digit discriminator),
- email addresses,
- the capture's image-host domain (`ufs[.]sh`) avatar URLs,
- poecdn avatar URLs,
- long `cookie=...`/`session=...`/`token=...` values.

```text
scanned_files=186
TOTAL_MATCHES=0
```

The 30 committed fixture/snapshot files are included in that count. No match
means no account name, email, avatar URL or cookie value is committed. (Item
icon URLs in the capture are public poecdn asset URLs, not account identifiers.)

## 5. Has the app ever made an authenticated live read?

**During M6.1: no. After M6.1: yes — the user ran it.** This section describes the M6.1 state.
The live runs in this session were:

- `--source live --game poe2 --dump` → typed "provider does not expose PoE2
  stashes" before any credential/cookie use;
- `--source live --game poe1 --dump` with **no** cookie → `Session expired` and
  no database (re-checked in `M6.1-live-no-cookie.txt`).

The M6 capture was produced by the user's browser/script, not by this app.
`auth check` was not run against `wealthyexile.com` in this session, and no
provider test sends the real cookie. Every provider test uses wiremock or an
injected fake cookie. (See the caveat in §1: one pre-isolation CLI test loaded
the real file but stopped before any HTTP request.)

## 6. First read-only live run (for the user)

Build once:

```bash
cd /home/wps/Projects/wealthy
cargo build --release
```

Check that the saved header is accepted (**one GET, no database**):

```bash
./target/release/stash-tui auth check
```

Expected one line: `OK lastSynced=... tabs=9 items=...` or `EXPIRED`/
`NO_CREDENTIAL`/`UNEXPECTED ...`.

Read-only dump (**one GET /stash + poe.ninja price requests; no POST**):

```bash
./target/release/stash-tui --source live --game poe1 \
  --db /tmp/stash-tui-live-read.sqlite3 --dump
```

Read-only TUI (same DB; press `s` to re-read; it never POSTs without
`--allow-sync-post`, which must be omitted):

```bash
./target/release/stash-tui --source live --game poe1 \
  --db /tmp/stash-tui-live-read.sqlite3
```

The default PoE1 league is `Allflame`; pass `--league <id>` only if the site
shows a different current league. The first run may take several seconds while
poe.ninja fills its 5-minute cache.

Paste back (none of these contain the cookie):

1. the exact `auth check` line;
2. the dump header (`source=... league=... divine_rate=... items=...`),
   `snapshot: ...`, `total: ...`, and the four range lines;
3. the TUI status line and the `Wealth` panel's first four lines;
4. any `error:` line verbatim.

## Still unverified

- The authenticated read now works (user's `OK ... tabs=9 items=528`), but a complete dump/range
  transcript was lost to a shell `grep` error.
- The sync action/POST body is still unavailable; the app remains read-only and
  says so.
- Cookie lifetime and account/game switching were not captured.
- ETag 304 is now tested against wiremock, but not against the live poe.ninja
  cache (the real cache exists and was listed in M6).

---

<a id="m7"></a>

# M7 evidence and final report

Date: 2026-11-05. Gate logs: `M7-check.txt`, `M7-e2e.txt`; clean-clone transcript:
`M7-clean-clone.txt`. Icon measurements: `M7-icons-perf.txt`. Retention: `M7-db-compact.txt`.
README quick-start: `M7-readme-quickstart.txt`.

## Gate

- `make check`: **239 passed, 0 failed, 3 ignored** (the ignored real-capture replay).
- `make e2e`: exit 0.
- The guard test also fails on purpose when run without the temp HOME/XDG that `make check` sets:
  `M7-guard.txt`.

## Housekeeping

1. **Auto-sync removed.** `docs/SPEC.md` and `AGENTS.md` now say sync is manual only, with no config
   option. The code never had an auto-sync flag. `docs/api-notes.md`, `docs/OPEN_QUESTIONS.md` and
   `README.md` agree.
2. **Test isolation.** `make check`/`make test` set `XDG_CONFIG_HOME` and `HOME` to fresh temp dirs.
   `tests/isolation_guard.rs` fails if a test process resolves the config directory outside the temp
   dir. All CLI/PTY/tmux scripts also set temp HOME/XDG and pass `--no-icons`.
3. **League from the stash.** `StashData.league` is parsed from the Wealthy Exile tabs. Precedence:
   `--league` > stash-reported league > game default. Prices use the effective league (the poe.ninja
   provider now honours `LoadRequest.league`), snapshots are keyed by it, and the status bar/dump
   header show it. `tests/fixtures/wealthy/league-mismatch.html` reports `TestLeague` while
   poe.ninja's leagues endpoint would return `Allflame` first; tests:
   `the_stash_league_is_read_from_the_tabs_not_assumed`,
   `the_stash_league_wins_unless_the_cli_overrides_it`,
   `a_request_league_overrides_the_first_ninja_league_without_fetching` (the last asserts **zero**
   league-list requests). `M7-league.txt`.

## A. Icons

Implemented in `src/icons.rs`, wired through `ui::render` and `tui::run`.

- Protocol detection happens once in `main`, **before** `terminal::Session::init` (alternate screen).
  It queries only when the environment advertises a graphics terminal (`KITTY_WINDOW_ID`, a Kitty/
  WezTerm/Ghostty/Sixel `TERM`, or `TERM_PROGRAM`); tmux, plain PTYs, Halfblocks and `--no-icons` use
  the coloured-glyph layout. This is also why the tmux/PTY E2E runs pass `--no-icons`.
- One 2-cell-wide icon per row. Only rows currently on screen are requested. Four worker threads
  fetch/decode/resize/encode with a `Picker` clone; the UI thread only stores and renders finished
  `Protocol`s.
- Safety: `https` only, `web.poecdn.com` allowlist (565/565 icon URLs in the capture), redirects
  `NONE`, 2 MiB cap, 3 s connect / 8 s total timeouts, descriptive UA, **no cookie or
  Authorization header**. Original bytes are cached under
  `~/.local/share/stash-tui/cache/icons/<two-64-bit-url-hash>.img`.
- 8-job in-flight cap on top of the 4-worker pool. Failures fall back to the glyph for that row and
  never block the UI.
- `begin_frame` clears the previous frame's image rects, so scrolling, resizing, switching to
  Snapshots and opening Filters/status overlays leave no Kitty placeholders. Images are not drawn
  under Filters or an error status; the UI tests assert `drawn_rects().is_empty()` in both cases.
- Icon tests: `icons::tests::{only_https_allowlisted_hosts_are_accepted,
  the_pool_is_four_workers_and_rejects_disallowed_urls_without_fetching,
  fetching_caches_bytes_and_sends_no_credentials, cache_keys_are_stable_and_distinct}`;
  `tests/ui.rs::{the_icon_column_falls_back_to_coloured_glyphs,
  images_are_not_drawn_under_the_filters_popup}`.

**Frame time** (`M7-icons-perf.txt`, debug build, 110×100, 80 rows):

```text
icons 80 rows: cold glyph frame avg 5.8 ms max 6.8 ms; warm image frame avg 5.5 ms max 5.5 ms
```

Both are below the 50 ms budget. "Cold" = no protocol ready (glyph fallback); "warm" = all 80
protocols ready. Loading/encoding is off the UI thread, so the warm frame does not do image work.

**Manual Kitty checklist** (also in the README):

1. Run `./target/release/stash-tui --source live --game poe1` in Kitty.
2. Confirm actual item images in the 2-cell column, not `◆`.
3. Wheel-scroll: icons move with rows, no stale images.
4. `v` to Snapshots and back: the table redraws cleanly.
5. `f` Filters: no image over the popup; close it and icons return.
6. Resize: no ghosts.
7. `--no-icons` returns the text layout.
8. Hold **Shift** and drag to select text despite mouse capture.

I cannot see the terminal from this agent session, so the by-eye Kitty check remains for the user.

## B. Retention (`stash-tui db compact`)

Dry-run by default; `--apply` backs up the DB, deletes old item detail in one transaction, then
VACUUMs (with WAL checkpoints so the main file really shrinks). Policy: all detail for 7 days,
latest-per-hour detail for 7–30 days, latest-per-day detail beyond, first and last detail always
kept. Snapshot headers, `snapshots.total_chaos` and `snapshot_tabs.total_chaos` are never removed.

90-day demo database (`M7-db-compact.txt`):

```text
size_before_bytes: 12496896
snapshots: 4321
detail: keep 951 snapshots, drop 3370 snapshots (94360 item rows)
...
deleted_item_rows: 94360
size_after_bytes: 5001216
```

Tests (`compact::tests`, `tests/db_compact.rs`): the 90-day plan keeps the first/last detail, drops
old item rows, leaves every snapshot header and every per-tab total, and asserts the
Lifetime/30D/7D/1D `RangeSummary` values are exactly unchanged before/after. The CLI test proves the
dry run does not modify rows, `--apply` creates exactly one backup, and a second run is a clean
“nothing to compact”/no-op.

## C. README

`README.md` covers install/build, saving the cookie, env/precedence, every flag, the full key and
mouse map, Kitty notes (Shift+drag), tests, mock/poe1/live, manual Sync semantics, troubleshooting,
and the 11 December PoE2 checklist. The quick-start command was run literally in tmux
(`M7-readme-quickstart.txt`).

## Clean-clone gate

A fresh clone of the committed repository was built and tested from scratch:

```text
$ git clone /home/wps/Projects/wealthy /tmp/opencode/clean-clone
$ make check
... 239 passed, 3 ignored; check_exit=0
$ make e2e
... e2e_exit=0
```

Full transcript: `M7-clean-clone.txt`; the final M7.1 code was re-cloned and passed
`M7.1-clean-clone.txt` (239 passed, 3 ignored).

## User live run (post-M6.1)

The user's first read-only live run returned:

```text
OK lastSynced=2026-11-04T22:17:34Z tabs=9 items=528
```

The following item rows were visible (Divine Orb 8 @ 401c, Chaos Orb 617, Thunderstorm, etc.).
The requested dump/range lines were lost to a shell `grep` error, so the full aggregate transcript
is still missing. No cookie was pasted or committed.

## D. Final report

`docs/EVIDENCE.md` has rows for **A1–A14**. A14 is now **pass**: 239 tests and e2e green from a clean
clone (`M7-clean-clone.txt`).

### Unverified / blocked

- **Manual Kitty by-eye check**: the implementation and fallback are tested, but this agent cannot
  see the terminal. The checklist above is the remaining verification.
- **Full authenticated live dump**: after M6.1 the user ran the first read-only live check:
  `OK lastSynced=2026-11-04T22:17:34Z tabs=9 items=528`, followed by item rows. That closes the
  authenticated-read question. The user's `grep` pattern then failed (`grep config error: unknown
  encoding`), so the full dump/ranges are not captured. A complete `--dump` transcript remains
  desirable, but no cookie was shared and the live read itself succeeded.
- **Real sync POST / action id**: still unavailable; read-only remains the default.
- **PoE2 on Wealthy Exile**: no PoE2 stash has been observed; the provider returns the typed
  “does not expose PoE2 stashes” error until a real PoE2 account/page is available.
- **Cookie lifetime / account switching**: not captured.
- **Icon cache pruning**: the URL-hash cache grows until manually removed; not requested.
- No account identifiers, emails, avatar URLs or cookie values were found in a 205-file scan
  (`M7-identifiers.txt`, 0 matches).

### Switching from `--source poe1` to `--source live` (PoE2, 11 December)

1. `git pull && cargo build --release && make check` (or at least `cargo build --release`).
2. Log in at `https://wealthyexile.com/stash` and save a fresh cookie:
   `python3 scripts/we_cookie.py --write` (Firefox) or `--paste`.
3. `./target/release/stash-tui auth check` → expect `OK lastSynced=... tabs=... items=...`.
   If `EXPIRED`, re-save the cookie.
4. Note the PoE2 league ids shown by Wealthy Exile / poe.ninja.
5. Read-only PoE2:
   `./target/release/stash-tui --source live --game poe2 --league <id> --db /tmp/stash-tui-poe2.sqlite3 --dump`.
   Omit `--league` to use the league the stash page reports.
6. If it fails, send the `auth check` line, the dump header/error, the league ids, and whether the
   PoE2 stash page loads in a browser. Never send the cookie.
7. Leave `--allow-sync-post` off until a real successful read and the action id are verified.

---

<a id="m7-1"></a>

# M7.1 evidence — poe.ninja API update

Date: 2026-11-05. Official source: <https://poe.ninja/docs/api> (read this session).
Gate logs: `M7.1-check.txt`, `M7.1-e2e.txt`, `M7.1-live-smoke.txt`. Live market output:
`M7.1-live-market.txt`.

## Gate

```text
make check  -> 239 passed, 0 failed, 3 ignored
make e2e    -> exit 0
make live-smoke -> 3 passed (real capture replay + real PoE1/PoE2 market)
```

The same gate was run from a fresh clone of the final commit:
`git clone … /tmp/opencode/clean-clone-m71 && make check && make e2e` -> both exit 0.
Full transcript: `M7.1-clean-clone.txt`.

## What the docs changed

The supported public surface is the economy endpoints only. Implemented/updated:

| Endpoint | Games | Notes |
|---|---|---|
| `/{game}/api/economy/leagues` | 1 + 2 | fallback only when `--league` is absent |
| `/{game}/api/economy/exchange/current/overview` | 1 + 2 | divine rate + currency exchange values |
| `/{game}/api/economy/stash/current/item/overview` | 1 + 2 | item values |
| `/poe1/api/economy/stash/current/currency/overview` | **PoE 1 only** | currency/fragment fallback |

The docs explicitly say the stash-currency endpoint is PoE 1 only; PoE 2 currency is served by the
exchange overview. We did **not** invent a PoE 2 stash-currency endpoint.

## Category lists

The provider now requests the full documented lists:

- **PoE 1 exchange (18):** Currency, Fragment, Runegraft, AllflameEmber, Tattoo, Omen, DjinnCoin,
  Ducat, EnshroudingCrystal, DivinationCard, Artifact, Oil, DeliriumOrb, Scarab, Astrolabe, Fossil,
  Resonator, Essence.
- **PoE 1 items (28):** Wombgift, Corpse, Incubator, UniqueWeapon, UniqueArmour, UniqueAccessory,
  UniqueFlask, UniqueJewel, ForbiddenJewel, ShrineBelt, UniqueTincture, UniqueRelic, SkillGem,
  ImbuedGem, ClusterJewel, Map, BlightedMap, BlightRavagedMap, UniqueMap, ValdoMap, Invitation,
  Memory, IncursionTemple, ScryingOrb, BaseType, Flask, Beast, Vial.
- **PoE 2 exchange (14):** Currency, Fragments, Abyss, UncutGems, LineageSupportGems, Essences,
  SoulCores, Idols, Runes, Ritual, Expedition, Delirium, Breach, Verisium.
- **PoE 2 items (9):** UniqueWeapons, UniqueArmours, UniqueAccessories, UniqueFlasks, UniqueCharms,
  UniqueJewels, UniqueSanctumRelics, UniqueTablets, PrecursorTablets.

A wiremock test drives the full `load_prices` flow for both games and asserts that `Runegraft`,
`Wombgift`, `Abyss` and `UniqueWeapons` are requested; the PoE 1 run makes exactly two
stash-currency requests; the PoE 2 run makes zero. (`documented_categories_and_poe1_stash_currency_are_used`.)

## Why the stash-currency endpoint is a fallback, not an override

Live same-minute values (2026-11-05, Allflame):

| Source | Divine Orb in chaos |
|---|---|
| Exchange overview | **411.2c** |
| Stash currency `chaosEquivalent` | **321.5c** |
| Stash currency `receive.value` | 388.0c |

If the app set the Divine Orb item to 321.5c while converting all chaos to divines at the exchange
411.2c, one Divine Orb would display as **0.78d** and every wealth total would be understated. The
provider therefore:

1. keeps the exchange overview for `chaos_per_divine` and for names it contains;
2. uses the PoE 1 stash-currency overview only to fill currency/fragment names missing from the
   exchange;
3. uses PoE 1 item `chaosValue`, then `divineValue × chaos_per_divine`;
4. uses PoE 2 item `primaryValue × chaos_per_divine` only when `core.primary == "divine"`; a
   chaos-primary response is used unchanged.

This is a deliberate methodology choice. If you prefer the stash-currency values, the app would need
to use the stash-implied divine rate too (otherwise Divine Orbs display wrong); say the word and I
will make that a switch rather than an implicit change.

## Live market smoke

Fresh temp cache, real network, no credentials (`M7.1-live-market.txt`):

```text
real poe1: chaos_per_divine=411.2 names=4910 in 2.58s
real poe2: chaos_per_divine=9.32  names=1072 in 1.28s
```

Both runs use the documented UA and 5-minute ETag cache. The PoE1 run fetches 18 exchange + 28 item
+ 2 stash-currency categories; PoE2 fetches 14 exchange + 9 item categories.

## User live data

`/tmp/stash-tui-live-read.sqlite3` (user-supplied, not committed):

```text
league=Allflame, snapshots=1, snapshot_items=528, distinct_names=524, tabs=8, total=9042.9c
```

Your Kitty screenshot confirmation: item icons are visible and look correct. That closes the manual
Kitty by-eye item; the remaining checklist items (scroll ghosts, popup hiding, resize, Shift+drag)
are still worth a quick check.

## Snapshot/pricing semantics

A manual Sync still re-reads Wealthy Exile's `lastSynced` and fetches fresh poe.ninja prices. If
`lastSynced` is unchanged, the M6.1 rule writes no new history row; the current view does update
with the fresh in-memory prices. Historical snapshots keep the prices they were recorded with. This
keeps divines/hour stable and avoids duplicate stash points.

## Unverified / watch

- poe.ninja has no versioning/SLA; category or shape changes can still break a sync. The provider
  fails typed and keeps the last good snapshot.
- The full live dump/ranges from the user's first run were lost to a shell `grep` error; the auth
  check and item rows succeeded.
- The docs recommend proxying through a backend; this is a single-user local app with a 5-minute
  cache and no bulk polling, so it calls poe.ninja directly.

---

<a id="m7-2"></a>

# M7.2 evidence — session/login prompt

Date: 2026-11-05. Gate logs: `M7.2-check.txt`, `M7.2-e2e.txt`. Prompt/helper transcript:
`M7.2-prompt.txt`; CLI: `M7.2-auth-login.txt`.

## What changed

- On `AuthExpired` (HTTP 401, `/login` redirect, or a missing/expired cookie), the app now opens a
  **Wealthy Exile login** modal automatically and changes the status text to
  `Session expired — press L for login help`.
- `L` reopens the modal on demand (live source). The modal offers:
  - `[o] Open site` — opens `https://wealthyexile.com/stash` with `xdg-open`/`open`/`start`;
  - `[c] Save Firefox` — suspends the TUI, runs `python3 scripts/we_cookie.py --write`, resumes;
  - `[v] Paste cookie` — suspends the TUI, runs `python3 scripts/we_cookie.py --paste` (hidden
    `getpass` input), resumes;
  - `[r] Retry sync` — closes the prompt and syncs; auth failures are not throttled;
  - `[Esc] Close`.
- After a successful helper run the app closes the prompt and retries the sync automatically.
  Credentials are re-read from disk on every sync (M5.1), so no restart is needed.
- New CLI: `stash-tui auth login` opens the site and prints the helper commands.
  `scripts/we_cookie.py` is located from the current directory, the executable directory, or the
  Cargo manifest path; `STASH_TUI_COOKIE_HELPER` can override it for tests.

The TUI is suspended with mouse capture off and normal cooked mode restored, so the helper's hidden
paste prompt works. On exit the app re-enters the alternate screen, enables mouse capture, clears
the screen and redraws. The helper output is visible while the TUI is suspended.

## Evidence

Auto-open is covered by `auth_failure_opens_the_login_prompt_and_retry_requests_a_sync`; the key
map by `the_login_prompt_keys_work`; the layout and hit rectangles by
`the_login_prompt_renders_and_is_clickable`. Icons are disabled under the modal
(`images_are_not_drawn_under_the_filters_popup` also covers the session prompt).

Manual resume test with a **fake** helper (`M7.2-prompt.txt`), so no real cookie was read or
written:

```text
$ tmux: ./target/debug/stash-tui --source live --game poe2 --no-icons --db /tmp/.../live.db
(press L -> login prompt)
┌ Wealthy Exile login ─────────────────────────────────────────────────────┐
│ Update the Wealthy Exile session cookie.                                 │
│ Log in at https://wealthyexile.com/stash                                 │
│ Save the new cookie (re-read on retry):                                  │
│   python3 scripts/we_cookie.py --write   # Firefox                       │
│   python3 scripts/we_cookie.py --paste   # any browser                   │
│ [c] Save Firefox  [v] Paste cookie                                       │
│ [o] Open site  [r] Retry sync  [Esc] Close                               │
└──────────────────────────────────────────────────────────────────────────┘
(press c -> fake helper runs, TUI resumes and retries)
helper ran: yes
ERROR: Wealthy Exile is unavailable — check your connection · q quit
```

`auth login` with a fake `xdg-open` (`M7.2-auth-login.txt`):

```text
$ ./target/debug/stash-tui auth login
Log in at https://wealthyexile.com/stash
Opened it in your browser.
Then save the cookie; the app re-reads it on the next sync:
  python3 scripts/we_cookie.py --write   # Firefox
  python3 scripts/we_cookie.py --paste   # any browser
Check it with: stash-tui auth check
$ cat opened-url.txt
https://wealthyexile.com/stash
```

## Gate

```text
make check -> 245 passed, 0 failed, 3 ignored
make e2e   -> exit 0
```

The e2e `M5-fault-auth` capture now shows the modal and the new status text. A fresh clone of the
final commit passed `make check` (245 passed, 3 ignored) and `make e2e` (`M7.2-clean-clone.txt`).

## Not verified here

- The real browser-open path (`xdg-open`) was tested with a fake opener, not by opening a window
  from the agent session.
- The real interactive `--paste` prompt was not exercised (it would read/write the user's real
  cookie). The helper itself was already used successfully by the user (`saved 1 cookie(s)`).
- If `scripts/we_cookie.py` is absent (for example a packaged binary without the repo), `[c]/[v]`
  report a missing helper; the modal still shows the manual commands and `[o]` works.

---

<a id="m7-3"></a>

# M7.3 evidence — poe.ninja 5xx resilience

Date: 2026-11-05. Gates: `M7.3-check.txt`, `M7.3-e2e.txt`. Live checks: `M7.3-live-dump.txt`.

## Diagnosis

The reported status was:

```text
ERROR: Wealthy Exile server error (HTTP 500)
```

But `auth check` was healthy and the live stash read worked:

```text
$ ./target/debug/stash-tui auth check
OK lastSynced=2026-11-04T22:17:34Z tabs=9 items=528
```

The log for the failing run had **no** `wealthy-exile read failed` warning, so the 500 was not the
stash GET. It was poe.ninja: one of the ~48 category overviews returned 5xx. The old
`SyncError::Server` text hard-coded “Wealthy Exile”, which made the failure look like the stash API.

## Fix

- Added `SyncError::Market(u16)` with `poe.ninja market error (HTTP 5xx)` and the existing 5xx
  backoff. A 5xx from `PoeNinjaProvider` now maps to `Market`; a 5xx from the Wealthy client still
  maps to `Server`.
- A single failed poe.ninja category is now logged and skipped; the rest of the market and the
  stash provider’s own prices are used. The affected items fall back as usual.
- The **Currency** exchange is the only fatal category (it supplies `chaos_per_divine`). A transient
  5xx there is retried once after 250 ms; a persistent failure is reported as a poe.ninja market
  error.
- The same handling covers exchange, item overview and PoE1 stash-currency categories.

Tests:

```text
a_failed_market_category_does_not_fail_the_sync ... ok
a_transient_currency_500_is_retried_once ... ok
poe_ninja_server_errors_are_labelled_as_market_errors ... ok
```

## Live confirmation

After the change, the same read-only live dump succeeded:

```text
$ ./target/debug/stash-tui --source live --game poe1 --db /tmp/opencode/m73/live.db --dump
source=wealthy-exile  game=poe1  league=Allflame  divine_rate=418.3c  items=528
total: 22.8d (9555c)
  Lifetime       22.8d           n/a  (1 snapshot)
  1D             22.8d           n/a  (1 snapshot)
  7D             22.8d           n/a  (1 snapshot)
  30D            22.8d           n/a  (1 snapshot)
```

The PoE1 fixture path also loaded the live market:

```text
source=poe1  game=poe1  league=Allflame  divine_rate=418.3c  items=15
total: 14.5d (6079c)
```

## Gate

```text
make check -> 248 passed, 0 failed, 3 ignored
make e2e   -> exit 0
```

A fresh clone of the final commit also passed `make check` (248 passed, 3 ignored) and `make e2e`
(`M7.3-clean-clone.txt`).

## Still possible

A persistent 5xx on the Currency exchange still fails the sync (with the correct
`poe.ninja market error` label); retry later or check the poe.ninja status. A category that keeps
returning 5xx no longer blocks the stash sync.

---

<a id="m7-4"></a>

# M7.4 evidence — clarify “no new data” and read-only warnings

Date: 2026-11-05. Gates: `M7.4-check.txt`, `M7.4-e2e.txt`.

## What the user saw

```text
no new data from Wealthy Exile since ...
Read-only: sync POST disabled (pass --allow-sync-post)
```

Both were true and neither was an error:

- `no new data` means the site’s `lastSynced` is unchanged since the stored snapshot. The app
  re-read the same stash and refreshed prices in memory; the M6.1 duplicate rule wrote no new row.
- `Read-only` means the app found a sync action but did **not** POST it, because
  `--allow-sync-post` is off by default. That POST is unverified and previously returned HTTP 500.

The second line looked like an instruction to pass a dangerous flag. It is not needed for normal
syncing.

## Change

- Status message: `no new data from Wealthy Exile since <time> (trigger a sync on wealthyexile.com)`.
- Persistent warning: `Read-only: re-reads Wealthy Exile's last sync; trigger a new site sync,
  then press s` (or `Read-only: re-reads Wealthy Exile's last sync` when no action was discovered).
- README explains the flow: trigger a sync on <https://wealthyexile.com/stash>, wait for
  `lastSynced` to update, then press `s`. `--allow-sync-post` is not part of normal use.

No sync logic changed: this is a wording/UX fix.

## Gate

```text
make check -> 248 passed, 0 failed, 3 ignored
make e2e   -> exit 0
```

`--allow-sync-post` remains off by default. The login prompt (`L`) is still the path for
`AuthExpired`; this warning is not an auth failure.

