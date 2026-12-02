- **macOS: stepped loops, animated images and videos keep their rate when the system defers
  timers.** On a busy desktop macOS fired the run-loop timer a window sleeps on 30-50 ms late for an
  app it judges in the background, so a kit Spinner under `App::ambient_fps(30)` stepped about 12
  times a second. When the deadline the event loop sleeps until is a frame-pacing one (a loop's
  next step, an animated image's or video's next picture, a delayed animation's start), a strict
  dispatch timer now wakes the loop on time. App timers (`Tx::wake_after`) keep the system's
  coalescing.
