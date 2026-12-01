- **`SurfaceCounts` says what woke the event loop.** Besides `turns` and `wakes` (a deadline or
  poll), each turn now counts under the first thing that reached the surface's host in it:
  `input_turns`, `redraw_turns`, `window_turns`, `tick_turns` (a display tick), `wake_turns`
  (another Rune wake), `device_turns` (raw mouse motion), or `empty_turns` when nothing did, the OS
  having woken the loop for a source it handles itself. An idle window that keeps turning shows
  here which kind of wake to look for.
