- **On macOS, spinners no longer wake the frame loop.** While an `El::cycle_dots` element (the kit
  `Spinner`) moves and nothing painted after it overlaps it, Core Animation draws its dots from
  layers above the window's content, each dot a keyframed opacity animation on the same wall-clock
  phase Rune uses, so a window whose only motion is spinners draws no frames. A spinner something
  covers goes back to Rune's drawing, from the frame the cover appears, until it's uncovered; so
  does one inside anything Rune composites as a layer (a fading parent, a page leaving with an
  opacity transition, rounded clips, rotation), which fades and clips with it. Reduced motion
  keeps the resting pose in Rune's paint, and other platforms are unchanged.
