# API notes — verified facts about external services

Created: 2026-11-04 (Milestone 0). Owner: whoever works on `providers/`.
Every statement below carries a source tag. **If it is not tagged, treat it as a guess and do not
build on it.**

| Tag | Meaning |
|---|---|
| `[DOCS]` | Read from the official poe.ninja API reference at <https://poe.ninja/docs/api>, fetched 2026-11-04. |
| `[LIVE 2026-11-04]` | Fetched by me in this session with `curl`; the exact commands and raw output are in `docs/evidence/ARCHIVE.md#m0`. |
| `[REF 45478df:path:line]` | Read in `reference/poe-flip-lab` at commit `45478dfd2980d17a71105f63472df13c2b1c5c37`. |
| `[UNVERIFIED]` | Not confirmed by docs, a live response, or the reference. Must be confirmed before we depend on it. |

Capture environment: Linux, `rustc 1.99.1`, `cargo 1.99.1`, `node v26.13.0`, `git 2.56.0`.
All requests used a descriptive `User-Agent: stash-tui-recon/0.1`.

---

## 0. Endpoints this app needs

| Purpose | Endpoint | Auth | Status |
|---|---|---|---|
| Active leagues (PoE 1) | `GET https://poe.ninja/poe1/api/economy/leagues` | none | verified |
| Active leagues (PoE 2) | `GET https://poe.ninja/poe2/api/economy/leagues` | none | verified |
| Currency prices + divine rate (both games) | `GET /{poe1\|poe2}/api/economy/exchange/current/overview?league={id}&type={type}` | none | verified |
| Item prices (both games) | `GET /{poe1\|poe2}/api/economy/stash/current/item/overview?league={id}&type={type}` | none | verified |
| PoE 1 only: legacy stash currency | `GET /poe1/api/economy/stash/current/currency/overview?league={id}&type=Currency` | none | verified, but **do not use** (see §2.7) |
| Stash contents + prices | `GET https://wealthyexile.com/stash` (HTML) | `session` cookie | verified that it requires auth; body **UNVERIFIED** |
| Trigger a real stash sync | `POST https://wealthyexile.com/stash` + `Next-Action` header | `session` cookie | reference-only, **UNVERIFIED live** |
| Discover the sync action | `GET` the site's own `/_next/static/chunks/*.js` files | `session` cookie (the reference sends it) | reference-only, **UNVERIFIED live** |

---

## 1. poe.ninja

### 1.1 Basics

- No authentication, no API key. `[DOCS]`
- Public surface is **only** the economy overview endpoints. Builds/profiles and every other endpoint
  are internal and off-limits; the docs say misbehaving clients are blocked. We must not touch them. `[DOCS]`
- Responses are HTTP-cached (roughly 5 minutes, ETag-based). Use conditional requests and respect the
  cache headers; do not bypass caching. `[DOCS]`
- Underlying data refresh: PoE 1 overviews roughly every 15 minutes, PoE 2 roughly hourly. Polling
  faster than a few minutes is pointless. `[DOCS]`
- Send a descriptive `User-Agent` with a contact; be reasonable with concurrency and volume. `[DOCS]`
- No versioning and no SLA; routes can move. Treat the parser as fragile and test it with fixtures. `[DOCS]`
- Observed headers for the PoE 2 currency exchange overview:
  `content-type: application/json`, `cache-control: no-cache`, `etag: W/33f8...` (etag changes with
  the response). The origin says `no-cache` even though the docs describe ~5 min caching, so **we**
  must cache locally and use `If-None-Match`. `[LIVE 2026-11-04]`
- An unknown `type` is **not** an error: HTTP 200 with `lines: []` and a `core` whose `primary`
  flips to `"chaos"`. Never infer success from the status code alone. `[LIVE 2026-11-04]`

### 1.2 Leagues — and the slug trap

`league` is the **`id`** field, not the web URL slug. `[DOCS]` `[LIVE 2026-11-04]`

PoE 2 on 2026-11-04 (first entry is the current temporary league): `[LIVE 2026-11-04]`

```json
[{"id":"Forbidden Rites","name":"Forbidden Rites"},
 {"id":"Runes of Aldur","name":"Runes of Aldur"},
 {"id":"HC Forbidden Rites","name":"HC Forbidden Rites"},
 {"id":"HC Runes of Aldur","name":"HC Runes of Aldur"},
 {"id":"Standard","name":"Standard"},
 {"id":"Hardcore","name":"Hardcore"}]
```

PoE 1 on 2026-11-04: `[LIVE 2026-11-04]`

```json
[{"id":"Allflame","name":"Allflame"},
 {"id":"Hardcore Allflame","name":"Hardcore Allflame"},
 {"id":"Standard","name":"Standard"},
 {"id":"Hardcore","name":"Hardcore"}]
```

The SPEC's example URL is `https://poe.ninja/poe2/economy/forbiddenrites/currency`: `forbiddenrites`
is the **web slug**, while the API wants `Forbidden Rites` (with a space and capitals). `[LIVE 2026-11-04]`

**Decision:** default `--league` to `leagues[0].id`. If the user passes a value, accept an exact id
and also a slug-normalised match (lowercase, strip non-alphanumerics) so `forbiddenrites` resolves to
`Forbidden Rites`. Reject unknown leagues with a typed error listing the valid ids.

### 1.3 Exchange overview — one shape for both games

`GET /{poe1|poe2}/api/economy/exchange/current/overview?league={id}&type={type}` `[DOCS]`

Top-level keys: `core`, `lines`, `items`. `[LIVE 2026-11-04]`

- `items` — a **list** of metadata for every currency in the overview:
  `{id, name, image, category, detailsId}`. `image` is a **relative** path such as
  `/gen/image/WzI1...png` and must be prefixed with `https://web.poecdn.com`. `[LIVE 2026-11-04]`
- `core.items` — only the 2–3 reference currencies (e.g. divine/exalted/chaos), **not** all of them.
  Do not use it as the metadata source. `[LIVE 2026-11-04]`
