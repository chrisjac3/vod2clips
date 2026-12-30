# VOD2Clips

VOD2Clips is a desktop app for Windows (macOS as a preview) that turns your Twitch past broadcasts into vertical clips you can post right away. It downloads the sound and chat of a VOD and transcribes the speech. An AI you already use on your computer (Claude Code by default) then picks the highlights. Each clip is rendered at 9:16 with facecam-aware framing, word-by-word subtitles, a hook title, music and sound effects. You also get a DaVinci Resolve package per clip if you want to edit further; it also holds a timeline for Premiere Pro (`clip.xml`, with the subtitles as `untertitel.srt`).

> **Status:** beta. The current pre-release, [v0.1.0-beta.10](https://github.com/chrisjac3/vod2clips/releases/tag/v0.1.0-beta.10), is out for Windows. Expect rough edges and please report what breaks.

![Dashboard](docs/screenshots/readme-dashboard.png)

## What it does

- **VODs:** lists your channel's past broadcasts, skips streams that are still live, and processes one VOD or all open ones in a queue that you can stop and resume.
- **Review:** with the review on, the suggested clips of each VOD wait here, with a count in the sidebar. Watch a clip, change its times or hook, then render it or discard it. Clips that belong together can be combined into one.
- **Clips:** a gallery with a player, both versions of each clip (with and without music), the caption ready to copy, and a button that opens the folder in Explorer. From a video of your own, the app adds subtitles or lets the AI cut one vertical clip.
- **Assets:** your music, sound effects, logo, endcard and subtitle fonts in one place.
- **References:** up to 5 short videos whose style your clips should follow. They are analysed on your computer, and only the resulting profile (spoken text, length, pace and your note) goes to the AI with the selection.
- **Settings:** every pipeline setting with an explanation, live checks, a subtitle preview and a reset per group.
- **Logs:** search, a level filter, and an export with tokens removed, ready to attach to a bug report.
- **Tray:** status and quick actions in the notification area, plus a notification when a VOD is done or failed.

| VODs | Clips |
| --- | --- |
| ![VOD list](docs/screenshots/readme-vods.png) | ![Clip gallery](docs/screenshots/readme-clips.png) |
| **Settings** | **First start** |
| ![Settings](docs/screenshots/readme-settings.png) | ![Setup wizard](docs/screenshots/readme-wizard.png) |

## Requirements

- Windows 10 or 11, 64-bit. The installer adds WebView2 if it is missing.
- Or macOS as a preview, tested on Apple Silicon. See [macOS (preview)](#macos-preview).
- Linux is experimental. See [Linux (experimental)](#linux-experimental).
- About 3 GB of disk space after setup for the Python runtime, the tools and the speech models, or 5 to 6 GB with an NVIDIA graphics card. By default only the sound of a VOD (about 300 MB) is downloaded, plus the parts that become clips; the full video (around 10 GB for three hours) only if you turn off **Download audio only**. The VOD is deleted at the end.
- An NVIDIA graphics card is optional. Without one, transcription runs on the CPU and covers only the highlight candidates.
- [Claude Code](https://docs.claude.com/en/docs/claude-code) (the command-line program; the desktop or browser app is not enough) installed and signed in with your own account (see the notice below). Instead, you can choose the [Codex CLI](https://developers.openai.com/codex/cli) or a local model in [Ollama](https://ollama.com) or [LM Studio](https://lmstudio.ai); both are new and less tested. VOD2Clips makes no clips without one of them.
- A Twitch channel. Signing in with Twitch is optional; the channel name is enough.

## Install

Download the installer (`VOD2Clips_<version>_x64-setup.exe`) from the [Releases](https://github.com/chrisjac3/vod2clips/releases) page and run it. It installs for your user only and does not need admin rights. The installer is not signed yet, so Windows SmartScreen warns about it; click **More info**, then **Run anyway**.

At start, the app asks GitHub whether there is a newer release and then shows an update button in the sidebar. "Check for updates" there asks again at any time. It installs only after you click it, and only if the installer carries the maintainer's update signature. Version 0.1.0-beta.1 has no updater; to move on from it, install the current version by hand once.

On first start, a setup wizard checks your system, installs the Python runtime and downloads the tools (FFmpeg, TwitchDownloaderCLI, face detection and noise models) at the same time. The speech recognition model then loads in the background while you go on. It then connects Twitch, checks the AI you choose and asks for the output folder. Clips go to `Videos\VOD2Clips` by default.

### macOS (preview)

There is no signed macOS release yet; signing and notarisation need an Apple Developer account. Until then:

- Build the app yourself with `pnpm tauri build --bundles app` (see [CONTRIBUTING.md](CONTRIBUTING.md) for the toolchain). CI also builds an unsigned disk image as an artifact of each run.
- macOS blocks the unsigned app on first start. Allow it under System Settings, Privacy & Security.
- Install ffmpeg yourself with `brew install ffmpeg-full`. The app does not download ffmpeg on macOS, and Homebrew's plain `ffmpeg` lacks the subtitle filter (libass).
- Transcription runs on the CPU. Clips go to `Movies/VOD2Clips` by default, and the daily check runs as a launchd agent.

### Linux (experimental)

The app builds and passes its tests on Ubuntu, but nobody has used it on a real Linux desktop yet. Reports are welcome in [issue 37](https://github.com/chrisjac3/vod2clips/issues/37).

- Take the `.deb` package (x64) that CI attaches to each run, or build it with `pnpm tauri build --bundles deb`. It installs ffmpeg as a dependency.
- The Twitch login needs a running keyring (Secret Service), such as GNOME Keyring or KWallet.
- Clips go to `~/Videos/VOD2Clips` by default. The daily check runs as a systemd user timer.

## Privacy

- No telemetry. The app only connects to Twitch, GitHub Releases and the download sources of its tools and models. It connects to TikTok only if you set up your own TikTok app for uploading drafts, and to YouTube only if you set up your own Google project for uploading clips.
- The Twitch token, and the keys and tokens of your TikTok app and your Google project, are kept in the Windows Credential Manager, the macOS Keychain or the Linux keyring, never in a file.
- Your settings, VOD data and logs stay on your computer. The data locations are listed in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md#data-locations).

## AI notice

VOD2Clips selects highlights by running **your own local Claude Code installation** (`claude` CLI) on your computer. The app does not include, read, store or transmit any Claude credentials; you sign in to Claude Code yourself. Each processed VOD uses part of your own Claude usage. **You are responsible for making sure your use complies with Anthropic's terms of service and usage policies.** VOD2Clips is an independent project and is not affiliated with or endorsed by Anthropic.

The same applies if you choose Codex: the app runs your own `codex` CLI with your own login, and OpenAI's terms apply to your use. With Claude Code or Codex, the stream title, the games played, and parts of the transcript and chat messages go to that provider. With a local model they stay on your computer: the app only accepts a server on `localhost`. VOD2Clips is not affiliated with OpenAI, Ollama or LM Studio either.

VOD2Clips is likewise not affiliated with Twitch Interactive, Inc.

## Support

If VOD2Clips saves you time, you can [buy me a coffee](https://buymeacoffee.com/dozytv). The button in the app's sidebar opens the same page in your browser; the app itself loads nothing from it.

## Contributing

Only collaborators can open issues and pull requests in this repository. There is no other channel for bug reports or feature requests; issues and pull requests from others are closed. Security problems are the exception: anyone can report one privately, as [SECURITY.md](SECURITY.md) describes. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to build the app and what a pull request needs. Everyone taking part agrees to the [Code of Conduct](CODE_OF_CONDUCT.md).

How the app is built: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and the decision records in [docs/adr/](docs/adr/).

## License

MIT, see [LICENSE](LICENSE). Third-party components are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
