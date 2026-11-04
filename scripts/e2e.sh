#!/usr/bin/env bash
# End-to-end smoke test.
# M2: dump + demo history against real SQLite files under target/, then the PTY terminal-restore
# check (tmux is not installed here; the user will install it for M3 captures).
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --quiet
mkdir -p docs/evidence
scratch="target/e2e"
rm -rf "$scratch"
mkdir -p "$scratch"
out="docs/evidence/e2e-dump.txt"
demo_out="docs/evidence/e2e-demo.txt"

./target/debug/stash-tui --source mock --db "$scratch/dump.sqlite3" --dump >"$out"
grep -q "stash-tui dump" "$out"
grep -q "synthetic" "$out"
grep -q "Divine Orb" "$out"
grep -q "database: " "$out"
grep -q "ranges:" "$out"
grep -q "items across" "$out"
echo "e2e: dump ok ($(wc -l <"$out") lines in $out)"

./target/debug/stash-tui --source mock --db "$scratch/demo.sqlite3" --demo-history 1d --dump >"$demo_out"
grep -q "49 snapshots" "$demo_out"
echo "e2e: demo history ok ($(grep -c snapshot "$demo_out") range lines in $demo_out)"

if command -v python3 >/dev/null 2>&1; then
    python3 scripts/pty_smoke.py ./target/debug/stash-tui
else
    echo "e2e: python3 unavailable; PTY terminal-restore checks skipped" >&2
fi
