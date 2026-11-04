#!/usr/bin/env bash
# End-to-end smoke test.
# Milestone 1: drives the real binary through --dump, then through a PTY (no tmux in this
# environment) to prove the terminal is restored on quit and on panic.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --quiet
mkdir -p docs/evidence
out="docs/evidence/e2e-dump.txt"

./target/debug/stash-tui --source mock --dump >"$out"

grep -q "stash-tui dump" "$out"
grep -q "synthetic" "$out"
grep -q "Divine Orb" "$out"
grep -q "items across" "$out"
echo "e2e: dump ok ($(wc -l <"$out") lines in $out)"

if command -v python3 >/dev/null 2>&1; then
    python3 scripts/pty_smoke.py ./target/debug/stash-tui
else
    echo "e2e: python3 unavailable; PTY terminal-restore checks skipped" >&2
fi
