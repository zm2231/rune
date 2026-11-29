- **A Windows window shows its background colour, not white, while a show waits for its
  frame.** A window stays cloaked for up to a second after each show waiting for a frame, then
  shows anyway; until a frame landed, DWM drew it white, and a CPU-painted window shown again
  waited out the whole second because only its first show came on screen with a frame. Every
  show now comes on screen with its first frame (CPU or GPU, copied whole for a CPU window shown
  again), and a show whose frame is late shows the window's own background (its root's fill, or
  the theme's before the view is built), including in areas a resize exposes and after a light
  or dark switch, until the frame covers it. Transparent windows show as before.
