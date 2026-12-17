# Contributing to VOD2Clips

This file covers how to build the app, how the code is organised and what a pull request needs.

## Who can contribute

Only collaborators of this repository can open issues and pull requests. GitHub enforces this for pull requests; issues and pull requests from others are closed. There is no other channel for bug reports or feature requests. You can still fork the code under the [MIT License](LICENSE) and build it yourself.

Security problems are the exception: anyone can report one privately, as [SECURITY.md](SECURITY.md) describes.

## Before you start

- For anything bigger than a small fix, open an issue first so we can agree on the approach.
- Bugs and ideas go through the issue forms. Remove tokens, channel names and personal paths from logs; the app's "Export logs" removes tokens for you.
- Security problems go through [SECURITY.md](SECURITY.md), never a public issue.

## Toolchain

The app targets Windows, with macOS as a preview (#37). The frontend, Rust and Python tests run on Windows, macOS and Linux; CI runs the Rust and Python tests on all three. The installer needs Windows.

- Node.js LTS and pnpm (the version is pinned in `package.json`)
- Rust stable (MSVC on Windows) and the Visual Studio Build Tools with the C++ workload; on macOS the Xcode command line tools
- [uv](https://docs.astral.sh/uv/) for the Python core

## Build and test

Frontend (from the repository root; the sources are in `app/`):

```bash
pnpm install
pnpm dev       # the UI in a browser with a fake backend (app/src/dev-mocks.ts)
pnpm lint      # eslint and prettier
pnpm check     # svelte-check, fails on warnings
pnpm test      # vitest
```

The app:

```bash
pnpm tauri dev
pnpm tauri build                  # Windows: NSIS installer
pnpm tauri build --bundles app    # macOS: unsigned VOD2Clips.app
pnpm tauri build --bundles deb    # Linux: .deb package
```

Rust (in `src-tauri/`):

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Python core (in `core/`):

```bash
uv sync --frozen
uv run ruff check
uv run ruff format --check
uv run pytest
```

`pnpm dev` takes `?view=<view>` (for example `?view=clips`) to open a view with sample data, `?step=<step>` to open a wizard step, and `?group=<id>` to scroll the settings to a group. That's the easiest way to work on the UI and to take screenshots.

## How the code is organised

[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) gives the overview, and [docs/adr/](docs/adr/) records the decisions and their reasons. In short:

- `app/`: Svelte 5 frontend, TypeScript strict, Tailwind. Every UI text exists in German and English (`app/src/lib/i18n/messages.ts`).
- `src-tauri/`: Rust backend with the settings, the state database, Twitch, the job queue and the sidecar that runs the core.
- `core/`: the Python pipeline (`vod2clips_core`), which runs as a separate process and reports progress as NDJSON events.
- `protocol/`: the JSON Schema of those events. If you change the protocol, update `protocol/v1/events.schema.json` and its examples first; the Python and Rust tests both validate against them.

Code that depends on the operating system goes behind the `Platform` trait (Rust) or `vod2clips_core.platform` (Python).

## Rules for changes

- The pipeline's output must stay the same: facecam framing, subtitles, hook, music loudness and ducking, both versions per clip, the Resolve package. A change in behaviour needs its own issue and has to be called out in the pull request.
- Tests never download a VOD and never call `claude -p`. Use short test videos generated with ffmpeg (`lavfi`) and small fixtures.
- No telemetry. Network access only to Twitch, GitHub Releases and the download sources of dependencies.
- Never commit music, sound effects, overlays, VOD data, transcripts, a settings file with a channel name, tokens or secrets.

## Releases

Only the maintainer can release. Pushing a `v*` tag starts the release workflow. It waits for approval in the `release` environment, which holds the update signing key, then builds and signs the installer and creates a draft release with `latest.json`. Installed apps see the update once the draft is published. The private key is never in the repository; a build without it (`pnpm tauri build`) works but can't be offered as an update.

## Pull requests

- Branch names: `feat/<issue>-short-name`, `fix/<issue>-…`, `chore/<issue>-…`, `docs/<issue>-…`.
- Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/). Pull requests are squash-merged.
- Keep a pull request under about 400 changed lines when you can, and split bigger work.
- Code, comments, docs, commits and pull requests are in English.
- Fill in the pull request template: what, why, how to test, `Closes #<n>`, and a screenshot for UI changes.
- CI has to pass: frontend, Rust, Python core, end-to-end test with a synthetic VOD, installer build, dependency licences and the secret scan.

By contributing, you agree that your contribution is licensed under the [MIT License](LICENSE).
