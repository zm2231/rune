- **On a software GPU, an overlay's first text no longer holds every window on its device for
  seconds.** WARP compiles a pipeline the first time it draws with it, and the pass that fills
  glyph masks on the GPU took it about three seconds; an overlay sharing a window's device ran it
  on the window's queue, so the window drew nothing meanwhile. After a window's first present on
  a software adapter, Rune now draws one fill on a thread and wgpu device of its own (on Direct3D
  12, the same native device with a queue of its own), so the compiled pipeline is ready for every
  renderer in the process. Nothing waits for it: text that fills before it's done compiles the
  pipeline as before.
