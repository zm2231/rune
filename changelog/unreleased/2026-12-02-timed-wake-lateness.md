- **`SurfaceCounts` says how late timed wakes fire.** `timed_wakes` counts the deadline turns
  whose deadline was still ahead when the loop slept, and `timed_late_us` sums how long after it
  each began, so a stepped loop that steps slower than it asked shows whether the OS fired its
  timer late. `examples/spinner-cost` reports the mean as `timed_late_ms`, and
  `scripts/bench-spinner.py` adds `paint-N-30` and `paint-N-60`: kit Spinners under linear
  blending, which keeps them in Rune's paint on macOS rather than Core Animation.