- `lines[]` — one entry per tradable currency:
  `{id, primaryValue, volumePrimaryValue, maxVolumeCurrency, maxVolumeRate, sparkline}`. `[DOCS]` `[LIVE 2026-11-04]`
- `core` — `{primary, secondary, rates, items}`. `rates` maps a currency id to **how many units of
  that currency one unit of `primary` buys** (the inverse of `primaryValue`). `[DOCS]` `[LIVE 2026-11-04]`

Live proof of the semantics (same minute, both games): `[LIVE 2026-11-04]`

| Game | `core.primary` | divine line `primaryValue` | chaos line `primaryValue` | `core.rates.chaos` |
|---|---|---|---|---|
| PoE 2 | `divine` | `1` | `0.104` | `9.61` |
| PoE 1 | `chaos` | `394.2` | `1` | _(absent)_ |

**Divine rate rule (unit-agnostic):**

```
chaos_per_divine =
    if core.primary == "divine" and core.rates.chaos is present:  core.rates.chaos
    else if core.primary == "chaos":                              primaryValue(line "divine")
    else:                                                         primaryValue(divine) / primaryValue(chaos)
```

Sanity-check the result: it must be finite and `> 0`. If not, fail the sync with a typed error and
keep the previous snapshot. Do not silently use `1.0`.

Important: for the **same** PoE 1 league, poe.ninja's *stash* currency overview quoted Divine Orb at
`340.2c` while the *exchange* overview quoted `394.2c`. `[LIVE 2026-11-04]` Two different
methodologies. **Use the exchange overview** for the divine rate: it is the trade-based price, it
exists for both games, and its `394.2c` matches the golden screenshot's implied `394c` (SPEC §6).
M7.1 keeps the exchange value for known names and uses the stash-currency endpoint only to fill
names the exchange lacks; see §8.

### 1.4 Item overview

`GET /{poe1|poe2}/api/economy/stash/current/item/overview?league={id}&type={type}` `[DOCS]`

**PoE 1** — response keys: `lines` only, **no `core`**. `[LIVE 2026-11-04]` A line carries
`{id, name, baseType, itemType, itemClass, detailsId, chaosValue, divineValue, exaltedValue?, variant?,
corrupted?, links?, gemLevel?, gemQuality?, levelRequired?, stackSize?, mapTier?, icon, count,
listingCount, sparkLine, ...}`. `[DOCS]` `[LIVE 2026-11-04]`

- `chaosValue` is in chaos. `divineValue` matches `chaosValue / divine_rate` in the samples seen (394.2 -> 1.0). `[LIVE 2026-11-04]`
- Prices are per item, not per stack; `stackSize` is metadata. `[DOCS]`
- Live sample: `Thunderstorm`, `gemLevel: 20`, `gemQuality: null`, `chaosValue: 394.2`,
  `divineValue: 1.0`. The golden table's `Thunderstorm - 20/0 | 394c | 394c` matches this exactly.
  `[LIVE 2026-11-04]`

**PoE 2** — response keys: `core`, `lines`. `core.primary` is `divine` and `core.rates` is present. `[LIVE 2026-11-04]`
A line carries `{id, itemId, detailsId, name, baseType, variant, category, primaryValue, listingCount,
corrupted, levelRequired, limitedTo, radius, icon, sparkLine, ...}`. `[DOCS]` `[LIVE 2026-11-04]`

- `primaryValue` is in the **primary reference currency**, i.e. **divine** for PoE 2.
  Convert to chaos with `chaos = primaryValue * chaos_per_divine`. `[DOCS]` `[LIVE 2026-11-04]`
- `category` on a PoE 2 item line is an **equipment class**, not an economy category: e.g.
  `"[Dagger]"`. Do not use it as the app category. `[LIVE 2026-11-04]`
- Magnitude sanity check: cheapest uniques `0.00146` divine ≈ 1 exalted (rate 690 exalted/divine);
  median `0.01458` divine. Consistent with "primaryValue is divine". `[LIVE 2026-11-04]`

### 1.5 Type values we will request

PoE 1 exchange (`type=`): `Currency, Fragment, Runegraft, AllflameEmber, Tattoo, Omen, DjinnCoin,
Ducat, EnshroudingCrystal, DivinationCard, Artifact, Oil, DeliriumOrb, Scarab, Astrolabe, Fossil,
Resonator, Essence`. `[DOCS]` (a subset of these is also listed in
`[REF 45478df:server/providers/poeNinja.ts:4-21]`; the reference omits `DjinnCoin` and
`EnshroudingCrystal`)

PoE 1 stash items (`type=`): `Wombgift, Corpse, Incubator, UniqueWeapon, UniqueArmour,
UniqueAccessory, UniqueFlask, UniqueJewel, ForbiddenJewel, ShrineBelt, UniqueTincture, UniqueRelic,
SkillGem, ImbuedGem, ClusterJewel, Map, BlightedMap, BlightRavagedMap, UniqueMap, ValdoMap,
Invitation, Memory, IncursionTemple, ScryingOrb, BaseType, Flask, Beast, Vial`. `[DOCS]`

PoE 2 exchange (`type=`): `Currency, Fragments, Abyss, UncutGems, LineageSupportGems, Essences,
SoulCores, Idols, Runes, Ritual, Expedition, Delirium, Breach, Verisium`. `[DOCS]`
Live spot-checks: `Fragments` → 26 lines, `UncutGems` → 42, `Runes` → 130. `[LIVE 2026-11-04]`

PoE 2 stash items (`type=`): `UniqueWeapons, UniqueArmours, UniqueAccessories, UniqueFlasks,
UniqueCharms, UniqueJewels, UniqueSanctumRelics, UniqueTablets, PrecursorTablets`. `[DOCS]`

There is **no PoE 2 stash-currency endpoint**; currency is served by the exchange overview. `[DOCS]`

### 1.6 Live response sizes and data-quality traps

- PoE 2 `Currency` exchange: 25,985 bytes, 51 lines. `[LIVE 2026-11-04]`
- PoE 1 `Currency` exchange: 46,568 bytes, 100 lines. `[LIVE 2026-11-04]`
- PoE 1 `DivinationCard` exchange: 150 lines; metadata `category` is `"Cards"`, `name` lives only in
  `items[]` (lines carry only the slug `id`). `[LIVE 2026-11-04]`
