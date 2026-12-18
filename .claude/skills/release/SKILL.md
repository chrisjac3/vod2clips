---
name: release
description: Cut a VOD2Clips pre-release or release (version bump, tag, draft release, notes, README). Use when the maintainer asks for a new beta or release, e.g. "release beta 6".
---

# Release

Each step that leaves this machine waits for the maintainer's go: the tag push, the release notes on GitHub, publishing.

1. **Check main.** `git switch main && git pull`; CI on the last main commit is green (`gh run list --branch main --limit 3`). Collect the merged PRs since the last tag: `git log --oneline $(git describe --tags --abbrev=0)..HEAD`.
2. **Bump the version** on a branch `chore/<issue>-version-<version>` in exactly these four files: `package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, and `src-tauri/Cargo.lock` (run `cargo check` in `src-tauri/` to update it). In the same PR, make sure `app/src/lib/whats-new/entries.ts` has an entry for exactly this version (the "What's new?" button after the update shows it): a few short points in German and English on what users notice, like the release notes; rename an existing entry if the version changed. PR titled `chore: set the app version to <version>`, merge once CI is green.
3. **Draft the notes** in `.claude/release-notes-v<version>.md` (git-ignored). Same shape as the previous ones: one intro line, `## Updating` (in-app update from the last beta; beta 1 must install by hand), `## New`, `## Fixed`. Written for testers, not developers: what they notice, no PR numbers. Run `clean-user-facing-text` on it.
4. **Ask, then tag.** `git tag v<version> && git push origin v<version>`. The `Release` workflow waits for the maintainer's approval of the `release` environment (it holds the signing key; never read or ask for it).
5. **Verify the draft** once the workflow is done: `gh release view v<version> --json isDraft,isPrerelease,assets`. Expect the NSIS `.exe`, its `.sig` and `latest.json`; `latest.json` names the version and the installer URL. Note the installer size the workflow reports (target < 15 MB).
6. **Apply the notes**: `gh release edit v<version> --notes-file .claude/release-notes-v<version>.md`. The release stays a draft; the maintainer publishes it.
7. **README** after publishing: point the status line in `README.md` to the new tag, own PR.
8. Update the memory note on releases with what was published and what still needs a Windows test.
