#!/bin/bash
# comment-checker-disable-file
# Run on Devin's Mac, logged in at the GUI, from a rune checkout at 3fa29c954 with probe4.patch
# applied (git apply probe4.patch; git checkout -- crates after).
# probe4.patch = probe2's stress rounds, plus a line for every winit CursorLeft: off the panel, or
# over its frame with whether the leave holds, the window under the pointer, whether that window
# is above the panel, whether the panel ignores mouse events, and the samples' last reading.
# RUNE_W180_OLD=1 turns the fix off (every leave lands).
# Runs 1-2: fix off (expect misses at gap 0). Runs 3-6: fix on (expect 0/20 at both gaps).
set -u
out=${1:-w180-probe4}
mkdir -p "$out"
t="cargo test -p rune --features macos-background-cursor --test macos_overlay_cursor"
RUNE_GUI_TESTS=1 $t --no-run 2>&1 | tail -1
for i in 1 2 3 4 5 6; do
  if [ $i -le 2 ]; then
    env RUNE_GUI_TESTS=1 RUNE_W180_STRESS=20 RUNE_W180_OLD=1 $t > "$out/run-$i.log" 2>&1; rc=$?; fix=off
  else
    env RUNE_GUI_TESTS=1 RUNE_W180_STRESS=20 $t > "$out/run-$i.log" 2>&1; rc=$?; fix=on
  fi
  echo "run $i (fix $fix) exit $rc"
  rg 'w180 gap .* ms:|failed|panicked' "$out/run-$i.log" | head -20
  echo "  leaves off the panel: $(rg -c 'w180 winit leave off the panel' "$out/run-$i.log" || echo 0); over its frame, held: $(rg -c 'holds true' "$out/run-$i.log" || echo 0), dropped: $(rg -c 'holds false' "$out/run-$i.log" || echo 0)"
  echo "  over its frame, dropped with a window other than the panel under the pointer: $(sed -nE 's/.*holds false, window under the pointer (-?[0-9]+) \(panel ([0-9]+),.*/\1 \2/p' "$out/run-$i.log" | awk '$1 != $2' | wc -l | tr -d ' ')"
  rg 'w180 winit leave|w180 gap 0 #[0-9]+: system' "$out/run-$i.log" | rg -B3 'w180 gap 0 #[0-9]+: system' | head -24
done