- PoE 1 `SkillGem` item overview: 5,410 lines, 2.8 MB. Fetch it once and cache; do not poll it often. `[LIVE 2026-11-04]`
- PoE 1 `UniqueWeapon` item overview: 510 lines. `[LIVE 2026-11-04]`
- PoE 2 `UniqueWeapons` item overview: 148 lines; `primaryValue` min `0.00146`, median `0.01458`,
  **max `44,485,000` for `Winter's Bite` with `listingCount: 1`**. That last one is a garbage
  listing, not a price. A single such match would destroy a wealth total. `[LIVE 2026-11-04]`

**Decision (proposed, see OPEN_QUESTIONS Q8):** treat prices as usable only when `listingCount >= 2`
*or* the price is within a sane multiple of the category median; otherwise fall back to the unit
price supplied by the stash provider. Never let one listing determine the whole wealth number.

---

## 2. Wealthy Exile

### 2.1 Authentication — official PoE OAuth, then a session cookie

This is the biggest correction to the SPEC's assumption. `[LIVE 2026-11-04]`

```
GET https://wealthyexile.com/stash          -> 307, location: /login
GET https://wealthyexile.com/login          -> 307, location: https://www.pathofexile.com/oauth/authorize
                                               ?client_id=wealthyexile
                                               &response_type=code
                                               &scope=account:profile account:leagues account:characters
                                                      account:stashes account:guild:stashes
                                                      account:league_accounts account:item_filter
                                               &state=123
                                               &redirect_uri=https://wealthyexile.com/signin-poe
                                               &code_challenge=...&code_challenge_method=S256
```

So Wealthy Exile signs users in with **Grinding Gear Games' official OAuth** (PKCE, redirect to
`/signin-poe`) and then keeps its own session cookie. `[LIVE 2026-11-04]` for the redirect chain;
the cookie **name** `session` is reference-only (§2.5).

The reference keeps the resulting cookie in `WEALTHY_EXILE_TOKEN` and sends
`Cookie: ${WEALTHY_EXILE_COOKIE_NAME || "session"}=${token}`.
`[REF 45478df:server/providers/wealthyExile.ts:247-252,301-319]`
Its `.env.example` documents cookie mode as the current integration, with a bearer option for the
legacy `/api/stash` route. `[REF 45478df:.env.example]` `[REF 45478df:README.md:75-80,278-284]`

**Decision:** we do **not** implement OAuth (we are not registering a GGG OAuth client, and doing so
is out of scope). We reuse the cookie the user's browser already has. The cookie is a credential:
config file `0600` or an env var, never logged, never in fixtures. Env names:
`WEALTHY_EXILE_COOKIE` (accept `WEALTHY_EXILE_TOKEN` as an alias) and `WEALTHY_EXILE_COOKIE_NAME`
(default `session`). The TUI status text now points at the login prompt (`L`); `auth check` still prints the typed status.

The old `/api/stash` JSON route is **gone**: unauthenticated it now returns **404**, so the reference's
legacy branch is dead code. `[LIVE 2026-11-04]`

### 2.2 Read path: `GET /stash` returns server-rendered HTML

Per the reference, an authenticated `GET https://wealthyexile.com/stash` with
`Accept: text/html` returns HTML containing three things: `[REF 45478df:server/providers/wealthyExile.ts:301-346]`

1. A relative "Synced … ago" string. Regex:
   `Synced\s+(?:(\d+)\s+)?(second|minute|hour|day)s?\s+ago`.
   **Known gap:** the screenshot shows “Synced a few seconds ago”, which that regex does **not**
   match (it expects a number). `[REF 45478df:server/providers/wealthyExile.ts:141-152]` +
   screenshot `wealthyexile layout.png`.
2. An items table with at least 6 columns. Column meanings used by the reference:
   `cells[1] = Name`, `cells[2] = Tab`, `cells[3] = Quantity`, `cells[4] = Price (unit)`,
   `cells[5] = Total`; `cells[0]` is an icon; the header row is skipped when `cells[1] === "Name"`.
   Values look like `394c` / `1.6d`; `amountInChaos` multiplies by the Divine Orb unit price when the
   string ends in `d`. `[REF 45478df:server/providers/wealthyExile.ts:112-154,26-29]`
3. A Next.js React Server Component flight payload inside
   `<script>self.__next_f.push([1,"…"])</script>`. The reference concatenates every payload and
   brace-matches JSON objects that contain both `"quantity":` and `"price":`, yielding rows shaped
   `{quantity, tabID, price: {icon, name, value, category}}`. It aggregates by item name across tabs
   and computes `totalValue = quantity * price`. `[REF 45478df:server/providers/wealthyExile.ts:48-110]`
   The reference's unit test encodes exactly that shape. `[REF 45478df:tests/wealthy.test.ts:66-75]`

Units: the flight payload's `price.value` is treated as **chaos**; the table formatter handles `c`/`d`
suffixes. `[REF 45478df:server/providers/wealthyExile.ts:90-107,26-29]` `[UNVERIFIED live]`

The `tabID` in the flight payload is an opaque id; the **tab name** is only visible in the table's
`cells[2]`. The reference throws both away (it aggregates by name and sets
`category: "Wealthy Exile"` for table rows). `[REF 45478df:server/providers/wealthyExile.ts:89-108,121-138]`
**We need the tab name, tab order and tab colour per row/chip, so the reference is not sufficient
here.** This is OPEN_QUESTIONS Q4 and the main fixture request.

### 2.3 Triggering a real sync (fragile, quarantined)

Sequence, all inside `WealthyExileProvider`, all `[REF 45478df:server/providers/wealthyExile.ts:253-300]` and **UNVERIFIED live**:

1. `GET /stash` → HTML.
2. Read the sync state with
   `/priceThresholdPerStack\\":(?<threshold>[0-9.]+).*?lastSynced\\":\\"\$D(?<lastSynced>[^\\]+).*?lastHourlySync\\":\\"\$D(?<lastHourlySync>[^\\]+)/s`.
