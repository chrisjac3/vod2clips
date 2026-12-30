//! Review decisions the selection learns from (#324): which suggested clips the user kept and
//! which they discarded, in `learned.json` in the data folder. Local only: it leaves the computer
//! only as part of the prompt to the user's own AI program. On by default
//! (`prompt.learn_from_review`, maintainer decision of 2026-12-20).

use std::io::ErrorKind;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::review::{DiscardReason, ReviewClip, combine};

const FILE: &str = "learned.json";
/// Decisions kept; the oldest go first.
const MAX: usize = 200;
/// Seconds a time must have moved to count: less is fine tuning, not a wrong suggestion.
const MIN_MOVED: f64 = 1.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Decision {
    pub vod_id: String,
    /// 1-based position in the VOD's selection.
    pub index: usize,
    pub title: String,
    pub hook: String,
    pub seconds: f64,
    pub kept: bool,
    /// Why it was discarded, if the user said so (#475).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<DiscardReason>,
    /// Seconds the user moved the start and the end of a kept clip (#475); negative: earlier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved: Option<[f64; 2]>,
    /// UTC milliseconds of the review save.
    pub at: i64,
}

/// The stored decisions, oldest first; a missing or damaged file counts as none.
#[must_use]
pub fn load(dir: &Path) -> Vec<Decision> {
    match std::fs::read(dir.join(FILE)) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            tracing::warn!("{FILE} is damaged, learning starts over: {e}");
            Vec::new()
        }),
        Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
        Err(e) => {
            tracing::warn!("{FILE}: {e}");
            Vec::new()
        }
    }
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// How far the user moved the start and the end of a kept clip.
fn moved(c: &ReviewClip) -> Option<[f64; 2]> {
    let [start, end] = c.suggested.filter(|_| !c.discarded)?;
    let by = [round1(c.start - start), round1(c.end - end)];
    by.iter().any(|d| d.abs() >= MIN_MOVED).then_some(by)
}

/// Replace the decisions of `vod_id` with the review just saved. A clip the app discarded as a
/// duplicate (#328) says nothing about the user's taste. One set aside for a combined clip (#555)
/// was kept; the combined clip itself was never suggested.
///
/// # Errors
/// If the file cannot be written.
pub fn record(dir: &Path, vod_id: &str, clips: &[ReviewClip], now: i64) -> std::io::Result<()> {
    let mut all: Vec<_> = load(dir)
        .into_iter()
        .filter(|d| d.vod_id != vod_id)
        .collect();
    let used = combine::used(clips);
    let judged = clips.iter().enumerate().filter(|(i, c)| {
        c.combined_from.is_empty()
            && (used.contains(i) || !(c.discarded && c.duplicate == Some(true)))
    });
    all.extend(judged.map(|(i, c)| Decision {
        vod_id: vod_id.to_owned(),
        index: i + 1,
        title: c.title.clone(),
        hook: c.hook.clone(),
        seconds: round1(c.end - c.start),
        kept: !c.discarded || used.contains(&i),
        reason: c.discard_reason.filter(|_| c.discarded),
        moved: moved(c),
        at: now,
    }));
    all.sort_by_key(|d| d.at);
    let skip = all.len().saturating_sub(MAX);
    let text = serde_json::to_vec_pretty(&all[skip..]).map_err(std::io::Error::other)?;
    let tmp = dir.join(format!("{FILE}.tmp"));
    std::fs::create_dir_all(dir)?;
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, dir.join(FILE))
}

/// Forget every decision.
///
/// # Errors
/// If the file exists but cannot be removed.
pub fn forget(dir: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(dir.join(FILE)) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
