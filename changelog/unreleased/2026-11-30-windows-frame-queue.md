- **Windows windows no longer fall seconds behind on a slow GPU.** A window whose swap chain
  still held a frame the compositor hadn't taken waited at most 100 ms for room, then drew its
  next frame anyway. On a GPU slower than that (WARP in a VM, a busy integrated GPU), each window
  added a frame every 100 ms whether or not the last one was done, and the shared queue grew
  until every window's frames, and a re-shown window's first frame, reached the screen a second
  or more late. A window or overlay now draws its next frame only once the compositor took the
  last one, or the wait gave up after the GPU finished it (a swap chain made again or lost).