3. Collect same-origin `*.js` assets from `<script src>` / `<link href>` / any
   `/_next/static/chunks/…js` string in the HTML (handles `\u0026` and `\/` escaping).
4. Fetch those chunks and find a 40–64 hex server-action id within ~1,000 chars of the literal
   `"syncUser"` or `"syncTabs"` (the site uses `createServerReference(id, callServer, …, "syncUser")`).
5. `POST /stash` with
   `Accept: text/x-component`, `Content-Type: text/plain;charset=UTF-8`, `Next-Action: <id>`,
   `Origin`/`Referer: https://wealthyexile.com/stash`, and body
   `["<priceThreshold>","$D<lastSynced>","$D<lastHourlySync>"]`.
6. Parse the RSC stream line by line. A line `1:{...}` either carries
   `{jobID, requestedTabs, syncedTabCount, failedTabCount, startedAt}` or is `"$undefined"`/`null`
   (accepted, no job yet). `1:{"error": …}` is a failure. Anything else = unreadable.

Reference test vectors (synthetic, useful for our wiremock fixtures):
`[REF 45478df:tests/wealthy.test.ts:22-58]`

```
createServerReference("705819e5b8fc2f450800e4a2baaf2ef1a71d6287f9",callServer,"syncUser")
-> 705819e5b8fc2f450800e4a2baaf2ef1a71d6287f9

0:{}
1:{"jobID":7,"requestedTabs":12,"syncedTabCount":12,"failedTabCount":0,"startedAt":"$D2026-08-16T20:00:00.000Z"}

0:{"a":"$@1","f":"","q":"","i":false}
1:"$undefined"        -> accepted, no job
```

Observed politeness in the reference: 45 s timeout for sync, 20 s for read, and a **5 minute**
cooldown between sync requests (`Math.max(5, WEALTHY_EXILE_SYNC_COOLDOWN_MINUTES)`).
`[REF 45478df:server/providers/wealthyExile.ts:254-257]` `[REF 45478df:server/scheduler.ts:87-121]`
`[REF 45478df:.env.example]`

### 2.4 Failure modes

| Condition | What happens | Source |
|---|---|---|
| No/invalid cookie | `307` to `/login` (verified without cookie) | `[LIVE 2026-11-04]` |
| 301/302/307/308/401/403 | reference raises "Session rejected or expired" | `[REF 45478df:server/providers/wealthyExile.ts:264-265,328-329]` |
| 429 / 5xx | not observed; the reference has no retry/backoff for either provider | `[REF 45478df:server/providers/wealthyExile.ts]` `[REF 45478df:server/scheduler.ts]` `[UNVERIFIED]` |
| HTML with no items | reference raises "page contains no visible items; check the cookie name and validity" | `[REF 45478df:server/providers/wealthyExile.ts:335-338]` |
| RSC/HTML shape change | typed error from the parser; must never panic | design rule |
| Sync action not found | "sync action could not be discovered" | `[REF 45478df:server/providers/wealthyExile.ts:280]` |

### 2.5 Auth-expiry detection — partially UNVERIFIED

M0 observed an unauthenticated `GET /stash` returning `307 location: /login`. It is
**UNVERIFIED** whether an *expired authenticated* session uses the same redirect (vs HTTP 401).
The M5 implementation treats **both** 401 and a 3xx whose `Location` contains `/login` as
`SyncError::AuthExpired`, isolated in `errors::redirect_to_login` so it is a one-line change after a
real capture. No real expired-session response has been captured yet.

### 2.6 What is still unknown on this side

- Whether the authenticated page still contains the table + flight items described in §2.2 (the
  reference was updated 2026-08-22; today is 2026-11-04). **UNVERIFIED.**
- Where tab names, tab order, tab colours and tab icons come from, and how a `tabID` maps to them.
- Whether the page/products support **PoE 2** at all, and how the game/league is selected. The public
  site routes are `/stash`, `/dust`, `/economy`, `/trade`, `/strategies/public`; there is no `/poe2`
  route, and the homepage still advertises PoE 1 strategies. **UNVERIFIED.**
- Whether the session cookie is still named `session`. **UNVERIFIED** (reference + `.env.example` only).
- The real 429/5xx behaviour and any documented rate limit. **UNVERIFIED.**
- Whether `price.value` is chaos for every category (e.g. divination cards, gems). **UNVERIFIED.**
- Whether the sync POST still uses the same body/hash discovery after site deploys. **UNVERIFIED.**

---

## 3. Domain decisions that follow from the above

1. **Price authority.** Stash quantities/tabs/categories come from Wealthy Exile. Prices come from
   poe.ninja when a name matches; otherwise fall back to the chaos unit price Wealthy Exile returned.
   Record per item whether the price was `poe_ninja` or `wealthy_exile` (useful for tests and for the
   status bar). `[UNVERIFIED]` that Wealthy Exile's own prices are reliable enough for the fallback —
   they are the only fallback we have.
2. **Divine rate.** From the poe.ninja exchange overview per §1.3. Cross-check against Wealthy Exile's
   own Divine Orb row when available; if they disagree by more than ~25 %, log a warning (not a
   failure). Store the rate in the snapshot.
3. **Money.** Chaos-equivalent integer/float in the DB, plus `divine_rate_chaos` per snapshot.
   Convert only in `money`.
4. **Name matching.** The reference's `normalizeKey` is a good start: NFKD, strip combining marks,
   lowercase, non-alphanumerics → `-`, trim dashes. `[REF 45478df:server/types.ts:35-41]`
   Gems need more: Wealthy Exile names look like `Thunderstorm - 20/0` and `Automation - 1/23 co…`
   (level/quality suffix), while poe.ninja exposes `gemLevel`, `gemQuality`, `corrupted`, `links`.
   Parse the suffix into `(level, quality)` and match those fields; fall back to name-only matching
   with a recorded warning. Uniques with variants are ambiguous — see OPEN_QUESTIONS Q9.
