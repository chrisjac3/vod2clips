# Architecture Decision Records

Format: short MADR. One decision per file, numbered, never rewritten after acceptance.
A changed decision gets a new ADR that supersedes the old one.

| # | Title | Status |
|---|---|---|
| [0001](0001-app-stack.md) | App stack: Tauri 2, Rust, Svelte 5 | Accepted |
| [0002](0002-sidecar-protocol.md) | Sidecar protocol: NDJSON events on stdout | Accepted |
| [0003](0003-python-runtime-uv.md) | Python runtime installed by uv on first start | Accepted |
| [0004](0004-data-storage.md) | Data storage: config file, SQLite state, folders | Accepted |
| [0005](0005-claude-integration.md) | Claude only through the user's local Claude Code CLI | Accepted |
| [0006](0006-twitch-auth.md) | Twitch login via Device Code Flow, public client | Accepted |
| [0007](0007-process-control-platform.md) | Process control and the platform abstraction | Accepted |
| [0008](0008-external-tools-licensing.md) | External tools are downloaded, not bundled | Accepted |
| [0009](0009-stay-on-opencv-4.md) | Stay on OpenCV 4 for facecam detection for now | Accepted |
| [0010](0010-other-ai-providers.md) | Codex and local models as alternatives to Claude Code | Accepted |
| [0011](0011-tiktok-own-app.md) | TikTok drafts through the user's own TikTok app | Accepted |
| [0012](0012-timeline-editor.md) | Timeline editor: live preview in the webview, edit list in the selection | Accepted |
| [0013](0013-ai-edit.md) | Optional AI edit of a clip: the AI writes a plan, the core renders it | Accepted |
| [0014](0014-youtube-own-project.md) | YouTube uploads through the user's own Google project | Accepted |
