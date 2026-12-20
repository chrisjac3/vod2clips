//! Chat activity for the editor's timeline (#304): messages per second from the stored
//! `chat.json`. Only the times are read; names and texts never leave this module.

use std::path::Path;

use serde::Deserialize;

#[derive(Deserialize)]
struct Chat {
    #[serde(default)]
    comments: Vec<Comment>,
}

#[derive(Deserialize)]
struct Comment {
    content_offset_seconds: Option<f64>,
}

/// Most seconds counted in one call: a long range would only blur the row.
const MAX_SECONDS: f64 = 3600.0;

/// Messages per second from `from` (whole seconds) for `to - from` seconds; empty without a chat
/// log. A broken log counts as none: the row is a hint, not something to fail over.
pub fn activity(chat_json: &Path, from: f64, to: f64) -> Vec<u32> {
    let Ok(text) = std::fs::read(chat_json) else {
        return Vec::new();
    };
    let Ok(chat) = serde_json::from_slice::<Chat>(&text) else {
        tracing::warn!("chat log unreadable: {}", chat_json.display());
        return Vec::new();
    };
    count(&chat, from, to)
}

fn count(chat: &Chat, from: f64, to: f64) -> Vec<u32> {
    if !from.is_finite() || !to.is_finite() || to <= from {
        return Vec::new();
    }
    let first = from.max(0.0).floor();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "bounded above"
    )]
    let len = (to.min(first + MAX_SECONDS) - first).ceil().max(0.0) as usize;
    let mut out = vec![0u32; len];
    for t in chat
        .comments
        .iter()
        .filter_map(|c| c.content_offset_seconds)
    {
        let i = (t - first).floor();
        if i >= 0.0 {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "checked"
            )]
            if let Some(n) = out.get_mut(i as usize) {
                *n += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = r#"{"streamer":{"name":"someone"},"comments":[
        {"content_offset_seconds":9.9,"commenter":{"display_name":"a"},"message":{"body":"hi"}},
        {"content_offset_seconds":10.0,"message":{"body":"x"}},
        {"content_offset_seconds":10.5,"message":{"body":"y"}},
        {"content_offset_seconds":12.2,"message":{"body":"z"}},
        {"content_offset_seconds":14.0,"message":{"body":"later"}},
        {"message":{"body":"no time"}}
    ]}"#;

    #[test]
    fn counts_messages_per_second_in_the_range() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("chat.json");
        std::fs::write(&file, LOG).unwrap();
        assert_eq!(activity(&file, 10.0, 14.0), vec![2, 0, 1, 0]);
        // A range that starts between seconds counts from the whole second
        assert_eq!(activity(&file, 9.5, 11.0), vec![1, 2]);
    }

    #[test]
    fn is_empty_without_a_usable_log_or_range() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("chat.json");
        assert_eq!(activity(&file, 0.0, 10.0), Vec::<u32>::new());
        std::fs::write(&file, "not json").unwrap();
        assert_eq!(activity(&file, 0.0, 10.0), Vec::<u32>::new());
        std::fs::write(&file, LOG).unwrap();
        assert_eq!(activity(&file, 10.0, 10.0), Vec::<u32>::new());
        assert_eq!(activity(&file, f64::NAN, 10.0), Vec::<u32>::new());
        assert_eq!(activity(&file, 0.0, 1e9).len(), 3600);
    }
}
