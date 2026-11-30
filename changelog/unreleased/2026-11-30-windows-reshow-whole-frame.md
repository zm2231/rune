- **A Windows window shown again no longer comes up partly white.** Its first frame after the
  show presented only what had changed since the frame before the hide, but the compositor
  doesn't keep what a hidden window showed, so the rest of the window stayed white until a later
  frame drew it whole. The first frame of every show is now drawn and presented whole.
  `RUNE_CLOAK_LOG=1` also logs every window's presents (whole, or how many rectangles), when the
  GPU finishes each, and each wait for the compositor to take a window's last frame.
