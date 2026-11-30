- **An app's windows and overlays keep sharing a GPU device whichever of them closes.** Rune
  offered a new window or overlay only the device the last one made, so when that one closed and
  released its GPU, a window opened next made a device of its own though others still drew with
  one; now every device a live surface draws with is offered, the first made first. On Windows,
  windows that hand over from the CPU renderer at the same moment, as an app's windows do at
  launch, build on one device: a hand-over started while another is making its device waits for
  it, where the adapter is pinned or the machine has only a software GPU.
