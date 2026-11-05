# OPEN QUESTIONS — stash-tui

Last updated: 2026-11-04 (end of Milestone 1).

Each question has a **proposed default**. If you answer “use the defaults”, I will implement the
proposal and record it in `docs/PROGRESS.md`. Items marked **BLOCKING** stop the milestone named.

## Resolution status (2026-11-04)

The user approved the defaults with notes and authorised Milestone 1:

| Question | Resolution |
|---|---|
| Q1 docs casing | keep `docs/` lowercase — **done** |
| Q2 git | `git init` in M1, `.gitignore` as proposed, commits local only — **done** (no push) |
| Q3 PoE 2 on Wealthy Exile | build live game-agnostically; if no PoE 2 route, return the typed "provider does not expose PoE2 stashes yet" error with the observed evidence |
| Q4 tabs | `snapshot_tabs` approved; if only `tabID` exists show the id, no colour, degraded state |
| Q5 price authority | poe.ninja prices + Wealthy Exile fallback; golden tests use the screenshot/fixture values, **not** poe.ninja recomputation |
| Q6 divine rate | poe.ninja exchange overview is authoritative — **implemented in M1 money/rate plumbing** |
| Q7 throttles | 60 s between `/stash` reads, 5 min between real sync POSTs, **manual only (no auto-sync)**, exponential backoff, no auth retries; Sync always reads if >= 60 s and POSTs only if >= 5 min. **AGENTS.md updated.** |
| Q8 outliers | approved; named constants + log every rejection + keep raw value with a "low confidence" marker |
| Q9 name matching | v1: one representative price per name; parse ` - L/Q` and `co`; exact match first, then name-only with a warning; variants pick highest `listingCount`; defer link/variant display |
| Q10 timestamps | approved (show `lastSynced`, "a few seconds ago" → now) |
| Q11 chips | follow the SPEC: horizontal wrapping chips, no sidebar |
| Q12 constant prices | store data in M2, render later (M7) |
| Q13 league | approved (id, then slug-normalised, default `leagues[0]`) |
| Q14 terminal/icons | deferred to M7 |

Fixtures A1–A6 are **not needed until M6**. The user will capture and redact them locally and say
when they are ready. Until then I will not read anything under `/tmp/opencode/we-capture`.

Questions below are kept as the decision record; their proposals are now the agreed defaults unless
marked otherwise.

---

## A. Fixtures I need you to capture (BLOCKING for M6)

I cannot create these without your logged-in Wealthy Exile session. **Do not paste the cookie value
into chat.** Run the capture locally; the cookie is read without echo, used once, and never written to
disk.

### A1. Stash page HTML (F1, F4)

```bash
mkdir -p /tmp/opencode/we-capture && chmod 700 /tmp/opencode/we-capture
read -rsp 'Wealthy Exile "session" cookie value (not echoed): ' WE_COOKIE; echo
curl -sS -D /tmp/opencode/we-capture/stash.headers \
     -H "Cookie: session=$WE_COOKIE" \
     -H 'User-Agent: stash-tui-fixture-capture/0.1' \
     -H 'Accept: text/html' \
     https://wealthyexile.com/stash \
     -o /tmp/opencode/we-capture/stash.html
grep -iE '^(HTTP/|content-type|location)' /tmp/opencode/we-capture/stash.headers
wc -c /tmp/opencode/we-capture/stash.html
unset WE_COOKIE
```

Expected success: `HTTP/2 200` and a size of a few hundred KB. If you get `307` + `location: /login`,
the cookie name is not `session` or the session expired — see A5.

If Wealthy Exile has a game/league switcher, repeat with PoE 2 selected and save as
`/tmp/opencode/we-capture/stash-poe2.html` (and tell me the URL).

**What I will do with it:** find the item table columns, the flight payload, the tab list (names,
colours, order, icons), the “Synced … ago” text, and the sync-state fields. I will commit only a
redacted derivative (renamed tabs, synthetic quantities, no account identifiers). The raw file stays
in `/tmp`.

### A2. JavaScript chunks (F2)

Once A1 succeeds, tell me and I will run this myself against the saved HTML (no cookie needed to read
the chunk list; the chunks are public static assets). If you prefer to do it in one go:

```bash
python3 - <<'PY'
import re, pathlib
html = pathlib.Path('/tmp/opencode/we-capture/stash.html').read_text(errors='replace')
urls = set()
for m in re.finditer(r'(?:src|href)="([^"]+\.js(?:\?[^"]*)?)"', html):
    u = m.group(1)
    if u.startswith('/'):
        u = 'https://wealthyexile.com' + u
    if 'wealthyexile.com' in u:
        urls.add(u)
for m in re.finditer(r'/_next/static/chunks/[^"\'\\ <]+\.js(?:\?[^"\'\\ <]*)?', html):
    urls.add('https://wealthyexile.com' + m.group(0).replace('\\u0026', '&'))
pathlib.Path('/tmp/opencode/we-capture/js-urls.txt').write_text('\n'.join(sorted(urls)))
print(len(urls), 'chunk URLs written')
PY
mkdir -p /tmp/opencode/we-capture/chunks
i=0
while read -r u; do
  i=$((i+1))
  curl -sS -H 'User-Agent: stash-tui-fixture-capture/0.1' "$u" \
       -o "/tmp/opencode/we-capture/chunks/$(printf '%02d' "$i").js"
done < /tmp/opencode/we-capture/js-urls.txt
grep -l -E 'syncUser|syncTabs' /tmp/opencode/we-capture/chunks/*.js || echo 'no syncUser/syncTabs found'
```

The interesting chunk is the one named `grep -l` prints. That is the fixture for the action-discovery
parser. If nothing matches, that is itself an important finding: the private sync path has changed and
we will ship read-only + in-site sync.

### A3. Sync response body (F3, optional)

In the browser, open DevTools → Network → click Wealthy Exile's own “Sync” button → select the
`POST /stash` request → copy the **response body** (it starts with `0:` and has a `1:` line) into
`/tmp/opencode/we-capture/sync-response.txt`. If you would rather not trigger a sync, skip it; the
reference has synthetic test vectors and we can start from those.

### A4. Tab metadata (F4)

From A1 I hope to extract names/colours directly. If not, send a screenshot of the tab sidebar
(selected states, order, colours) and list the tab names in order. Note whether colours are the
in-game tab colours (the ones you picked in game) or Wealthy Exile's own.

### A5. Cookie facts (resolved 2026-11-05, no secret)

Observed from the active Zen profile through a read-only copy; the value was not read into these
notes:

- name: `session-Allflame-1` (per-league pattern `session-<league>-<n>`, not `session`)
- host/path: `wealthyexile.com` / `/`
- expiry: `2026-12-02T18:29:56Z` (persistent; not session-only)
- `isHttpOnly`: `0`; `isSecure`: `0`; value length: 295

The app reads all `session`/`session-*` cookies and validates the resulting header with one
`GET /stash`. A **fresh** GGG login (Cloudflare + credentials + authorization) is still the only
manual check: run `stash-tui auth login`, complete the Zen tab, and confirm the cookie value
changes and the session is saved.

### A6. Game support (F5, F6)

Does your Wealthy Exile account currently show PoE 1, PoE 2, or both? If both, how do you switch
(account setting, dropdown, URL)? Do you have PoE 1 tabs synced there? This decides whether
`--source live --game poe2` can work at all, or must fail with a clear “not supported by the provider”
message.

---

## B. Environment / repo questions

### Q1. Directory casing — `Docs/` vs `docs/` — **done, please confirm**

`AGENTS.md` and `docs/SPEC.md` reference `docs/` everywhere, but the checkout had `Docs/SPEC.md`.
I renamed `Docs/` → `docs/` (content untouched) so the paths in the rules resolve. Confirm that is
fine, or tell me to rename it back and I will update the rules paths instead.

### Q2. No git repository — **please decide**

`/home/wps/Projects/wealthy` is not a git repo, but the workflow requires commits after each step and
committing `Cargo.lock`. Should I `git init` here in M1? My proposal: yes, with a `.gitignore` that
excludes `reference/` (nested checkout), `target/`, the SQLite DB, logs, `tests/fixtures/private/`,
and credential files. Nothing is committed without your say-so.

---

## C. Product / data questions (defaults proposed)

### Q3. Wealthy Exile has no obvious PoE 2 route — **BLOCKING for the live PoE 2 claim**

Public routes are `/stash`, `/dust`, `/economy`, `/trade`, `/strategies/public`; the homepage still
advertises PoE 1 strategies, and the reference only reads PoE 1 prices. The SPEC assumes a PoE 2 live
path “after 11 December”.
**Proposal:** build `--source live` game-agnostically (whatever the page returns), but if the page
turns out to be PoE 1 only, `--game poe2` + `--source live` returns a typed
“provider does not expose PoE 2 stashes yet” error, with the exact observed evidence. `--source mock`
and `--source poe1` remain the demo paths (this is A11).

### Q4. Where do tab names, colours and order come from? — **BLOCKING for coloured chips**

