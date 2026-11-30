- **A second Windows window on a pinned software GPU no longer freezes the app while it opens.**
  With `WGPU_ADAPTER_NAME` pinned to a software adapter (WARP), an opaque window opened while
  another already drew with that device built its renderer on the UI thread, so every window
  stopped while its shaders compiled. It now opens on the CPU renderer, shows its first frame at
  once, and builds its renderer on the same device in the background before handing over, as the
  app's first window does.
