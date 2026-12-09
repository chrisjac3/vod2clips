# 0006 Twitch login via Device Code Flow, public client

- Status: Accepted
- Date: 2026-12-09

## Decision
- The app is registered at dev.twitch.tv as client type **Public**, no client secret in the app or repo. The Client ID is not secret and is compiled in (overridable by env for development).
- Login: `POST https://id.twitch.tv/oauth2/device` (`client_id`, `scopes`), show `user_code` and open `verification_uri`; poll `POST https://id.twitch.tv/oauth2/token` with `grant_type=urn:ietf:params:oauth:grant-type:device_code` at the returned `interval`, handling `authorization_pending`.
- Refresh: `grant_type=refresh_token` without secret (allowed for public clients). Refresh tokens are single-use and expire 30 days after creation for public clients, so the app stores the new pair after each refresh and asks for a new login when refresh fails.
- Scopes: none for now. Get Users (own user) and Get Videos (`type=archive`) are public data; the user token identifies the channel.
- Storage: access and refresh token in Windows Credential Manager via the `keyring` crate (service `VOD2Clips`, account `twitch`). Never in files, logs, events or exported logs.
- Without login the user can type a channel name; VOD listing then keeps using yt-dlp as today.
- Whether a Helix user token helps TwitchDownloaderCLI's `--oauth` (sub-only VODs) is an open research item (#19). Source checked so far: the TwitchDownloaderCLI README only says "OAuth access token to download subscriber only VODs" and does not say which token type works. Until verified, the token is not passed to TwitchDownloaderCLI.

Sources: dev.twitch.tv/docs/authentication/getting-tokens-oauth (Device Code Grant Flow), …/refresh-tokens, …/register-app, read 2026-12-09.
