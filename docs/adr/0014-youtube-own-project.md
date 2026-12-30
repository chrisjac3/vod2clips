# 0014 YouTube uploads through the user's own Google project

- Status: Accepted
- Date: 2026-12-30
- Extends: 0011
- Issue: #561

## Context
The maintainer wants clips uploaded to YouTube Shorts and Instagram Reels, and on 2026-12-30 allowed both as network destinations once the user has set them up (exception to CLAUDE.md rule 7), YouTube first. The YouTube Data API needs an OAuth client. Google's quota (100 uploads a day by default) counts per project, and its policies forbid putting API credentials into an open source project.

## Decision
- **Every user creates their own Google Cloud project** (decided 2026-12-30) and enters its desktop client ID and secret, as for TikTok. Nothing is built into the app.
- Keys, tokens and the channel's name are kept in the OS credential store (service `VOD2Clips`, accounts `youtube-app` and `youtube`), never in a file. Keys and tokens are never logged, and the frontend only sees the client ID and the channel.
- Login: OAuth for desktop apps with PKCE (`S256`) and a redirect to `http://127.0.0.1:<free port>/callback/`, through the same one-shot listener as TikTok (`loopback.rs`).
- Scopes: `youtube.upload`, and `youtube.readonly` for the channel's name, which the upload scope does not cover. A login without both is not kept.
- Upload: `videos.insert` with a resumable session. After an error YouTube is asked what has arrived, and the upload goes on from there.
- The user sets title, description, visibility and "made for kids" for each upload. YouTube requires the first three to be settable, and forbids changing what the user wrote: a text that is too long is refused, not cut.
- Unlike a TikTok draft, a public upload is online at once. So nothing is uploaded without the user's click, and the visibility starts as private.
- Network: only `accounts.google.com` (login page, opened in the browser) and `https` hosts under `googleapis.com`, and only after the user has set up a project and started an action.

## Consequences
- The setup takes several steps in the Google Cloud console, so the settings show a guide. In a project whose user type is "External" and status "Testing", a login ends after 7 days. The "Personal" type has no such limit, and only the account that created the project can log in, which fits this use.
- YouTube decides by itself what is a Short: square or vertical and up to three minutes, by its help pages. The API has no flag for it.
- Google's policies ask for one project per API client. They do not say how this applies when every user of an open source app brings their own project.
- Not checked against the real YouTube yet: that needs a project and a login of the maintainer. The tests play YouTube's side by its documentation.
