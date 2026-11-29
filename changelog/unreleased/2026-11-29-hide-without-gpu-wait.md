- **Hiding a window no longer stalls every window.** A window going out of sight gave back its
  GPU memory by waiting on the UI thread for the GPU to finish its last frames, which on a slow
  or software GPU froze every window of the app for over a second. It now polls for that work on
  later turns, as overlays already did, so other windows keep drawing and a timed re-show runs
  on time.
