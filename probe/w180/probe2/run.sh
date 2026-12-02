#!/bin/bash
# comment-checker-disable-file
# Run on Devin's Mac, logged in at the GUI, from a rune checkout at d547530a4 with stress.patch
# applied (git apply stress.patch; git checkout -- crates/rune/tests/macos_overlay_cursor.rs after).
# Each run does the test's normal checks, then 20 rounds of: pointer on the card, warp away and
# straight back (gap 0 ms), then the same with 150 ms away. A round that never shows the open hand
# again within 1 s prints the system cursor, AppKit's own current cursor and the pointer.
# Run 3 also traces the overlay's pointer samples (RUNE_OVERLAY_TRACE_INPUT).
set -u
out=${1:-w180-probe2}
mkdir -p "$out"
t="cargo test -p rune --features macos-background-cursor --test macos_overlay_cursor"
RUNE_GUI_TESTS=1 $t --no-run 2>&1 | tail -1
for i in 1 2 3; do
  if [ $i = 3 ]; then trace=1; else trace=; fi
  RUNE_GUI_TESTS=1 RUNE_W180_STRESS=20 ${trace:+RUNE_OVERLAY_TRACE_INPUT=1} $t > "$out/run-$i.log" 2>&1; rc=$?
  echo "run $i exit $rc"
  rg 'w180 gap|failed|panicked' "$out/run-$i.log" | rg -v 'overlay-input' | head -50
done