5. **Categories.** Use the stash provider's `price.category` / row category (Wealthy Exile's
   `Currency`, `Fragments`, `Divination Cards`, `Skill Gems`, `Essences`, `Maps`, `Oils`, `Beasts`,
   `Allflame Embers`, `Enshrouding Crystals`, …) and normalise aliases. Do **not** derive categories
   from poe.ninja (`"Cards"`, `"[Dagger]"` are not what the UI groups by). `[REF 45478df:server/providers/wealthyExile.ts:30-46]`
6. **Icons.** poe.ninja line `icon` is absolute; exchange metadata `image` is relative and needs
   `https://web.poecdn.com`. Wealthy Exile icons may be relative too; normalise `/gen/image/` and
   `//`. `[REF 45478df:server/providers/poeNinja.ts:94-99]` `[LIVE 2026-11-04]`
7. **Tabs.** The SPEC's schema has `snapshot_items(... tab ...)` but no tab colour/order. Coloured
   chips need more than that. Proposed addition (needs approval, Q4):
   `snapshot_tabs(snapshot_id, tab_id, name, colour, position, item_count)`.
8. **Sync intervals.** SPEC/AGENTS: minimum 60 s between manual syncs; **manual only, no auto-sync**. Reference:
   5 min for triggering Wealthy Exile→GGG sync, 10 min for reading the page. Proposal: 60 s for
   reading `/stash`, 5 min for triggering a real sync, both configurable; exponential backoff on
   429/5xx. Needs approval (Q7).

---

## 4. Fixtures I need the user to capture

See `docs/OPEN_QUESTIONS.md` §A for the exact commands and what to do with the results. Summary:

| # | Fixture | Why |
|---|---|---|
| F1 | Authenticated `GET /stash` HTML (one PoE league) | proves the table + flight-payload parsers against the current site |
| F2 | List of JS chunk URLs from that page + the chunk containing `syncUser`/`syncTabs` | tests action discovery |
| F3 | The RSC body returned by the sync POST (`0:`/`1:` lines) | tests `parseSyncResult` |
| F4 | Names/colours/order of the stash tabs, or a screenshot of the tab sidebar | tab chips, per-row tab |
| F5 | Which game/league the account syncs; whether PoE 2 is selectable, and the URL if so | `--game poe2` live path |
| F6 | PoE 1 stash capture too (only if the account has PoE 1 tabs) | `--source poe1` against the live provider |

Personal data: F1/F3/F4 contain the user's items and tab names. They stay **outside git**
(`/tmp/…` or `tests/fixtures/private/`, gitignored). We commit only a redacted derivative with
synthetic quantities and renamed tabs.

---

## 5. Reference index (for the port)

| Concern | File at commit 45478df |
|---|---|
| HTML table + flight parsing | `server/providers/wealthyExile.ts:48-154` |
| Sync state / action discovery / result | `server/providers/wealthyExile.ts:179-244` |
| Cookie auth + HTTP calls | `server/providers/wealthyExile.ts:246-346` |
| poe.ninja endpoints + price fields | `server/providers/poeNinja.ts:131-236` |
| Icon normalisation | `server/providers/poeNinja.ts:94-99` |
| Category labels | `server/providers/poeNinja.ts:50-93` |
| Sync cooldown + intervals | `server/scheduler.ts:87-129` |
| Snapshot/wealth SQL | `server/database.ts:18-135` |
| Name normalisation | `server/types.ts:35-41` |
| Parser unit tests | `tests/wealthy.test.ts` (21 tests pass: `npm test`) |

Reference repo licence: MIT. `[REF 45478df:LICENSE]`

---

## 6. M6 capture verification (2026-11-04)

Source tag: `[CAPTURE]` = `/home/wps/Projects/wealthy/captures/` (redacted, not committed).
Only synthetic derivatives are committed under `tests/fixtures/`.

| Fact | Value | Source |
|---|---|---|
| Authenticated `GET /stash` | `200`, `content-type: text/html; charset=utf-8`, Next.js/Vercel, `x-matched-path: /stash` | `stash-good.headers` `[CAPTURE]` |
| Bad cookie | `307`, `location: /login`, same Next.js error body | `stash-badcookie.headers` `[CAPTURE]` |
| Session cookie **name** | not present (request headers were not captured); remains **UNVERIFIED** (config default `session`) | `[UNVERIFIED]` |
| League | `Allflame` (Path of Exile 1) | tabs JSON / sync state `[CAPTURE]` |
| Tabs | 9 tabs: names/colours/positions/types, all `Allflame`, `isGuildTab: false` | tabs JSON `[CAPTURE]` |
| Item table | 6 columns: Name / Tab / Quantity / Price / Total; values like `399c`, `8d`, `1.5d`; ~20 visible rows | HTML table `[CAPTURE]` |
| Flight payload | 565 item objects, 528 aggregated `(tabID,name)` rows, 8 non-empty tab ids; shape `{quantity,tabID,price:{icon,name,value,category,url}}` | `[CAPTURE]` |
| Price unit | chaos: Divine Orb `value: 399`, Chaos Orb `1` | `[CAPTURE]` |
| Categories | `Currency`, `Skill gems`, `Divination cards`, `Scarabs`, `Essences`, `Unique accessories`, `Unique armours`, `Fragments`, `Cluster jewels`, `Unique weapons`, `Maps`, `Unique maps`, `Allflame embers`, `Contracts`, `Blueprints` | `[CAPTURE]` |
| Sync text | “Synced 6 minutes ago”; `lastSynced = 2026-11-04T22:09:17Z`; `lastHourlySync = 2025-01-15T04:09:34Z`; `priceThresholdPerStack = 1` | `[CAPTURE]` |
| Sync POST | headers only (`200`, `content-encoding: br`, `text/x-component`, `x-action-revalidated: 1`); **body was not captured** | `sync-response.txt` `[CAPTURE]` |
| Sync action id | not present in the captured HTML; the stash JS chunk was not captured. `syncUser`/`syncTabs` discovery remains **UNVERIFIED**. Fallback: read-only warning | `[UNVERIFIED]` |
| PoE 2 stash | no PoE2 stashes on the captured account; `--source live --game poe2` returns the typed “provider does not expose PoE2 stashes yet” error with the captured league as evidence | `[CAPTURE]` + `[LIVE]` run |
| Cookie lifetime | not captured; **UNVERIFIED** | `[UNVERIFIED]` |
| Account/game switching | only `Allflame` observed; no switcher captured; **UNVERIFIED** | `[UNVERIFIED]` |

