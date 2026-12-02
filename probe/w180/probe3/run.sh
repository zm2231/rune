#!/bin/bash
# comment-checker-disable-file
# Run on Devin's Mac, logged in at the GUI, from a rune checkout at f7d953304 with probe3.patch
# applied (git apply probe3.patch; git checkout -- crates after).
# probe3.patch = probe2's stress rounds, plus a line for every winit CursorLeft the overlay gets,
# saying whether the pointer was over the panel then; RUNE_W180_OLD=1 turns the fix off.
# Runs 1-2: fix off (expect misses at gap 0, each after a leave with the pointer over the panel).
# Runs 3-4: fix on (expect 0/20 misses at both gaps).
set -u
out=${1:-w180-probe3}
mkdir -p "$out"
t="cargo test -p rune --features macos-background-cursor --test macos_overlay_cursor"
RUNE_GUI_TESTS=1 $t --no-run 2>&1 | tail -1
for i in 1 2 3 4; do
  if [ $i -le 2 ]; then old=1; else old=0; fi
  if [ $old = 1 ]; then
    env RUNE_GUI_TESTS=1 RUNE_W180_STRESS=20 RUNE_W180_OLD=1 $t > "$out/run-$i.log" 2>&1; rc=$?
  else
    env RUNE_GUI_TESTS=1 RUNE_W180_STRESS=20 $t > "$out/run-$i.log" 2>&1; rc=$?
  fi
  echo "run $i (fix $([ $old = 1 ] && echo off || echo on)) exit $rc"
  rg 'w180 gap .* ms:|failed|panicked' "$out/run-$i.log" | head -20
  echo "  leaves: $(rg -c 'w180 winit leave, pointer over the panel: true' "$out/run-$i.log" || echo 0) over the panel, $(rg -c 'w180 winit leave, pointer over the panel: false' "$out/run-$i.log" || echo 0) off it"
  rg 'w180 winit leave|w180 gap' "$out/run-$i.log" | rg -B3 'w180 gap 0 #[0-9]+: system' | head -24
done
