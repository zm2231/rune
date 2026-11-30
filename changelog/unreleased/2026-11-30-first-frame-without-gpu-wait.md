- **A window's first frame no longer stops the app until the GPU finishes it.** Windows, Linux
  and a hidden macOS launcher waited on the UI thread for the GPU to finish each new window's
  first frame. The device is shared, so on a software adapter the wait took as long as every
  window's queued work, and the app's windows froze at launch. The window now asks the GPU
  without waiting: the GPU's completion wakes it, and it also asks every few milliseconds and
  then less often in case nothing polled the device, while it keeps handling input and frames.
  `WindowHandle::is_ready`, `on_ready` and the accessibility adapter that starts after the
  first frame still wait until the GPU has finished it, and so does the `RUNE_READY_DIR` file:
  `on_ready`'s one-second fallback is for a window with no frame at all, not for one whose frame
  the GPU is still finishing.