### poe.ninja endpoints (re-verified live in M6)

- PoE 1 real run succeeded: `divine_rate_chaos = 398.9`, 12 poe.ninja-matched fixture items / 3 fallback,
  `divine Δ +0.00 %`. Cache files under `~/.local/share/stash-tui/cache/poe-ninja/` (30 files:
  leagues + exchange + item overviews, each body + `.meta.json` with ETag/Last-Modified/fetched_at).
- PoE 2 exchange shape re-used from M0: `core.primary = divine`, `core.rates.chaos`, lines
  `primaryValue` in divine; item overview `primaryValue` in divine. `[LIVE 2026-11-04]`
- Caching: fresh responses are reused for 5 minutes; conditional requests send `If-None-Match` /
  `If-Modified-Since`; 304 reuses the cached body; 429 honours `Retry-After`.
- User-Agent: `stash-tui/0.1 (local Path of Exile wealth viewer)`.

### Gaps still requiring the user

- Cookie name/lifetime (placeholders were not filled).
- Sync action JS chunk / POST body (so the write path and success parsing remain UNVERIFIED;
  the provider falls back to read-only).
- PoE2 selection route / whether Wealthy Exile exposes PoE2 stashes.

---

## 7. M6.1 credentials, auth check and snapshot semantics (2026-11-05)

Source tags: `[CODE]` = implemented and unit/CLI tested; `[CAPTURE]` = still only from the M6
redacted capture; `[UNVERIFIED]` = needs the user's first real read.

| Item | Value / behaviour | Source |
|---|---|---|
| Preferred credential file | `~/.config/stash-tui/wealthy-exile.cookie` (respects `XDG_CONFIG_HOME`), a **complete** `Cookie` header value (`name=value; name2=value2`), mode `0600` | `scripts/we_cookie.py` (user script) + `src/credentials.rs` `[CODE]` |
| Precedence | `WEALTHY_EXILE_COOKIE_HEADER` → `WEALTHY_EXILE_COOKIE` (header if it contains `;` or starts with `Cookie:`, else a value) → `WEALTHY_EXILE_TOKEN` (value) → `wealthy-exile.cookie` (header) → legacy `<config>/stash-tui/credentials` (`COOKIE=value`) | `[CODE]`, unit tests |
| Cookie name for a bare value | `WEALTHY_EXILE_COOKIE_NAME`, default `session` | `[CODE]` |
| Cookie destination | only the configured provider base (`https://wealthyexile.com` in the CLI); redirects are **not** followed; JS assets are same-origin only | `[CODE]`, wiremock + redirect test |
| `stash-tui auth check` | exactly one `GET /stash` through the real client, redirect NONE; no database, no sync POST, no JS asset discovery | `[CODE]`, `src/auth.rs` wiremock test asserts one request |
| `auth check` output | exactly one line: `OK lastSynced=<ISO8601> tabs=<n> items=<n>` / `EXPIRED` / `NO_CREDENTIAL` / `UNEXPECTED status=<code>` or `UNEXPECTED timeout|malformed|empty|unavailable|credential_file` | `[CODE]` |
| Snapshot `taken_at` | Wealthy Exile's `lastSynced`; mock/`poe1` keep the read time | `[CODE]`, `observation_time` test |
| Duplicate live read | if `lastSynced` is not newer than the stored snapshot, no row is written and the UI says `no new data from Wealthy Exile since <UTC>` | `[CODE]`, FakeClock test |
| UI clocks | `Wealthy Exile synced X ago · read Y ago`, plus `Sync re-reads Wealthy Exile's last sync` for the live source | `[CODE]`, UI test + snapshots |
| Real authenticated read by the app | **none yet** | `[UNVERIFIED]` |


---

## 8. M7.1 poe.ninja API update (2026-11-05)

Source: <https://poe.ninja/docs/api> `[OFFICIAL DOCS 2026-11-05]`. The supported public surface is
the economy endpoints only; builds/profiles remain closed. There is no versioning or SLA, and the
docs ask clients to cache (roughly 5 minutes, ETag), send a descriptive User-Agent, and not poll
faster than the data refreshes (PoE 1 ~15 min, PoE 2 ~1 h). Our client keeps the 5-minute
ETag/If-Modified-Since cache and descriptive UA; it is a single-user local app, not a proxy service.

### Endpoints implemented

| Endpoint | Games | Use |
|---|---|---|
| `/{game}/api/economy/leagues` | 1 + 2 | fallback when `--league` is absent |
| `/{game}/api/economy/exchange/current/overview?league=&type=` | 1 + 2 | currency rate + exchange values |
| `/{game}/api/economy/stash/current/item/overview?league=&type=` | 1 + 2 | unique/gem/map/etc. values |
| `/poe1/api/economy/stash/current/currency/overview?league=&type=` | **PoE 1 only** | fills currency/fragment names the exchange lacks |

The docs explicitly say the stash-currency endpoint is PoE 1 only; PoE 2 currency is served by the
exchange overview. We therefore do **not** call a PoE 2 stash-currency endpoint. `[OFFICIAL DOCS]`

### Category lists

The code now requests the full documented lists, not the earlier subset:

- PoE 1 exchange (18): `Currency, Fragment, Runegraft, AllflameEmber, Tattoo, Omen, DjinnCoin,
  Ducat, EnshroudingCrystal, DivinationCard, Artifact, Oil, DeliriumOrb, Scarab, Astrolabe, Fossil,
  Resonator, Essence`.
- PoE 1 items (28): `Wombgift, Corpse, Incubator, UniqueWeapon, UniqueArmour, UniqueAccessory,
  UniqueFlask, UniqueJewel, ForbiddenJewel, ShrineBelt, UniqueTincture, UniqueRelic, SkillGem,
  ImbuedGem, ClusterJewel, Map, BlightedMap, BlightRavagedMap, UniqueMap, ValdoMap, Invitation,
  Memory, IncursionTemple, ScryingOrb, BaseType, Flask, Beast, Vial`.
