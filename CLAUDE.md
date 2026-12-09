# VOD2Clips – notes for Claude Code

Windows desktop app (Tauri 2 + Rust + Svelte 5) around a Python pipeline (`core/`, package `vod2clips_core`) that turns Twitch VODs into vertical clips. Overview: `docs/ARCHITECTURE.md`. Decisions: `docs/adr/`.

## Hard rules
1. `I:\T\TT\TikTok` (the original pipeline) is read-only. Never write, move, delete or rename anything there; never run `run.ps1`, `schneiden` or the pipeline there; never touch `TwitchTikTokPipeline.zip` or the scheduled task "TwitchTikTokClips". `.claude/settings.local.json` denies edits there.
2. Never commit personal or copyrighted files: music/SFX, overlay, endcard, VOD data, transcripts, `output/`, logs, a `config.json` with a channel name, tokens, client secrets. Real test data goes to `.local-fixtures/` (git-ignored). Check `git status` and the diff before every push.
3. Never commit or push to `main`. No force-push to `main`, no `--no-verify`. Every change: branch → PR.
4. The maintainer merges PRs. Open the PR, wait for review, address comments. Meanwhile work on the next independent issue on a new branch from `main`. Do not stack PRs unless asked.
5. Ask first before: downloading a full VOD, calling `claude -p` for real, installing software system-wide or with admin rights, changing repo settings.
6. Claude only via the user's local `claude` CLI. The app never reads, stores or sends Claude credentials. Login status: `claude auth status --json` (read only `loggedIn`, `authMethod`, `subscriptionType`). No Anthropic/Claude logos or naming.
7. No telemetry. Network only to Twitch, GitHub Releases and dependency download sources.
8. Pipeline behaviour stays the same during the port (facecam + inset fix, overlay only in split layout, rounded hook, music −30 LUFS with ducking, both versions per clip, Resolve export, per-VOD lock, deleting the VOD at the end). Behaviour changes need their own issue.

## Conventions
- Code, comments, docs, issues, PRs, commits: English. UI: German and English via i18n.
- Branches `feat/<issue>-short-name`, `fix/<issue>-…`, `chore/<issue>-…`. Conventional Commits. Squash merge. PRs < ~400 changed lines when possible, with What/Why, test steps, `Closes #<n>`, screenshot for UI.
- Platform-specific code only behind the `Platform` trait (Rust) or `vod2clips_core.platform` (Python).
- Sidecar protocol changes: update `protocol/v1/events.schema.json` and examples first; Python and Rust tests both validate against them.
- Tests never call `claude -p`, never download VODs. Use fixtures from `.local-fixtures/` (copied from `I:\T\TT\TikTok\data\<id>\`) and short ffmpeg `lavfi` test videos.

## Commands
Filled in as the scaffolding lands (#2, #3, #4):
- Frontend: `pnpm install`, `pnpm dev`, `pnpm lint`, `pnpm check` (svelte-check), `pnpm test` (vitest)
- App: `pnpm tauri dev`, `pnpm tauri build`
- Rust: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (in `src-tauri/`)
- Core: `uv sync`, `uv run ruff check`, `uv run ruff format --check`, `uv run pytest` (in `core/`)
