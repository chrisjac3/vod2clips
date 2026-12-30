# VOD2Clips – notes for Claude Code

Desktop app for Windows (macOS as a preview) (Tauri 2 + Rust + Svelte 5) around a Python pipeline (`core/`, package `vod2clips_core`) that turns Twitch VODs into vertical clips. Overview: `docs/ARCHITECTURE.md`. Decisions: `docs/adr/`.

## Hard rules
1. `I:\T\TT\TikTok` (the original pipeline) is read-only. Never write, move, delete or rename anything there; never run `run.ps1`, `schneiden` or the pipeline there; never touch `TwitchTikTokPipeline.zip` or the scheduled task "TwitchTikTokClips". `.claude/settings.json` denies edits there.
2. Never commit personal or copyrighted files: music/SFX, overlay, endcard, VOD data, transcripts, `output/`, logs, a `config.json` with a channel name, tokens, client secrets. Real test data goes to `.local-fixtures/` (git-ignored). Check `git status` and the diff before every push.
3. Never commit or push to `main`. No force-push to `main`, no `--no-verify`. Every change: branch → PR.
4. Claude merges its own PRs (squash, delete branch) once CI is green and it has reviewed its own diff; the maintainer may still review or comment, and open comments are addressed before merging. Do not stack PRs unless asked. (Maintainer decision, 2026-12-09.)
5. Ask first before: downloading a full VOD, calling `claude -p` for real, installing software system-wide or with admin rights, changing repo settings.
6. AI only via the user's own local programs: the `claude` CLI (default), the `codex` CLI, or a model server on localhost (ADR 0010). No API keys, no tools for the AI. The app never reads, stores or sends credentials of any of them. Login status: `claude auth status --json` (read only `loggedIn`, `authMethod`, `subscriptionType`). No logos or naming of Anthropic/Claude or the other providers.
7. No telemetry. Network only to Twitch, GitHub Releases, dependency download sources, TikTok (`www.tiktok.com`, `open.tiktokapis.com`, and the `*.tiktokapis.com` upload address TikTok hands out) once the user has set up their own TikTok app (ADR 0011), and YouTube (`accounts.google.com`, `*.googleapis.com`) once the user has set up their own Google project (ADR 0014). Instagram (Meta) is allowed on the same terms, but not built (#561).
8. Pipeline behaviour stays the same during the port (facecam + inset fix, overlay only in split layout, rounded hook, music −30 LUFS with ducking, both versions per clip, Resolve export, per-VOD lock, deleting the VOD at the end). Behaviour changes need their own issue.

## Conventions
- Code, comments, docs, issues, PRs, commits: English. UI: German and English via i18n.
- Branches `feat/<issue>-short-name`, `fix/<issue>-…`, `chore/<issue>-…`. Conventional Commits. Squash merge. PRs < ~400 changed lines when possible, with What/Why, test steps, `Closes #<n>`, screenshot for UI.
- Keep chat answers short to save tokens: result first, no recaps of known facts, no long lists unless asked. Failures, risks and open decisions are still always named.
- Platform-specific code only behind the `Platform` trait (Rust) or `vod2clips_core.platform` (Python).
- Sidecar protocol changes: update `protocol/v1/events.schema.json` and examples first; Python and Rust tests both validate against them.
- Tests never call `claude -p`, `codex exec` or a real model, never download VODs. Use fixtures from `.local-fixtures/` (copied from `I:\T\TT\TikTok\data\<id>\`) and short ffmpeg `lavfi` test videos.
- Library docs (Tauri 2, Svelte 5, crates): the `context7` MCP server, when set up.
- Self-review before merging: the `code-review` skill.

## Delegation
Standing maintainer request, to save tokens: hand routine work to a subagent on a smaller model (`Agent` tool with `model`) without asking each time.
- `haiku`: mechanical work, e.g. i18n strings, doc updates, renames, summarising long logs.
- `sonnet`: well-specified code, e.g. tests for existing behaviour, small fixes with a known cause, refactors inside one module.
- Main model: planning, unclear bugs, pipeline behaviour, sidecar protocol, `Platform` code, security, release, and every review.
- Work of only a few tool calls stays inline: the brief and the review would cost more than they save.
- The brief names the files, what done looks like, and the checks to run. The subagent edits and runs the checks; the main model reads the full diff, then commits and opens the PR. If the result is still wrong after one correction, the main model finishes it.

## Commands
Toolchain: Node LTS + pnpm, Rust stable (MSVC) + VS Build Tools C++, uv.
- Frontend (repo root; sources in `app/`): `pnpm install`, `pnpm dev`, `pnpm lint` (eslint + prettier), `pnpm format`, `pnpm check` (svelte-check, fails on warnings), `pnpm test` (vitest, jsdom)
- App: `pnpm tauri dev`, `pnpm tauri build` (NSIS installer)
- Rust (in `src-tauri/`): `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`
- Core (in `core/`): `uv sync --frozen`, `uv run ruff check`, `uv run ruff format --check`, `uv run pytest`
- TypeScript stays on 6.x until svelte-check and typescript-eslint support 7.
- App icon: edit `src-tauri/icons/icon-source.png`, then `pnpm tauri icon src-tauri/icons/icon-source.png` and delete the generated android/ios/Store files.
