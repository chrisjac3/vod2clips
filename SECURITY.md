# Security policy

## Supported versions

VOD2Clips is in early development. Security fixes go into the latest release only.

## Reporting a vulnerability

Anyone can report a security problem, even though only collaborators can open issues and pull requests. Please do not open a public issue for it. Report it privately through GitHub instead: open the repository's **Security** tab and choose **Report a vulnerability**. Only the maintainer can see the report.

Please include:

- what an attacker could do, and under which conditions
- steps to reproduce, or a proof of concept
- the app version and Windows version

Once a fix is released, the report is published as a security advisory, with credit to you if you want it.

## Scope

In scope:

- the VOD2Clips app (frontend, Rust backend, Python core) and its installer
- how it stores the Twitch token and runs external programs (FFmpeg, TwitchDownloaderCLI, Claude Code)
- the downloads made by the setup wizard (for example a missing hash check)

Out of scope:

- vulnerabilities in Twitch, Claude Code, FFmpeg or other third-party tools themselves. Please report those to their maintainers.
- problems that need an attacker who already controls your Windows account
