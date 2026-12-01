- **`try_run` returns a failed headless run as an error instead of exiting.** `App::try_run`,
  `try_run_windows_with` and `try_run_windows_with_args` used to exit the process with status 2
  when a tooling run failed: a bad `--size` or other argument, an output file it couldn't write, a
  frame it couldn't read back. They now return the message as `Err`, so a test binary that runs
  several headless renders reports the failing test instead of stopping with no test named. `run`
  and the other entry points without `try_` still print the error and exit 2.
