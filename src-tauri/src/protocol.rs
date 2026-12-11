//! Sidecar protocol v1 (ADR 0002): NDJSON events on the core's stdout.
//!
//! The contract is `protocol/v1/events.schema.json` and its examples. Unknown fields are ignored so
//! that additive changes in the core do not break an older app; a different major version is
//! reported as [`DecodeError::Version`].

use serde::{Deserialize, Serialize};

/// Protocol major version this app speaks (`v` in every event).
pub const PROTOCOL_MAJOR: u64 = 1;

/// Longest line accepted from the core. Longer lines are dropped up to the next newline.
pub const MAX_LINE_BYTES: usize = 1 << 20;

/// One event line: common envelope plus the typed payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    pub v: u64,
    pub ts: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vod: Option<String>,
    /// Slug of the Twitch clip the event belongs to (protocol 1.2, #136); never with `vod`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip: Option<String>,
    #[serde(flatten)]
    pub event: Event,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Hello {
        protocol_version: String,
        core_version: String,
        python: String,
        cuda: bool,
    },
    Stage {
        name: StageName,
        state: StageState,
    },
    Progress {
        stage: StageName,
        pct: f64,
        #[serde(default)]
        eta_s: Option<f64>,
        #[serde(default)]
        speed: Option<f64>,
        #[serde(default)]
        unit: Option<String>,
    },
    Log {
        level: LogLevel,
        msg: String,
    },
    Usage {
        model: String,
        input: u64,
        cache_write: u64,
        cache_read: u64,
        output: u64,
        cost_usd: f64,
        duration_s: f64,
    },
    ClipDone {
        index: u32,
        title: String,
        hook: String,
        caption: String,
        start: f64,
        end: f64,
        files: Vec<String>,
    },
    /// The selection is saved and the run stopped before rendering (`--select-only`).
    SelectionReady {
        clips: u32,
    },
    VodDone {
        clips: u32,
        out_dir: String,
    },
    Error {
        code: String,
        msg: String,
        retryable: bool,
    },
    Done {
        exit_code: i32,
        summary: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageName {
    List,
    Download,
    Audio,
    Transcribe,
    Select,
    Facecam,
    Render,
    Resolve,
    Cleanup,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageState {
    Start,
    End,
    Skip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    Debug,
    Info,
    Warning,
    Error,
}

#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    #[error("line is not valid UTF-8")]
    Utf8,
    #[error("line longer than {MAX_LINE_BYTES} bytes")]
    TooLong,
    #[error("invalid event: {0}")]
    Json(#[from] serde_json::Error),
    #[error("core speaks protocol {found}, app expects {PROTOCOL_MAJOR}")]
    Version { found: String },
}

/// Decode one complete line (without the newline).
///
/// # Errors
/// Invalid JSON, an unknown event type, missing fields, or a different protocol major version.
pub fn decode_line(line: &str) -> Result<Envelope, DecodeError> {
    let value: serde_json::Value = serde_json::from_str(line)?;
    let major = value.get("v").and_then(serde_json::Value::as_u64);
    if major != Some(PROTOCOL_MAJOR) {
        let found = value
            .get("v")
            .map_or_else(|| "none".to_owned(), ToString::to_string);
        return Err(DecodeError::Version { found });
    }
    let envelope: Envelope = serde_json::from_value(value)?;
    if let Event::Hello {
        protocol_version, ..
    } = &envelope.event
    {
        let hello_major = protocol_version
            .split('.')
            .next()
            .and_then(|m| m.parse::<u64>().ok());
        if hello_major != Some(PROTOCOL_MAJOR) {
            return Err(DecodeError::Version {
                found: protocol_version.clone(),
            });
        }
    }
    Ok(envelope)
}

/// Splits a byte stream into lines and decodes them. Partial lines are kept until their newline
/// arrives, so chunks may end anywhere (also inside a multi-byte character).
#[derive(Debug, Default)]
pub struct LineDecoder {
    buf: Vec<u8>,
    overflow: bool,
}

impl LineDecoder {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed a chunk; returns one result per completed, non-empty line.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<Result<Envelope, DecodeError>> {
        let mut out = Vec::new();
        let mut rest = chunk;
        while let Some(pos) = rest.iter().position(|&b| b == b'\n') {
            let (head, tail) = rest.split_at(pos);
            rest = &tail[1..];
            if self.overflow {
                self.overflow = false;
                self.buf.clear();
                out.push(Err(DecodeError::TooLong));
                continue;
            }
            self.buf.extend_from_slice(head);
            if let Some(result) = self.take_line() {
                out.push(result);
            }
        }
        if !self.overflow {
            self.buf.extend_from_slice(rest);
            if self.buf.len() > MAX_LINE_BYTES {
                self.buf.clear();
                self.overflow = true;
            }
        }
        out
    }

    /// Decode a last line that had no trailing newline (call when the stream ends).
    pub fn finish(&mut self) -> Option<Result<Envelope, DecodeError>> {
        if std::mem::take(&mut self.overflow) {
            self.buf.clear();
            return Some(Err(DecodeError::TooLong));
        }
        self.take_line()
    }

    fn take_line(&mut self) -> Option<Result<Envelope, DecodeError>> {
        let bytes = std::mem::take(&mut self.buf);
        let line = match std::str::from_utf8(&bytes) {
            Ok(s) => s.trim_end_matches('\r'),
            Err(_) => return Some(Err(DecodeError::Utf8)),
        };
        if line.trim().is_empty() {
            return None;
        }
        Some(decode_line(line))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn examples(name: &str) -> Vec<String> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../protocol/v1/examples")
            .join(name);
        std::fs::read_to_string(path)
            .expect("example file")
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(str::to_owned)
            .collect()
    }

    fn validator() -> jsonschema::Validator {
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../protocol/v1/events.schema.json");
        let schema: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).expect("schema"))
                .expect("schema json");
        jsonschema::options()
            .should_validate_formats(true)
            .build(&schema)
            .expect("valid schema")
    }

    #[test]
    fn valid_examples_match_schema_and_decode() {
        let validator = validator();
        let lines = examples("valid.ndjson");
        assert!(lines.len() >= 9);
        for line in &lines {
            let value: serde_json::Value = serde_json::from_str(line).expect("json");
            assert!(validator.is_valid(&value), "schema rejects {line}");
            decode_line(line).unwrap_or_else(|e| panic!("{e}: {line}"));
        }
    }

    #[test]
    fn invalid_examples_fail_schema() {
        let validator = validator();
        for line in examples("invalid.ndjson") {
            let value: serde_json::Value = serde_json::from_str(&line).expect("json");
            assert!(!validator.is_valid(&value), "schema accepts {line}");
        }
    }

    #[test]
    fn invalid_examples_that_break_the_types_are_rejected() {
        // Range checks (pct <= 100, non-empty files, code pattern) are left to the schema.
        let lines = examples("invalid.ndjson");
        for needle in [
            "wrong major",
            "teleport",
            "\"name\":\"download\"}",
            "upload",
            "bad level",
            "\"input\":-1",
            "\"2.0\"",
            "type missing",
        ] {
            let line = lines.iter().find(|l| l.contains(needle)).expect(needle);
            assert!(decode_line(line).is_err(), "decoded {line}");
        }
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let line = examples("valid.ndjson")
            .into_iter()
            .find(|l| l.contains("added_in_1_1"))
            .expect("example");
        let env = decode_line(&line).expect("decodes");
        assert_eq!(
            env.event,
            Event::Log {
                level: LogLevel::Info,
                msg: "forward compatible".into()
            }
        );
    }

    #[test]
    fn major_mismatch_is_detected() {
        let v2 = r#"{"v":2,"type":"log","ts":"2026-12-09T14:00:00Z","level":"info","msg":"x"}"#;
        assert!(matches!(decode_line(v2), Err(DecodeError::Version { found }) if found == "2"));
        let hello = r#"{"v":1,"type":"hello","ts":"2026-12-09T14:00:00Z","protocol_version":"2.1","core_version":"9","python":"3.12","cuda":false}"#;
        assert!(
            matches!(decode_line(hello), Err(DecodeError::Version { found }) if found == "2.1")
        );
    }

    #[test]
    fn typed_fields() {
        let lines = examples("valid.ndjson");
        let progress = decode_line(&lines[3]).expect("progress");
        assert_eq!(progress.vod.as_deref(), Some("1234567890"));
        assert!(matches!(
            progress.event,
            Event::Progress { stage: StageName::Download, eta_s: Some(_), unit: Some(ref u), .. } if u == "MB/s"
        ));
        let minimal = decode_line(&lines[5]).expect("progress without optionals");
        assert!(matches!(
            minimal.event,
            Event::Progress {
                eta_s: None,
                speed: None,
                unit: None,
                ..
            }
        ));
    }

    #[test]
    fn decoder_handles_partial_lines_crlf_and_split_utf8() {
        let text = "{\"v\":1,\"type\":\"log\",\"ts\":\"2026-12-09T14:00:00Z\",\"level\":\"info\",\"msg\":\"Grüße\"}\r\n\n";
        let bytes = format!("{text}{text}");
        let bytes = bytes.as_bytes();
        let split = bytes.iter().position(|&b| b == 0xC3).expect("umlaut") + 1; // inside "ü"
        let mut dec = LineDecoder::new();
        let mut events = dec.push(&bytes[..split]);
        assert!(events.is_empty());
        events.extend(dec.push(&bytes[split..]));
        assert_eq!(events.len(), 2);
        for e in events {
            assert!(
                matches!(e.expect("decodes").event, Event::Log { ref msg, .. } if msg == "Grüße")
            );
        }
        assert!(dec.finish().is_none());
    }

    #[test]
    fn decoder_reports_bad_lines_and_keeps_going() {
        let mut dec = LineDecoder::new();
        let mut input = b"not json\n\xff\xfe\n".to_vec();
        input.extend_from_slice(examples("valid.ndjson")[0].as_bytes());
        let results = dec.push(&input);
        assert!(matches!(results[0], Err(DecodeError::Json(_))));
        assert!(matches!(results[1], Err(DecodeError::Utf8)));
        assert_eq!(results.len(), 2);
        assert!(matches!(
            dec.finish(),
            Some(Ok(Envelope {
                event: Event::Hello { cuda: true, .. },
                ..
            }))
        ));
    }

    #[test]
    fn decoder_drops_oversized_lines() {
        let mut dec = LineDecoder::new();
        let big = vec![b'x'; MAX_LINE_BYTES + 10];
        assert!(dec.push(&big).is_empty());
        assert!(dec.push(&big).is_empty());
        let mut tail = b"xx\n".to_vec();
        tail.extend_from_slice(examples("valid.ndjson")[1].as_bytes());
        tail.push(b'\n');
        let results = dec.push(&tail);
        assert!(matches!(results[0], Err(DecodeError::TooLong)));
        assert!(matches!(
            results[1],
            Ok(Envelope {
                event: Event::Stage {
                    name: StageName::List,
                    ..
                },
                ..
            })
        ));
    }
}
