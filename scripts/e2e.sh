#!/usr/bin/env bash
# End-to-end smoke test.
#  1. dump + demo history against real SQLite files under target/
#  2. PTY terminal-restore check (quit and panic)
#  3. real tmux screen captures of the running app at 110x100 and 53x116
set -euo pipefail

# Never resolve the real user config/home while driving the binary.
export XDG_CONFIG_HOME="$(mktemp -d)"
export XDG_DATA_HOME="$(mktemp -d)"
export HOME="$(mktemp -d)"
export WEALTHYTUI_NO_UPDATE_CHECK=1
trap 'rm -rf "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$HOME"' EXIT
cd "$(dirname "$0")/.."

cargo build --quiet
mkdir -p docs/evidence
scratch="target/e2e"
rm -rf "$scratch"
mkdir -p "$scratch"
out="docs/evidence/e2e-dump.txt"
demo_out="docs/evidence/e2e-demo.txt"

./target/debug/wealthytui --source mock --db "$scratch/dump.sqlite3" --dump >"$out"
grep -q "wealthytui dump" "$out"
grep -q "synthetic" "$out"
grep -q "Divine Orb" "$out"
grep -q "database: " "$out"
grep -q "ranges:" "$out"
grep -q "items across" "$out"
echo "e2e: dump ok ($(wc -l <"$out") lines in $out)"

./target/debug/wealthytui --source mock --db "$scratch/demo.sqlite3" --demo-history 1d --dump >"$demo_out"
grep -q "49 snapshots" "$demo_out"
echo "e2e: demo history ok ($(grep -c snapshot "$demo_out") range lines in $demo_out)"

# M70: the screen source runs offline from the committed synthetic fixture.
screen_out="docs/evidence/M70-screen-dump.txt"
./target/debug/wealthytui --source screen --game poe2 \
    --screen-fixture tests/fixtures/screen/currency.png \
    --db "$scratch/screen.sqlite3" --dump >"$screen_out"
grep -q "source=screen" "$screen_out"
grep -q "items=37" "$screen_out"
grep -q "Currency" "$screen_out"
grep -q "ranges:" "$screen_out"
# A second sync of a different tab merges into the same snapshot and carries Currency forward.
./target/debug/wealthytui --source screen --game poe2 \
    --screen-fixture tests/fixtures/screen/essence.png \
    --db "$scratch/screen.sqlite3" --dump >>"$screen_out"
grep -q "items across 2 tabs" "$screen_out"
grep -q "Essence" "$screen_out"
echo "e2e: screen dump ok ($(wc -l <"$screen_out") lines in $screen_out)"

if command -v python3 >/dev/null 2>&1; then
    python3 scripts/pty_smoke.py ./target/debug/wealthytui
    python3 scripts/login_sigint.py ./target/debug/wealthytui
else
    echo "e2e: python3 unavailable; PTY terminal-restore checks skipped" >&2
fi

capture_tmux() {
    local name="$1" width="$2" height="$3" args="$4" destination="$5"
    tmux kill-session -t "$name" 2>/dev/null || true
    # Run the binary directly so a slow login shell (fastfetch etc.) cannot eat the capture.
    tmux new-session -d -s "$name" -x "$width" -y "$height" \
        "exec $PWD/target/debug/wealthytui --no-icons $args"
    tmux set-option -t "$name" status off
    local tries=0
    while [ "$tries" -lt 40 ]; do
        tmux capture-pane -p -t "$name" >"$destination"
        if grep -q "Wealth" "$destination" && grep -q "Breakdown" "$destination"; then
            break
        fi
        tries=$((tries + 1))
        sleep 0.25
    done
    tmux capture-pane -p -t "$name" >"$destination"
    grep -q "Wealth" "$destination"
    grep -q "Breakdown" "$destination"
    grep -q "WealthyTUI" "$destination"
    local lines
    lines=$(wc -l <"$destination")
    echo "e2e: tmux ${width}x${height} capture ok ($lines lines in $destination)"
    tmux send-keys -t "$name" q
    sleep 0.2
    tmux kill-session -t "$name" 2>/dev/null || true
}

