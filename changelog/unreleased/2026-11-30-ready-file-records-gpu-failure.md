- **A launcher learns when an app fails before it's ready.** A window under `GpuLossPolicy::Terminal` whose
  GPU fails before its first frame never runs `on_ready`, so with `RUNE_READY_DIR` set the readiness file used
  never to appear and a launcher waited forever. The process now writes the same file as failed:
  `{"pid":123,"bundle_id":"com.example.app","failed_ms":412,"error":"the GPU device was lost","rune":"0.1.0"}`.
  Only the first of ready and failed is written, so a launcher stops at either and checks `error`. A failed
  file stays after the process exits, so the reason is there even when the app quit at once.
  `scripts/mac-app` fails the launch on such a receipt and restores the previous bundle.