- PoE 2 exchange (14): `Currency, Fragments, Abyss, UncutGems, LineageSupportGems, Essences,
  SoulCores, Idols, Runes, Ritual, Expedition, Delirium, Breach, Verisium`.
- PoE 2 items (9): `UniqueWeapons, UniqueArmours, UniqueAccessories, UniqueFlasks, UniqueCharms,
  UniqueJewels, UniqueSanctumRelics, UniqueTablets, PrecursorTablets`.

### Value policy (why the stash-currency endpoint does not override)

M7.1 live same-minute check (`M7.1-live-market.txt`):

| Source | Divine Orb in chaos |
|---|---|
| Exchange overview | **411.2c** |
| Stash currency `chaosEquivalent` | **321.5c** |
| Stash currency `receive.value` | 388.0c |

If the stash `chaosEquivalent` replaced the exchange value while `chaos_per_divine` stayed at the
exchange 411.2c, a Divine Orb would display as **0.78d** instead of 1d and every divine total would
be understated. The provider therefore:

1. uses the exchange overview for `chaos_per_divine` and for any name it contains;
2. uses the PoE 1 stash-currency overview only as a fallback for currency/fragment names missing
   from the exchange;
3. uses PoE 1 item `chaosValue`, then `divineValue × chaos_per_divine`;
4. uses PoE 2 item `primaryValue × chaos_per_divine` only when `core.primary == "divine"`; if the
   primary is chaos, it uses `primaryValue` unchanged.

### Live smoke (2026-11-05)

```text
real poe1: chaos_per_divine=411.2 names=4910 in 2.58s
real poe2: chaos_per_divine=9.32  names=1072 in 1.28s
```

Both ran with a fresh temp cache and only poe.ninja (no credentials). The 90-day/live database is
not touched. `[LIVE 2026-11-05]`

---

## 9. M8 browser login investigation (2026-11-05)

Source tags: `[LIVE 2026-11-05]` = observed in this session with the commands shown in
`docs/evidence/M8-zen-login.md`. Cookie **values** were never printed or written to these notes.

### 9.1 Why CDP is not used

GGG's OAuth endpoint is behind Cloudflare:

```text
GET https://www.pathofexile.com/oauth/authorize?...  -> HTTP 403
cf-mitigated: challenge
server: cloudflare
```

With Chromium `156.0.8078.79`, both `--remote-debugging-port=0` and `--remote-debugging-pipe` made
`navigator.webdriver === true`, and the challenge stayed on “Just a moment… / Performing security
verification” for 65 s. Launching the same profile **without CDP** passed the challenge and reached
`https://www.pathofexile.com/login?redir=...` with `cf_clearance` present. We deliberately do **not**
patch `navigator.webdriver` or use stealth flags. `[LIVE 2026-11-05]`

A generated MV3 extension loaded into a dedicated profile could read HttpOnly cookies via
`chrome.cookies` and POST them to a loopback listener; that mechanism was verified with a local
HttpOnly test cookie. It is not used for the shipped path because the user's running Zen Browser is
the better fit. `[LIVE 2026-11-05]`

### 9.2 Zen Browser facts

- The browser wrapper is `/usr/bin/zen-browser` → `exec /opt/zen-browser-bin/zen-bin "$@"`.
  **`/usr/bin/zen` is the Zen Language Compiler, not the browser.** `[LIVE 2026-11-05]`
- `zen-browser --new-tab <url>` forwards to the already-running instance and exits 0; no new
  top-level browser process was created. `[LIVE 2026-11-05]`
- Active profile: `~/.zen/qbuay0mq.Default (release)`. It was identified by the `lock` symlink
  `192.168.0.14:+4014` (PID 4014 is the running Zen parent) and by `installs.ini`'s `Default=`.
  `profiles.ini` also contains a different profile marked `Default=1`, so the lock/installation
  default is the reliable signal. `[LIVE 2026-11-05]`
- `cookies.sqlite` is locked for direct SQLite reads while Zen runs
  (`database is locked`). Copying `cookies.sqlite` plus `cookies.sqlite-wal` (and `-shm` when
  present) into a private temp directory and reading the copy works. `[LIVE 2026-11-05]`

### 9.3 The real session cookie

Observed in the active Zen profile via a read-only copy; only name/attributes were selected:

| Field | Value |
|---|---|
| host | `wealthyexile.com` |
| name | **`session-Allflame-1`** |
| path | `/` |
| expiry | `1796236196081` ms → `2026-12-02T18:29:56Z` (persistent, not session-only) |
| isHttpOnly | `0` |
| isSecure | `0` |
| value length | 295 characters (value not recorded) |

This resolves the old `session` assumption: the site uses **per-league** session cookies named
`session-<league>-<n>`. The app therefore reads every `session` / `session-*` cookie for
`wealthyexile.com` and saves them as one complete Cookie header. The reference's `session` name is
outdated. `[LIVE 2026-11-05]`

The real end-to-end validation in this session:

```text
$ XDG_CONFIG_HOME=<temp> stash-tui --login-timeout 30 auth login
Opening a tab in Zen Browser…
Waiting for login in Zen (qbuay0mq.Default (release))…
Found a Wealthy Exile session — validating…
Session valid — saving…
Session saved to <temp>/stash-tui/wealthy-exile.cookie

$ ls -l <temp>/stash-tui/wealthy-exile.cookie
-rw------- ... 315 bytes
names: session-Allflame-1   value length: 295

# 61 seconds later, to honour the 60 s /stash read rule:
$ XDG_CONFIG_HOME=<temp> stash-tui auth check
OK lastSynced=2026-11-05T18:41:40Z tabs=9 items=528
```

The live login used the already-valid Zen session. A fresh GGG login (Cloudflare + credentials +
authorization) was not performed in this session; the user can run it with the tab that the login
flow opens. That path remains `[UNVERIFIED live]`. `[LIVE 2026-11-05]` for the existing-session path.

