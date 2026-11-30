- **Keyed timers: `Tx::wake_at_for(key, due)` and `Tx::wake_after_for(key, delay)`.** Unkeyed
  wakes stack: each one fires once. A `poll` that re-armed one timer to a slightly different time
  on every run therefore left every old deadline armed, and each one still woke the window and ran
  `poll`. Asking again with the same key now replaces that timer's pending deadline, so only the
  latest fires. A key is any hashable value and belongs to the window. A keyed timer asked for once
  when it is armed still fires on later polls that ask nothing, and an infinite `due` cancels it.
  Debug builds' warnings about a poll that re-asks its wake or moves its `wake_at` on every run
  ignore keyed wakes. `wake_at` and `wake_after` behave as before.
