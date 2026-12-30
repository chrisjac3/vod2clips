# VOD2Clips architecture

VOD2Clips is a Windows desktop app that drives a Python pipeline. The pipeline turns
Twitch past broadcasts into vertical short clips. This document is the overview. Decisions
and their reasons live in [`docs/adr/`](adr/).

## Components

```
┌───────────────────────────── VOD2Clips.exe (Tauri 2) ─────────────────────────────┐
│                                                                                    │
│  WebView2 (Svelte 5 + TS)          Rust backend (tokio)                            │
│  ┌──────────────────────┐  IPC     ┌──────────────────────────────────────────┐    │
│  │ Dashboard · VODs ·   │◄────────►│ commands  ─ config (schema + migrations) │    │
│  │ Clips · Assets ·     │  events  │           ─ state DB (rusqlite)          │    │
│  │ Settings · Logs ·    │ (≤10/s)  │           ─ twitch (device flow, keyring)│    │
│  │ Wizard               │          │           ─ claude CLI status            │    │
│  └──────────────────────┘          │           ─ runtime/tools installer      │    │
│                                    │ sidecar   ─ spawn · Job Object · NDJSON  │    │
│                                    │ platform  ─ trait: kill tree, keep awake,│    │
│                                    │             credentials, schedule, paths │    │
│                                    └──────────────┬───────────────────────────┘    │
└───────────────────────────────────────────────────┼────────────────────────────────┘
                                                    │ stdin: job JSON / config path
                                                    │ stdout: NDJSON events (protocol v1)
                                     ┌──────────────▼──────────────┐
                                     │ python -m vod2clips_core    │  %LOCALAPPDATA%\VOD2Clips\runtime
                                     │  twitch · analyze ·         │  (uv-managed Python 3.12)
                                     │  transcribe · highlights ·  │
                                     │  facecam · render · resolve │
                                     └──┬──────┬──────┬──────┬─────┘
                                        │      │      │      │   child processes (same Job Object)
                                  TwitchDownloaderCLI ffmpeg claude -p  yt-dlp (in-process)
```

## Repository layout (target)

| Path | Content |
|---|---|
| `app/` | Svelte 5 frontend (Vite, TS strict, Tailwind 4, Lucide, i18n de/en) |
| `src-tauri/` | Rust backend, Tauri config, capabilities |
| `core/` | Python package `vod2clips_core`, `pyproject.toml`, `uv.lock`, tests |
| `protocol/` | JSON Schema of the sidecar protocol, shared fixtures |
| `docs/` | this file, ADRs, research notes |
| `.github/` | CI, release, dependabot, issue forms, PR template |
| `.local-fixtures/` | git-ignored real data for local testing |

## Pipeline stages (unchanged from the existing pipeline)

1. List VODs: yt-dlp, `filter=archives` only; skip VODs that are still live or ended < 30 min ago.
2. Download chat and video: TwitchDownloaderCLI; resumable via `vod.part.mp4` and the complete-leftover check. With `download_audio_only` (the default, #160) only the audio rendition is downloaded (`audio.m4a`, about 300 MB for a 3-hour VOD instead of about 10 GB). Steps 3 to 6 need only the audio, and step 7 renders every clip from a download of its own section (as for a deleted VOD, see step 8). A `vod.mp4` from an earlier run is still used.
3. Audio extraction (16 kHz mono WAV, memory-mapped), loudness per second, chat score (regex reactions, 6 s chat delay), candidate windows, "heat" minutes.
4. Transcription: faster-whisper `large-v3-turbo` on CUDA (full VOD) or `small` int8 on CPU (candidates only), word timestamps.
5. Selection: `claude -p --output-format json --tools "" --strict-mcp-config --disable-slash-commands --permission-mode dontAsk --no-session-persistence --max-turns 1` (no tools, MCP servers or skills, #342); normalization to word boundaries; fill-up from signal peaks; clips that then have no hook get one from a single further AI call (#502); if the AI fails at the selection, the VOD stays open and no further VODs start. `ai.provider` can choose the user's Codex CLI or a local model server instead (#130, ADR 0010).
6. Facecam: YuNet, Haar cascade as fallback, activity map for overlay edges, inset fix, fullcam / split / blur segments.
7. Render: ffmpeg 1080×1920, ASS subtitles (word highlight), rounded hook PNG, brand overlay in split layout only, denoise, loudnorm −14 LUFS; second pass adds music (−30 LUFS, sidechain ducking) and SFX. Both versions per clip.
8. Resolve package per clip plus import script; per-VOD lock; delete video, audio and WAV at the end when `keep_vod` is false. Rendering single clips again (`--clips`) after that downloads only each clip's section plus 2 s (`twitch.download_section`, #128); transcript and selection are kept.

The port into `core/` changes configuration and output plumbing only. Behaviour changes need
their own issue and are called out in the PR.

## Data locations

| What | Where |
|---|---|
| Settings | `%APPDATA%\VOD2Clips\config.json` (versioned, validated, migrated) |
| Working data (VODs, transcripts, selections, locks) | `%LOCALAPPDATA%\VOD2Clips\data` |
| Python runtime, tools, models | `%LOCALAPPDATA%\VOD2Clips\runtime`, `…\tools`, `…\models` |
| User assets (music, SFX, overlay, fonts, endcard) | `%LOCALAPPDATA%\VOD2Clips\assets` |
| VOD status, token usage | `%LOCALAPPDATA%\VOD2Clips\state.db` (SQLite) |
| Style references (profiles, notes and small pictures, no videos) | `%LOCALAPPDATA%\VOD2Clips\references.json`, `references\` |
| Logs | `%LOCALAPPDATA%\VOD2Clips\logs` |
| Clips | `%USERPROFILE%\Videos\VOD2Clips` (configurable) |
| Twitch token | Windows Credential Manager (macOS: Keychain, Linux: Secret Service), never a file |
| TikTok app keys and token | same credential store (accounts `tiktok-app`, `tiktok`), never a file |
| Google project keys and YouTube token | same credential store (accounts `youtube-app`, `youtube`), never a file |

## Cross-cutting rules

- No telemetry. Network: Twitch, GitHub Releases, the download sources of dependencies (PyPI, python-build-standalone, Hugging Face for Whisper models, model hosts), TikTok once the user has set up their own TikTok app (ADR 0011), and YouTube once they have set up their own Google project (ADR 0014).
- AI only through the user's own programs: the `claude` CLI, the `codex` CLI or a model server on `localhost`. The app never reads, stores or sends their credentials.
- Platform-specific code sits behind the `platform` trait in Rust and `vod2clips_core.platform` in Python.
- Tauri: minimal capabilities, strict CSP, no remote content, process spawning limited to the sidecar and known tools.
- Budgets: installer < 15 MB, start < 1.5 s, idle RAM < 150 MB, UI events throttled to ~10/s.
