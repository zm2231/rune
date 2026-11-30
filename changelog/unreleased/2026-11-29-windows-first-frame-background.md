- **A Windows window shows its background colour, not white, while a show waits for its
  frame.** A window stays cloaked for up to a second after each show waiting for a frame, then
  shows anyway; until a frame landed, DWM drew it white, and a CPU-painted window shown again
  waited out the whole second because only its first show came on screen with a frame. Every
  show now comes on screen with its first frame (CPU or GPU, copied whole for a CPU window shown
  again), and a show whose frame is late shows the colour that frame clears to (the root's fill,
  with the view built first if it hasn't been), including in areas a resize exposes and after a
  light or dark switch, until the frame covers it. A GPU frame drawn while cloaked keeps the
  window cloaked until the compositor reports it on screen, asking the GPU without waiting on it,
  so a device busy with another window's work no longer stalls every window. If the frame isn't
  on screen within 100 ms of finishing, or by the show's one-second deadline however long the GPU
  takes, the window shows its background; either way its next frame is drawn and presented whole,
  since the compositor may not show the one presented while cloaked.
  `RUNE_CLOAK_LOG=1` prints each step on stderr. Transparent windows show as before. Rune no
  longer imports `GetWindowSubclass`, so an app without a Common Controls 6 manifest starts.