### 9.4 Fresh-login flow to verify manually

1. `stash-tui auth login` (or `L`, then `b` in the TUI).
2. A tab opens in the running Zen Browser at `https://wealthyexile.com/stash`.
3. Complete Cloudflare, GGG login/MFA, and Wealthy Exile authorization in Zen.
4. Wealthy Exile sets/refreshes a `session-*` cookie; the app validates it with one `GET /stash`.
5. Only after validation does the app write `wealthy-exile.cookie` (0600), replacing the old file
   atomically. The TUI then syncs from the already-read stash data.

### 9.5 Requests and politeness

- Browser login reads the Zen profile; it makes **no** HTTP request until it has a candidate cookie.
- The database copy is private (`0700` directory, `0600` files) and deleted immediately after the
  single query. The whole profile DB is copied transiently because the live file is locked, but the
  query selects only `wealthyexile.com` rows named `session`/`session-*`. GGG cookies are never
  selected or used.
- Validation is exactly one `GET https://wealthyexile.com/stash` through the existing provider with
  redirects disabled, no JS chunk download, no sync POST, and no database write.
- The login worker defaults to a **60 s** minimum interval between validation attempts (including
  retries after a transient failure and revalidation after an expired candidate). The TUI waits
  rather than making a second read too soon.
- The first post-login sync uses the validated `StashData` and does not call `/stash` again, so the
  60 s read interval is respected. It still fetches poe.ninja prices.
- The app never writes to Zen's profile and never closes the browser.

### 9.6 Live site-sync action (M8.1, 2026-11-05)

The stash page's own **Sync stash** button is a Next.js server action. The live page chunk
(`/_next/static/chunks/app/(routes)/stash/page-54987572b03a7803.js`) contains:

| Action | ID | Client call |
|---|---|---|
| `syncUser` | `7001717f091484e5b76feb4ef197a249d1d369972c` | `syncUser(priceThresholdPerStack, lastSynced, lastHourlySync)` |
| `queueFullSync` | `600202c31094d9542682a75170dbbe2a3989faf534` | `queueFullSync(lastSynced, lastHourlySync)` |
| `getQueuedSyncJobStatus` | `407da40c6500c44452d43dced4d999df0d9c8ba826` | `getQueuedSyncJobStatus(jobID)` |

The page chunk is referenced from the RSC flight payload as
`static/chunks/app/(routes)/stash/page-….js`; it is not in the initial `<script src>` list. Action
discovery must therefore collect `static/chunks/` as well as `/_next/static/chunks/`, and must
associate an id with its quoted label (several `createServerReference` calls are adjacent). `[LIVE 2026-11-05]`

`syncUser` request used:

```text
POST https://wealthyexile.com/stash
Accept: text/x-component
Content-Type: text/plain;charset=UTF-8
Next-Action: 7001717f091484e5b76feb4ef197a249d1d369972c
Origin/Referer: https://wealthyexile.com
Cookie: the saved Wealthy Exile session header

[1,"$D2026-11-05T19:35:10.000Z","$D2025-01-15T04:09:34.000Z"]
```

It returned HTTP 200 and `1:{"jobID":11150327,"snapshotID":11139171,"requestedTabs":9,
"failedTabCount":0,"startedAt":"$D2026-11-05T19:40:38.000Z",...}`. The inline sync completed within
the request. `[LIVE 2026-11-05]`

Limits observed:

- The account's `premiumTier` is `null`. `queueFullSync` returned
  `1:{"error":"Full stash sync requires Divine or Mirror premium."}`. The app therefore uses
  `syncUser` for this account.
- An early Rust attempt returned
  `1:{"error":"Hourly sync just happened 2 years ago."}`. This was our bug: the live RSC payload
  escapes quotes (`\"`), and the request body's timestamps ended with a trailing backslash. Fixing
  `find_string_after` to stop at `\` as well as `"` produced a clean body and a successful live TUI
  site sync. Genuine site errors are still surfaced verbatim (sanitized); the app never bypasses
  them. `[LIVE 2026-11-05]`
- The app locally enforces at least 5 minutes between site-sync POSTs (per process); the server's
  cooldown remains authoritative. It waits at least 60 seconds between `/stash` reads while waiting
  for a queued sync to advance `lastSynced`. `[LIVE 2026-11-05]`

**Re-checked 2026-11-09 against the public page chunk**
(`/_next/static/chunks/app/(routes)/stash/page-54987572b03a7803.js`): the file still defines
`syncUser = 7001717f…`, `queueFullSync = 600202c3…`, `getQueuedSyncJobStatus = 407da40c…`, and
`syncTabs = 6015f5ac…` in separate modules. The `Sync stash` button's primary `onClick` calls
`syncUser(priceThresholdPerStack, lastSynced, lastHourlySync)`; `queueFullSync` is used only in the
premium/over-tab-limit branch (`isPremium && tabs > limit`). The captured account has
`premiumTier = null`, so the TUI deliberately calls `syncUser` with the same three arguments. A
wiremock test now locks `Next-Action: <syncUser id>` and the exact `[threshold,"$D<lastSynced>","$D<lastHourlySync>"]`
body, so a regression to another action or argument shape fails in `make check`. `[LIVE 2026-11-09]`

Open limitation: if the account later becomes premium and tracks more tabs than the site's limit, the
website switches that button to `queueFullSync`; the TUI still calls `syncUser`. This does not affect
the current account and is recorded as an open item rather than guessed.

**Post-sync refresh is immediate (M8.7, 2026-11-09).** The action's `1:{...}` result contains
`snapshotID`. The website sets `?snapshotID=<id>` and refreshes immediately. The TUI now does the
same: after `syncUser`, it GETs `/stash?snapshotID=<id>` at once and parses that page. It no longer
waits 60 s before the first post-sync read. The 60 s interval remains for fallback polling (queued
syncs without a snapshot id, or if the snapshot reload fails). The wiremock test proves the inline
path bypasses a 3 s fallback delay and finishes in under 2 s. `[CODE 2026-11-09]`