The reference's flight payload only has `tabID`; it never reads tab names. The SPEC wants one chip per
stash tab, coloured from the stash if the data provides it, and the table needs a Tab per row.
**Proposal:** parse the tab list from the stash page (A1). Store it in a new
`snapshot_tabs(snapshot_id, tab_id, name, colour, position, item_count)` table and keep
`snapshot_items.tab` as the tab **name** for display. If the page only exposes `tabID`, show the id
and no colour, and record that as a degraded state. Approve the extra table?

### Q5. Price authority and fallback

**Proposal:** Wealthy Exile supplies quantity/tab/category and a chaos unit price; poe.ninja supplies
the authoritative price when the name matches, plus the divine rate. Every item records
`price_source = poe_ninja | wealthy_exile | none`; the status bar can show the counts.
Matches are by normalised name (+ gem level/quality where relevant). Unmatched items stay visible at
the fallback price, never disappear.

### Q6. Divine rate authority

**Proposal:** poe.ninja exchange overview is authoritative (PoE 2: `core.rates.chaos`; PoE 1: divine
line `primaryValue`). Wealthy Exile's own Divine Orb row is a cross-check only; a >25 % disagreement
logs a warning but does not fail the sync. Store the rate in `snapshots.divine_rate_chaos` and never
recompute old snapshots with a new rate.

### Q7. Sync throttles

`AGENTS.md` says 60 s minimum between manual syncs; the reference uses 5 min for triggering a real
Wealthy Exile→GGG sync and 10 min for reads; the SPEC says auto-sync default off, minimum 5 min.
**Proposal:** 60 s minimum between `/stash` **reads**; 5 min minimum between **real sync POSTs**
(configurable); manual only, no auto-sync; exponential backoff (5 s → 10 s → 20 s … capped) on
429/5xx; no retry on auth errors. OK?

### Q8. Outlier prices

Live data has `Winter's Bite` at 44,485,000 divine from a single listing.
**Proposal:** reject a poe.ninja price for wealth purposes when `listingCount == 1` and the price is
more than 10× the category median (or more than 100× the item's own 7-day median once we have history),
falling back to the stash price. Always keep the raw value for display with a “low confidence” marker.
Approve the rule or give me a better threshold.

### Q9. Item-name matching for gems and variants

Wealthy Exile names look like `Thunderstorm - 20/0` and `Automation - 1/23 co…` (level/quality).
poe.ninja exposes `gemLevel`, `gemQuality`, `corrupted`, `links`, `variant`.
**Proposal:** parse a trailing ` - L/Q` (and `co`/`corrupted`) into fields; match on
name + level + quality + corrupted; if no exact match, fall back to name-only and record a warning.
For uniques with `variant`, prefer the variant whose `chaosValue` is highest-confidence
(`listingCount`) and record the ambiguity. Do you care about corrupted/linked variants in the table,
or is a single representative price per name acceptable for v1?

### Q10. “Synced … ago” and which timestamp to show

The reference's regex misses “Synced a few seconds ago” (the screenshot's actual text) and parses
`lastSynced` from the RSC state. There are also two upstream timestamps: `lastSynced` (stash read by
Wealthy Exile) and `lastHourlySync` (their hourly job).
**Proposal:** show `lastSynced` (the real stash sync time) as “Synced X ago”, falling back to our own
read time; treat `lastHourlySync` as internal and display it only in a debug/status detail. Parse
“a few seconds ago” → now. OK?

### Q11. Tabs: horizontal chips (SPEC) vs vertical sidebar (screenshot)

The SPEC's layout and behaviour section require a wrapping horizontal chip row; the screenshot shows
a vertical sidebar. **Proposal:** follow the SPEC (horizontal, wrapping). The sidebar is not built.
Confirm.

### Q12. “At constant prices” figure

SPEC §5 says a second figure (“latest prices applied to old quantities”) *can be added later*.
**Proposal:** store what is needed in M2 (per-item quantities and prices per snapshot) but do not
render the figure until M7 or later. Confirm that deferral.

### Q13. Default league and `--league` values

**Proposal:** `--league` omitted → `leagues[0].id` for the selected game. A supplied value is matched
against ids exactly first, then slug-normalised (lowercase, alphanumerics only), so
`forbiddenrites` → `Forbidden Rites`. Unknown value → typed error listing valid ids. OK?

### Q14. Icons / terminal

Deferred to M7 per the SPEC. At that point I will ask which terminal emulator you use; until then,
categories get a coloured one-character glyph.

---

## D. Things I deliberately did not do (scope)

- Did not implement OAuth, trading, flipping analysis, a web UI, or multi-account support.
- Did not write any Rust yet.
- Did not add any dependency.
- Did not commit credentials or personal stash data.
