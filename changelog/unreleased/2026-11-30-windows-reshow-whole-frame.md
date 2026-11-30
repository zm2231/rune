- **A Windows window shown again draws and presents its first frame whole**, rather than only
  what changed since its last frame before the hide, so nothing on screen after a show depends on
  what the window showed before it. `RUNE_CLOAK_LOG=1` also logs every window's presents (whole,
  or how many rectangles), when the GPU finishes each, and each wait for the compositor to take
  a window's last frame.
