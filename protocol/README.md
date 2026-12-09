# Sidecar protocol

Contract between the Python core and the Rust backend (ADR 0002). With `--json`, the core writes
one JSON object per line to stdout; `v1/events.schema.json` describes every line.

- `v1/examples/valid.ndjson`: one or more lines per event type. Both sides must accept all of them.
- `v1/examples/invalid.ndjson`: lines both sides' schema validation must reject.

Change the schema and the examples first, then Python (`core/src/vod2clips_core/events.py`) and
Rust (`src-tauri/src/protocol.rs`). Adding optional fields keeps `v` at 1 (bump the minor in
`protocol_version`); removing or retyping a field needs `v: 2`.
