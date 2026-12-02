- **Stepped loops keep their rate when their wakes run late.** A spinner, `Cycle` or stepped
  rotation scheduled each next step a period after the moment its step ran, so every bit of
  timer or event-loop latency was added to every period: under `App::ambient_fps(30)` a loop
  whose wakes ran 5 ms late stepped at 26 a second. The next step now lands a period after the
  one it answers while that step ran within half a period of it, and starts over from the step
  when it ran later, so a late wake never brings two steps close together.
