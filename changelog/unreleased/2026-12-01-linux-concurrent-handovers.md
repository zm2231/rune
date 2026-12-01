- **On Linux, windows that open on the CPU renderer together all reach the GPU.** When two
  windows started their move to the GPU at the same moment, as an app's windows do at launch, one
  could read the device the other was still drawing its first frame with as none, report "no GPU
  gave a device", and stay on the CPU renderer for 30 seconds before trying again. Now one
  hand-over makes the device and a hand-over started meanwhile waits for it and builds on it, and
  a hand-over started while the app already draws with a device builds on that one, unless it is
  a software device and a hardware adapter is there. Under llvmpipe the second of two windows now
  reaches the GPU about 0.5 s after launch instead of about 30 s.