if command -v tmux >/dev/null 2>&1; then
    capture_tmux stash-e2e-mock "110" "100" \
        "--source mock --db target/e2e/tmux-mock.sqlite3 --demo-history 30d" \
        "docs/evidence/M3-tmux-mock-110x100.txt"
    capture_tmux stash-e2e-mock-narrow "53" "116" \
        "--source mock --db target/e2e/tmux-mock.sqlite3 --demo-history 30d" \
        "docs/evidence/M3-tmux-mock-53x116.txt"
    capture_tmux stash-e2e-fixture "110" "100" \
        "--source poe1 --game poe1 --db target/e2e/tmux-fixture.sqlite3" \
        "docs/evidence/M3-tmux-fixture-110x100.txt"

    # M70: the screen source in the TUI, driven by the synthetic fixture and a manual `s`.
    tmux kill-session -t stash-e2e-screen 2>/dev/null || true
    tmux new-session -d -s stash-e2e-screen -x 110 -y 100 \
        "exec $PWD/target/debug/wealthytui --no-icons --source screen --game poe2 --screen-fixture $PWD/tests/fixtures/screen/currency.png --db $PWD/target/e2e/tmux-screen.sqlite3"
    tmux set-option -t stash-e2e-screen status off
    sleep 1
    tmux send-keys -t stash-e2e-screen s
    screen_capture="docs/evidence/M70-screen-110x100.txt"
    screen_tries=0
    while [ "$screen_tries" -lt 60 ]; do
        tmux capture-pane -p -t stash-e2e-screen >"$screen_capture"
        if grep -q "Items 37" "$screen_capture"; then
            break
        fi
        screen_tries=$((screen_tries + 1))
        sleep 0.5
    done
    tmux capture-pane -p -t stash-e2e-screen >"$screen_capture"
    grep -qE "WealthyTUI|Synced just now" "$screen_capture"
    grep -q "Items 37" "$screen_capture"
    grep -q "Currency" "$screen_capture"
    echo "e2e: screen 110x100 capture ok ($(wc -l <"$screen_capture") lines in $screen_capture)"
    tmux send-keys -t stash-e2e-screen q
    sleep 0.2
    tmux kill-session -t stash-e2e-screen 2>/dev/null || true

    # M4: real SGR mouse clicks and wheel scrolling.
    tmux kill-session -t stash-e2e-m4 2>/dev/null || true
    tmux new-session -d -s stash-e2e-m4 -x 110 -y 100 \
        "exec $PWD/target/debug/wealthytui --source mock --db $PWD/target/e2e/tmux-m4.sqlite3 --demo-history 30d"
    tmux set-option -t stash-e2e-m4 status off
    if ! python3 scripts/tmux_m4.py stash-e2e-m4 docs/evidence; then
        tmux kill-session -t stash-e2e-m4 2>/dev/null || true
        exit 1
    fi
    tmux kill-session -t stash-e2e-m4 2>/dev/null || true

    # M4.1: checkbox/search/filters/drill-in before+after captures with diffs.
    tmux kill-session -t stash-e2e-m41 2>/dev/null || true
    tmux new-session -d -s stash-e2e-m41 -x 110 -y 100 \
        "exec $PWD/target/debug/wealthytui --source mock --db $PWD/target/e2e/tmux-m41.sqlite3 --demo-history 30d"
    tmux set-option -t stash-e2e-m41 status off
    if ! python3 scripts/tmux_m4_1.py stash-e2e-m41 docs/evidence; then
        tmux kill-session -t stash-e2e-m41 2>/dev/null || true
        exit 1
    fi
    tmux kill-session -t stash-e2e-m41 2>/dev/null || true

    # M25: right-click an item row and prove the price-history popup loads, closes and fits 53x116.
    tmux kill-session -t stash-e2e-history 2>/dev/null || true
    tmux new-session -d -s stash-e2e-history -x 110 -y 100 \
        "exec $PWD/target/debug/wealthytui --no-icons --source mock --db $PWD/target/e2e/tmux-history.sqlite3 --demo-history 30d"
    tmux set-option -t stash-e2e-history status off
    if ! python3 scripts/tmux_history.py stash-e2e-history docs/evidence; then
        tmux kill-session -t stash-e2e-history 2>/dev/null || true
        exit 1
    fi
    tmux kill-session -t stash-e2e-history 2>/dev/null || true

    # M28/M35/M36: the regex builder against an explicit local data folder.
    mkdir -p target/e2e/regex-data
    cp tests/fixtures/tablets/poe2re_tablets_synthetic.json target/e2e/regex-data/tablet.json
    cp tests/fixtures/tablets/poe2re_waystones_synthetic.json target/e2e/regex-data/waystone.json
    tmux kill-session -t stash-e2e-tablets 2>/dev/null || true
    tmux new-session -d -s stash-e2e-tablets -x 110 -y 100 \
        "exec $PWD/target/debug/wealthytui --no-icons --source mock --game poe2 --regex-data $PWD/target/e2e/regex-data --db $PWD/target/e2e/tmux-tablets.sqlite3 --demo-history 30d"
    tmux set-option -t stash-e2e-tablets status off
    if ! python3 scripts/tmux_tablets.py stash-e2e-tablets docs/evidence; then
        tmux kill-session -t stash-e2e-tablets 2>/dev/null || true
        exit 1
    fi
    tmux kill-session -t stash-e2e-tablets 2>/dev/null || true

    # M43: PoE 1 Vendor/Gems/Map-mod pages against an explicit local folder.
    mkdir -p target/e2e/regex-data-poe1/poe1
    cp tests/fixtures/tablets/poe1re_gems_synthetic.json target/e2e/regex-data-poe1/poe1/gems.json
    cp tests/fixtures/tablets/poe1re_maps_synthetic.json target/e2e/regex-data-poe1/poe1/maps.json
    tmux kill-session -t stash-e2e-poe1 2>/dev/null || true
    tmux new-session -d -s stash-e2e-poe1 -x 110 -y 100 \
        "exec $PWD/target/debug/wealthytui --no-icons --source poe1 --game poe1 --regex-data $PWD/target/e2e/regex-data-poe1 --db $PWD/target/e2e/tmux-poe1.sqlite3"
    tmux set-option -t stash-e2e-poe1 status off
    if ! python3 scripts/tmux_poe1_regex.py stash-e2e-poe1 docs/evidence; then
        tmux kill-session -t stash-e2e-poe1 2>/dev/null || true
        exit 1
    fi
    tmux kill-session -t stash-e2e-poe1 2>/dev/null || true

    # M67: the user's default 116x50 terminal, where the map filters use two columns.
    tmux kill-session -t stash-e2e-poe1-default 2>/dev/null || true
    tmux new-session -d -s stash-e2e-poe1-default -x 116 -y 50 \
        "exec $PWD/target/debug/wealthytui --no-icons --source poe1 --game poe1 --regex-data $PWD/target/e2e/regex-data-poe1 --db $PWD/target/e2e/tmux-poe1-default.sqlite3"
    tmux set-option -t stash-e2e-poe1-default status off
    if ! python3 scripts/tmux_regex_default.py stash-e2e-poe1-default docs/evidence; then
        tmux kill-session -t stash-e2e-poe1-default 2>/dev/null || true
        exit 1
    fi
    tmux kill-session -t stash-e2e-poe1-default 2>/dev/null || true

    # M68: the PoE 2 Tablets/Waystones/Vendor pages at the same 116x50 terminal.
    tmux kill-session -t stash-e2e-poe2-default 2>/dev/null || true
    tmux new-session -d -s stash-e2e-poe2-default -x 116 -y 50 \
        "exec $PWD/target/debug/wealthytui --no-icons --source mock --game poe2 --regex-data $PWD/target/e2e/regex-data --db $PWD/target/e2e/tmux-poe2-default.sqlite3 --demo-history 30d"
    tmux set-option -t stash-e2e-poe2-default status off
    if ! python3 scripts/tmux_poe2_regex_default.py stash-e2e-poe2-default docs/evidence; then
        tmux kill-session -t stash-e2e-poe2-default 2>/dev/null || true
        exit 1
    fi
    tmux kill-session -t stash-e2e-poe2-default 2>/dev/null || true

    # M5: every injected fault shows a readable error while keeping the last good data.
    if ! python3 scripts/tmux_faults.py docs/evidence "$PWD/target/debug/wealthytui"; then
        exit 1
    fi
else
    echo "e2e: tmux unavailable; real screen captures skipped" >&2
fi
