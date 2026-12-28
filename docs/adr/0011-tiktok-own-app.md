# 0011 TikTok drafts through the user's own TikTok app

- Status: Accepted
- Date: 2026-12-18
- Extends: 0006
- Issue: #127

## Context
The maintainer wants clips sent to TikTok from the app (#127) and allowed TikTok as a network destination on 2026-12-11 (exception to CLAUDE.md rule 7). TikTok's token endpoint needs the app's client secret on every call, both for the code exchange and for each refresh. TikTok's docs say the secret must never be exposed to users and expect these calls to run on a server. VOD2Clips has no server, and a relay server run by someone else was ruled out on the issue.

## Decision
- **Every user registers their own TikTok developer app** (decided 2026-12-18) and enters its client key and client secret in VOD2Clips. No secret is built into the app or kept in the repo.
- Client key, client secret and tokens are kept in the OS credential store (service `VOD2Clips`, accounts `tiktok-app` and `tiktok`), never in a file. They are never logged and never sent to the frontend; the frontend only sees the client key and the account name.
- Login: Login Kit for Desktop with PKCE. TikTok wants the code challenge as hex SHA-256, not base64url. The app listens once on `127.0.0.1:<free port>`, and the user's app registers the redirect URI `http://127.0.0.1:*/callback/`. Only `GET /callback/` with the expected `state` is accepted.
- Scopes: `user.info.basic` (account name) and `video.upload` (drafts in the user's TikTok inbox). A personal Sandbox app needs no audit for this. Direct Post (`video.publish`) is not used.
- Optional scope `video.list` (#325, 2026-12-23): views, likes, comments and shares of the clips posted from drafts, shown in the gallery. It is only requested when the user asks for it in the settings, since TikTok refuses a login that asks for a scope the user's app does not have. Videos are found by the post ids TikTok reports for a draft, never by guessing from caption or time. Each draft and video is asked for at most once an hour, when the gallery is opened. With learning from the review on, the selection prompt names the best and the weakest clips with their views (#476), from at least 10 posts whose numbers were taken three days after posting or later; like the review decisions, they only go to the user's own AI program.
- Refresh tokens rotate, so refreshes run behind a mutex. A refused refresh drops the login and keeps the app keys.
- Network: only `www.tiktok.com` (authorize page, opened in the browser) `open.tiktokapis.com` (API) and the upload address the API returns for a draft (checked to be an `https` host under `tiktokapis.com`), and only after the user has set up an app and started an action.

## Consequences
- Setting up TikTok takes more steps than the Twitch login, so a step-by-step guide comes with the settings UI.
- Uploads land as drafts; the user finishes the post in the TikTok app. Scheduling and Direct Post would need TikTok's audit and are out of scope for now.
