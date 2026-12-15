---
name: run-app
description: Start VOD2Clips to see a change working — the Svelte UI alone in the browser pane with dev mocks, or the full Tauri app. Use when asked to run, start, preview or screenshot the app.
---

# Run the app

- **UI only (default for UI changes):** `preview_start` with name `vite` (from `.claude/launch.json`, port 1420). Outside Tauri, `installDevMocks` in `app/src/` answers the Tauri commands with fake data, so every view renders without the Rust side or the Python core. Check the console for errors, then screenshot.
- **Full app:** `pnpm tauri dev`, run in the background. Needed for anything that goes through Rust commands, the sidecar or the tray. It builds Rust first (minutes on a cold cache). The window is a native app: look at it with computer use, not the browser pane.
- **Core only:** `uv run --project core vod2clips-core --help`, with fixtures from `.local-fixtures/`. Never download a VOD or call a real model (CLAUDE.md, rule 5).
- Windows-only behaviour (installer, updater, DaVinci Resolve, Premiere) can't be checked on the Mac: add it to the Windows test list instead of claiming it works.
