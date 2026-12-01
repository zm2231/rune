- **Windows that share a GPU device all reach the GPU.** wgpu refuses to configure a swap chain
  when another thread's submission lands while it waits for the device to go idle. On Windows a
  second window moving to the GPU at launch could configure while the first drew its first GPU
  frame on the same device, be refused, and stay on the CPU renderer for 30 seconds. Now a
  configure refused that way is made again, and each "stays on the CPU renderer" line names its
  window.
