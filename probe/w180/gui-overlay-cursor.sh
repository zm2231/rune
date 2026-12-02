#!/bin/bash
# comment-checker-disable-file
# Run on Devin's Mac, logged in at the GUI, from a rune checkout at ios-all 6cb07824f.
# Runs macos_overlay_cursor N times (default 10), keeping each run's full stdout+stderr, and
# reports the panic line of every failed run plus any helper left running afterwards.
set -u
n=${1:-10}
out=${2:-w180-logs}
mkdir -p "$out"
RUNE_GUI_TESTS=1 cargo test -p rune --features macos-background-cursor --test macos_overlay_cursor --no-run 2>&1 | tail -1
for i in $(seq "$n"); do
  s=$(python3 -c 'import time; print(time.time())')
  RUNE_GUI_TESTS=1 cargo test -p rune --features macos-background-cursor --test macos_overlay_cursor \
    > "$out/run-$i.log" 2>&1; rc=$?
  e=$(python3 -c 'import time; print(time.time())')
  left=$(pgrep -f 'macos_overlay_cursor-' | tr '\n' ' ')
  echo "run $i exit $rc in $(python3 -c "print(f'{$e-$s:.2f}')") s; left running: ${left:-none}"
  if [ $rc -ne 0 ]; then rg -n -A2 'panicked|failed|timed out|stalled|timeout' "$out/run-$i.log" | head -12; fi
  pkill -f 'macos_overlay_cursor-' 2>/dev/null
  sleep 1
done
