- **On a Windows machine with only a software GPU, a window opened beside another no longer stalls
  the app for half a second.** A window that opened on the CPU renderer and then moved to the GPU
  made a WARP device of its own, and its first GPU frame on that fresh device held every window's
  frames: about 0.5 s with a compositor, against about 0.1 s on the device the other windows
  already use. With no hardware adapter it now builds on that live device, as it does with a
  pinned adapter.
  The device is shared when it has every feature the window asks for that its adapter offers, so
  a compositor asking for one the adapter lacks no longer makes the
  window build a second device on the same adapter, with a pinned adapter too.
