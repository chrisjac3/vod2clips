# 0002 Sidecar protocol: NDJSON events on stdout

- Status: Accepted
- Date: 2026-12-09

## Context
Today the pipeline writes human-readable logs and a terminal progress bar. The app needs structured progress, token usage and results, and must survive partial lines, crashes and version skew between app and core.

## Decision
- The Rust backend starts `python -m vod2clips_core run --json --config <path> [--vod ID] [--reselect] [--all] [--dry-run]`. Settings come as a file path written by Rust (a resolved, validated snapshot), never from paths hard-coded in Python.
- With `--json`, stdout carries only NDJSON: one UTF-8 JSON object per line. Everything else (Python warnings, library noise) goes to stderr, which Rust captures into the log. Child tool output is parsed in Python and re-emitted as events.
- Every event has `v` (protocol version), `type`, `ts` (RFC 3339) and optional `vod`, or instead `clip` (a Twitch clip slug, since 1.2, #136) for a job that renders one Twitch clip.
- Types (minimum): `hello` (`protocol_version`, `core_version`, `python`, `cuda`), `stage` (`name`: `list|download|audio|transcribe|select|facecam|render|resolve|cleanup`, `state`: `start|end|skip`), `progress` (`stage`, `pct`, `eta_s`, `speed`, `unit`), `log` (`level`, `msg`), `usage` (`model`, `input`, `cache_write`, `cache_read`, `output`, `cost_usd`, `duration_s`), `clip_done` (`index`, `title`, `hook`, `caption`, `start`, `end`, `files`), `vod_done` (`clips`, `out_dir`), `error` (`code`, `msg`, `retryable`), `done` (`exit_code`, `summary`).
- The schema lives in `protocol/v1/events.schema.json` (JSON Schema 2020-12) with example lines in `protocol/v1/examples/`. Python tests validate emitted events with `jsonschema`. Rust tests validate the same examples and deserialize them into typed enums (serde, `#[serde(tag = "type")]`).
- Versioning: `MAJOR` in `v`. Additive fields do not bump it; Rust ignores unknown fields. A removed or retyped field bumps it. The app refuses a core with a different major from `hello` and offers a runtime repair.
- Python emits `progress` at most 4×/s per stage. Rust coalesces to ~10 UI events/s in total.

## Consequences
- The CLI stays usable by hand (without `--json` it logs like today).
- Shared examples are the contract; both sides break CI when they drift.
