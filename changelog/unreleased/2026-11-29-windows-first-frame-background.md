- **A Windows window whose first frame is late shows its background colour, not white.** A
  window stays cloaked for up to a second waiting for its first frame, then shows anyway; until
  the frame lands, DWM drew it white. An opaque window now shows its own background (its root's
  fill, or the theme's background before the view is built), including in areas a resize exposes
  and after a light or dark switch, until its first frame covers it, so a window waiting on a
  slow GPU, such as WARP compiling shaders with the CPU painter turned off, shows the app's
  colour. Transparent windows show as before.
