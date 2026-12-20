# Security policy

## Supported versions

VOD2Clips is in early development. Security fixes go into the latest release only.

## Reporting a vulnerability

Anyone can report a security problem, even though only collaborators can open issues and pull requests. Please do not open a public issue for it. Report it privately through GitHub instead: open the repository's **Security** tab and choose **Report a vulnerability**. Only the maintainer can see the report.

Please include:

- what an attacker could do, and under which conditions
- steps to reproduce, or a proof of concept
- the app version and operating system

Once a fix is released, the report is published as a security advisory, with credit to you if you want it.

## Scope

In scope:

- the VOD2Clips app (frontend, Rust backend, Python core) and its installer
- how it stores secrets: the Twitch token and the TikTok app keys and tokens in the system keychain
- how it runs external programs: FFmpeg, TwitchDownloaderCLI, the `claude` and `codex` CLIs
- what it sends to TikTok and to a local model server, and what it accepts back
- prompt injection: a transcript or AI answer that makes the app do more than pick and title clips
- the downloads made by the setup wizard and the signed auto-updater (for example a missing hash check)
- the release workflow and its signing key

The threat model and the protections that exist are described in [docs/security.md](docs/security.md).

Out of scope:

- vulnerabilities in Twitch, TikTok, the AI CLIs, FFmpeg or other third-party tools themselves. Please report those to their maintainers.
- problems that need an attacker who already controls your user account
