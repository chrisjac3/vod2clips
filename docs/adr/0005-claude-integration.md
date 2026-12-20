# 0005 Claude only through the user's local Claude Code CLI

- Status: Accepted
- Date: 2026-12-09

## Decision
- Clip selection calls the user's installed `claude` like the current pipeline, with hardening flags: `claude -p <short instruction> --output-format json --tools "" --strict-mcp-config --disable-slash-commands --permission-mode dontAsk --no-session-persistence --max-turns 1 --model <model>` with the full prompt on stdin. The extra flags (#342) keep the user's own MCP servers, connectors, skills and commands out of reach: the transcript in the prompt is not trusted.
- Discovery: `PATH`, then `%USERPROFILE%\.local\bin\claude.exe`. Version via `claude --version`.
- Login state via `claude auth status --json` (verified against Claude Code 2.1.340 `claude auth --help`; returns `loggedIn`, `authMethod`, `subscriptionType`, …). The app reads only `loggedIn`, `authMethod` and `subscriptionType`, keeps them in memory, and never logs the raw output (it contains the account e-mail and org).
- "Sign in" opens a new terminal window running `claude auth login`; the user completes the login there. The app re-checks the status when the window closes or on demand.
- The app never reads `~/.claude`, credentials files or keychain entries, and never sends anything to Anthropic itself.
- Token usage comes from the JSON envelope (`usage`, `total_cost_usd`, `duration_ms`) and is emitted as a `usage` event. The USD value is the API-equivalent and labelled as such.
- No Anthropic or Claude Code logos; the README states that the app runs the user's own Claude Code installation and that the user is responsible for complying with Anthropic's terms.
- Development and CI never call `claude -p`. Tests use a fake `claude` executable that returns recorded envelopes.

## Consequences
- An API-key mode is a separate backlog item and would need its own ADR.
