#!/usr/bin/env bash
# Run from the repository root: bash docs/evidence/m0-recon.sh
# Milestone 0 recon: re-runnable evidence capture. Read-only against external services.
set -uo pipefail
UA="stash-tui-recon/0.1 (+local Milestone-0 recon)"
OUT="$(mktemp -d)"
say() { printf '\n== %s ==\n' "$1"; }

say "toolchain"
rustc --version; cargo --version; node --version; git --version

say "reference repo pinned commit"
git -C reference/poe-flip-lab log -1 --format='%H %ci %s'
git -C reference/poe-flip-lab status --porcelain | head -5

say "reference parser unit tests (reference repo, not this app)"
( cd reference/poe-flip-lab && npm test 2>&1 | tail -8 )

say "poe.ninja PoE2 leagues"
curl -sS -H "User-Agent: $UA" 'https://poe.ninja/poe2/api/economy/leagues'; echo

say "poe.ninja PoE1 leagues"
curl -sS -H "User-Agent: $UA" 'https://poe.ninja/poe1/api/economy/leagues'; echo

say "poe.ninja PoE2 exchange Currency -> headers"
curl -sS -D - -o "$OUT/poe2_currency.json" -H "User-Agent: $UA" \
  --get --data-urlencode 'league=Forbidden Rites' --data-urlencode 'type=Currency' \
  'https://poe.ninja/poe2/api/economy/exchange/current/overview' \
  | grep -iE '^(HTTP/|content-type|cache-control|etag)' | tr -d '\r'

curl -sS -o "$OUT/poe1_exchange.json" -H "User-Agent: $UA" \
  --get --data-urlencode 'league=Allflame' --data-urlencode 'type=Currency' \
  'https://poe.ninja/poe1/api/economy/exchange/current/overview'
curl -sS -o "$OUT/poe1_stash_currency.json" -H "User-Agent: $UA" \
  --get --data-urlencode 'league=Allflame' --data-urlencode 'type=Currency' \
  'https://poe.ninja/poe1/api/economy/stash/current/currency/overview'
curl -sS -o "$OUT/poe2_uniques.json" -H "User-Agent: $UA" \
  --get --data-urlencode 'league=Forbidden Rites' --data-urlencode 'type=UniqueWeapons' \
  'https://poe.ninja/poe2/api/economy/stash/current/item/overview'
curl -sS -o "$OUT/poe1_gems.json" -H "User-Agent: $UA" \
  --get --data-urlencode 'league=Allflame' --data-urlencode 'type=SkillGem' \
  'https://poe.ninja/poe1/api/economy/stash/current/item/overview'
curl -sS -o "$OUT/poe1_uniques.json" -H "User-Agent: $UA" \
  --get --data-urlencode 'league=Allflame' --data-urlencode 'type=UniqueWeapon' \
  'https://poe.ninja/poe1/api/economy/stash/current/item/overview'
for t in Fragments UncutGems Runes; do
  curl -sS -o "$OUT/poe2_$t.json" -H "User-Agent: $UA" \
    --get --data-urlencode 'league=Forbidden Rites' --data-urlencode "type=$t" \
    'https://poe.ninja/poe2/api/economy/exchange/current/overview'
done

say "poe.ninja facts parsed from the responses above"
python3 - "$OUT" <<'PY'
import json, sys, os
out = sys.argv[1]
def load(name):
    with open(os.path.join(out, name)) as fh:
        return json.load(fh)

e2 = load("poe2_currency.json")
print(f"poe2 exchange: bytes={os.path.getsize(os.path.join(out,'poe2_currency.json'))} lines={len(e2['lines'])} top_level_items={len(e2['items'])}")
print(f"  core.primary={e2['core']['primary']!r} core.secondary={e2['core']['secondary']!r} core.rates={e2['core']['rates']}")
ln = {l['id']: l for l in e2['lines']}
print(f"  divine line: primaryValue={ln['divine']['primaryValue']} maxVolumeRate={ln['divine']['maxVolumeRate']} maxVolumeCurrency={ln['divine']['maxVolumeCurrency']}")
print(f"  chaos  line: primaryValue={ln['chaos']['primaryValue']}  maxVolumeRate={ln['chaos']['maxVolumeRate']}")

