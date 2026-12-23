# 0004 Data storage: config file, SQLite state, folders

- Status: Accepted
- Date: 2026-12-09

## Decision
- Settings: `%APPDATA%\VOD2Clips\config.json`, with `schema_version`. Rust owns the schema (serde structs plus a generated JSON Schema used by the settings UI). Migrations run step by step on load; the previous file is kept as `config.json.bak-v<N>`. Unknown keys are preserved.
- Pipeline settings keep the key names of the existing `config.json` so an import is a copy with path rewriting, not a translation.
- State: `%LOCALAPPDATA%\VOD2Clips\state.db` (rusqlite, bundled SQLite, WAL). Tables: `vods` (id, channel, title, created_at, duration_s, status `open|queued|running|done|error`, error, out_dir, updated_at), `runs`, `usage` (one row per Claude call, replaces `claude_usage.csv`), `clips` (one row per rendered clip; `vod_id = clip:<slug>` for a Twitch clip), `twitch_clips` (the channel's Twitch clips and their render status, #136), `tiktok_drafts` (clip files sent to the TikTok inbox: file, publish_id, state, sent_at; #127), `tiktok_posts` (public videos made from them with views, likes, comments and shares; #325). Migrations with `user_version`.
- Working data per VOD in `%LOCALAPPDATA%\VOD2Clips\data\<vod-id>\` (same files as today: `vod.mp4`, `vod.part.mp4`, `chat.json`, `audio.wav`, `transcript.json`, `selection.json`, `run.lock`).
- Assets in `%LOCALAPPDATA%\VOD2Clips\assets\{music,sfx,overlay,fonts}` plus `endcard.*`.
- Output default `%USERPROFILE%\Videos\VOD2Clips\<date>_<vod>\{mit_musik,ohne_musik,resolve}` (folder names configurable later; kept for compatibility).
- All paths go through the platform trait so macOS/Linux can map them to their conventions.

## Consequences
- The core stays stateless apart from per-VOD files; "done" lives in the DB, not in `state.json`. The core reports `vod_done` and Rust writes the DB.
