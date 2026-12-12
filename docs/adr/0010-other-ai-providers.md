# 0010 Codex and local models as alternatives to Claude Code

- Status: Accepted
- Date: 2026-12-12
- Extends: 0005

## Decision
- `ai.provider` chooses who selects the clips: `claude` (default, unchanged, ADR 0005), `codex` or `local`.
- The same rules as for Claude apply to every provider: only the user's own programs, no API keys, and the app never reads, stores or sends credentials.
- **Codex:** `codex exec` with the prompt on stdin, in an empty temporary folder, with `--ephemeral --ignore-user-config --ignore-rules --sandbox read-only`, `approval_policy=never` and the tool features switched off. Codex versions without these options are refused with a hint to update.
- **Local:** an OpenAI-compatible server (Ollama, LM Studio) at `ai.local_url`. Only `localhost`, `127.0.0.1` and `::1` are allowed; proxies and redirects are not followed. A local model gets the candidate excerpts instead of the whole transcript and one more try when its answer is no JSON list.
- Providers get no tools, because the prompt contains chat messages of strangers.
- Development and CI never call a real model. Tests use recorded Codex events and a fake server.

## Why the Codex switches
Checked on 2026-12-12 with codex-cli 0.177.3 against a fake server that made Codex call its tools. With the read-only sandbox alone, a command could read any file of the user. With the switches above, the command tool is gone and writing a file is rejected.

## Gemini
Left out for now. Google replaced Gemini CLI with Antigravity CLI for unpaid and Google One accounts. Its documentation (read on 2026-12-12) describes no way to switch off its tools, and its terms allow using inputs to improve Google's models.

## Consequences
- A local model needs a context of 32k tokens or more. Ollama starts with 4k on computers with less than 24 GB of video memory, so the user has to raise it there.
- Codex reports no cost; the usage log shows 0 for Codex and local models.