e1 = load("poe1_exchange.json")
ln = {l['id']: l for l in e1['lines']}
print(f"poe1 exchange: bytes={os.path.getsize(os.path.join(out,'poe1_exchange.json'))} lines={len(e1['lines'])} core.primary={e1['core']['primary']!r} core.rates={e1['core']['rates']}")
print(f"  divine line: primaryValue={ln['divine']['primaryValue']} maxVolumeRate={ln['divine']['maxVolumeRate']}")
print(f"  chaos  line: primaryValue={ln['chaos']['primaryValue']} maxVolumeRate={ln['chaos']['maxVolumeRate']}")

c1 = load("poe1_stash_currency.json")
print(f"poe1 stash currency: lines={len(c1['lines'])} divine.chaosEquivalent="
      f"{next(l['chaosEquivalent'] for l in c1['lines'] if l['currencyTypeName']=='Divine Orb')}")

u2 = load("poe2_uniques.json")
vals = sorted(l['primaryValue'] for l in u2['lines'])
print(f"poe2 item overview UniqueWeapons: lines={len(u2['lines'])} core.primary={u2['core']['primary']!r} core.rates={u2['core']['rates']}")
print(f"  primaryValue min={vals[0]} median={vals[len(vals)//2]} max={vals[-1]}")
top = max(u2['lines'], key=lambda l: l['primaryValue'])
print(f"  max outlier: name={top['name']!r} primaryValue={top['primaryValue']} listingCount={top['listingCount']}")
print(f"  line fields: {sorted(u2['lines'][0].keys())}")

u1 = load("poe1_uniques.json")
print(f"poe1 item overview UniqueWeapon: lines={len(u1['lines'])} keys={list(u1.keys())}")

for t in ("Fragments", "UncutGems", "Runes"):
    d = load(f"poe2_{t}.json")
    print(f"poe2 exchange {t}: lines={len(d['lines'])}")

g1 = load("poe1_gems.json")
g = next(l for l in g1['lines'] if l['name'] == 'Thunderstorm' and l['gemLevel'] == 20)
print(f"poe1 item overview SkillGem: lines={len(g1['lines'])} keys={list(g1.keys())}")
print(f"  Thunderstorm L20: gemQuality={g.get('gemQuality')} corrupted={g.get('corrupted')} chaosValue={g['chaosValue']} divineValue={g['divineValue']}")
PY

say "poe.ninja unknown type: HTTP status is 200 with empty lines"
code=$(curl -sS -o "$OUT/bogus.json" -w '%{http_code}' -H "User-Agent: $UA" \
  --get --data-urlencode 'league=Forbidden Rites' --data-urlencode 'type=Bogus' \
  'https://poe.ninja/poe2/api/economy/exchange/current/overview')
echo "http=$code body=$(cat "$OUT/bogus.json")"

say "Wealthy Exile: unauthenticated GET /stash"
curl -sS -D - -o /dev/null -H "User-Agent: $UA" 'https://wealthyexile.com/stash' \
  | grep -iE '^(HTTP/|location|content-type|cache-control)' | tr -d '\r' | cut -c1-220

say "Wealthy Exile: /login first redirect hop (auth entry point)"
curl -sS -D - -o /dev/null -H "User-Agent: $UA" 'https://wealthyexile.com/login' \
  | grep -iE '^(HTTP/|location)' | tr -d '\r' | cut -c1-200

say "Wealthy Exile: legacy /api/stash"
curl -sS -o /dev/null -w 'http=%{http_code}\n' -H "User-Agent: $UA" 'https://wealthyexile.com/api/stash'

say "Wealthy Exile: public routes on the home page"
curl -sS -H "User-Agent: $UA" 'https://wealthyexile.com/' | grep -oE 'href="/[^"]*"' | sort -u

say "poe.ninja PoE1 DivinationCard category naming"
curl -sS -H "User-Agent: $UA" \
  --get --data-urlencode 'league=Allflame' --data-urlencode 'type=DivinationCard' \
  'https://poe.ninja/poe1/api/economy/exchange/current/overview' \
  | python3 -c 'import json,sys; d=json.load(sys.stdin); print("lines",len(d["lines"]),"items[0]",{k:d["items"][0][k] for k in ("id","name","category")})'

say "checksums of the captured poe.ninja samples"
cd "$OUT" && sha256sum *.json && wc -c *.json | tail -1
