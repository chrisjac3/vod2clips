# 0007 Process control and the platform abstraction

- Status: Accepted
- Date: 2026-12-09

## Decision
- Rust spawns the core with `tokio::process::Command` (not the Tauri shell plugin), so the frontend gets no general process capability. Only the backend can start the core and the known tools, with fixed program paths from the runtime manifest.
- On Windows the child is assigned to a Job Object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`; it is created suspended (`CREATE_SUSPENDED`), assigned, then resumed, so grandchildren (ffmpeg, TwitchDownloaderCLI, claude) are always inside the job. Stop: first a graceful `cancel` line on stdin (core finishes the current atomic file write and exits), after 5 s `TerminateJobObject`. Closing the app closes the job handle.
- Resume works like today: `vod.part.mp4` plus the complete-leftover check; selection and transcript are cached per VOD.
- Keep-awake: `SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED)` from the Rust side while a job runs (the core's own call is removed so the app owns it).
- Trait `Platform` (Rust) with: `kill_tree`, `keep_awake` guard, `credential_store`, `schedule` (Task Scheduler / autostart), `paths` (config, data, runtime, videos), `open_terminal`, `reveal_in_file_manager`. Windows implementation first; other OS get `unimplemented` stubs that compile.
- Python keeps per-VOD locks (`msvcrt` / `fcntl`) behind `vod2clips_core.platform`.

## Consequences
- No orphaned ffmpeg after a crash of the app.
