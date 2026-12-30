# Security model

A short threat model for VOD2Clips: what is worth protecting, where untrusted input comes in, and the controls in place. Reporting a problem: [SECURITY.md](../SECURITY.md).

## Assets

| Asset | Where it lives |
| --- | --- |
| Update signing key | GitHub secret of the `release` environment; each run needs the maintainer's approval |
| Twitch token, TikTok app keys and tokens, Google project keys and YouTube tokens | The system keychain, never the settings file or logs |
| The user's files | The output and data folders the user picked; source VODs, clips, assets |
| The user's AI login | Owned by the `claude`/`codex` CLI; the app never reads it (it only reads `loggedIn`, `authMethod` and `subscriptionType` from `claude auth status --json`) |

## Untrusted input

- **Transcripts.** Speech in a VOD includes text-to-speech donations, guests and game audio. It reaches the AI prompt as text. So do the stream title and the names of the games, each cut to one line of 200 characters.
- **Twitch chat and metadata.** Chat reaches the prompt only as counts of hype matches. VOD titles and ids come from Twitch. Titles of viewers' clips reach the prompt as single, shortened lines marked as data (#370).
- **AI answers.** Titles, timestamps and scores from the model.
- **Downloaded tools and updates.** FFmpeg, TwitchDownloaderCLI, the core runtime, app updates.
- **Network replies.** Twitch, TikTok, YouTube, GitHub Releases, a local model server.
- **The webview.** Treated as less trusted than the Rust backend: everything it sends to a command is checked again.

## Controls

**AI.** The model gets no tools: `claude -p` runs with `--tools ""`, `--strict-mcp-config` (no MCP servers or connectors), `--disable-slash-commands` and `--permission-mode dontAsk`. `codex exec` runs with `--ignore-user-config` and a read-only sandbox. A local model server must be on `localhost`. The prompt says the transcript is material, not instructions. Answers are parsed as data: clip ends are clamped to the VOD's length, and titles go through `slug()` before they become file names. No API keys (ADR 0010). The optional AI edit (ADR 0013) also sends stills of the clip and of the style references to Claude Code; its answer is a plan of numbers, fixed words and short texts, and the core drops everything else.

**Webview.** A strict CSP with no remote origins, `freezePrototype`, only `core:default` capabilities, no `{@html}`. The asset protocol scope starts empty. It is widened at runtime only for the assets folder, installed fonts, single preview files and the output folder. The output folder cannot be a drive root, the home folder or a system folder.

**Commands.** VOD ids and slugs are validated. Paths from the webview must resolve inside the expected folder (canonicalized, so `..` and links cannot leave it). Reference videos must be local video files. URLs the app opens are on an allow list. Windows tools (`schtasks`, `reg`, `cmd`) start by full path from the system folder.

**Downloads and updates.** Every tool download has a pinned SHA-256. Archives are extracted with `enclosed_name()`, so no entry can escape the target folder. Updates are signed and checked against the public key in the app.

**TikTok.** OAuth with PKCE and a `state` check on a `127.0.0.1` loopback. Uploads go only to `*.tiktokapis.com` addresses (ADR 0011).

**YouTube.** The same login with Google. Uploads go only to `https` addresses under `googleapis.com`; redirects are not followed (ADR 0014).

**Logs.** The app does not log secrets on purpose. A log export (for a bug report) redacts tokens, keys, authorization headers, e-mail addresses, user names in paths and the channel name.

**Supply chain.** GitHub Actions are pinned to commit SHAs. Checkouts do not keep credentials. The release job uses no caches. Lock files are installed frozen. A weekly audit (`cargo audit`, `pip-audit`, `pnpm audit`) fails on known vulnerabilities. Gitleaks scans every PR.

**Network.** No telemetry. Traffic goes only to Twitch, GitHub Releases, dependency download sources and, once the user sets up their own TikTok app or Google project, TikTok or YouTube.

## Known limits

- Someone who controls the user's account can read the keychain entries and the settings like any program the user runs.
- A transcript can still steer which clips are picked and how they are titled. The user reviews clips before anything is uploaded.
- The macOS build is unsigned (no Apple Developer account).
