- **An app's windows and overlays keep sharing a GPU device whichever of them closes.** Rune
  offered a new window or overlay only the device the last one made, so when that one closed and
  released its GPU, a window opened next made a device of its own though others still drew with
  one; now every device a live surface draws with is offered, the first made first.
