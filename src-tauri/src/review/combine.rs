//! Several clips of one VOD as one clip (#555).
//!
//! The combined clip is added at the end of the selection, so no other clip gets a new number. It
//! has one segment per kept part of its clips; the time between them is cut out. The single
//! clips are set aside (`discarded`) and come back with [`split`]; their rendered files stay.

use std::collections::HashSet;
use std::path::Path;

use serde_json::{Map, Value, json};

use super::{
    ReviewClip, Segment, Sfx, Word, apply, from_json, in_clip, round2, selection, transcript_words,
    validate, with_segments, write_selection,
};

/// Longest time from the start of the first to the end of the last clip, in seconds (maintainer
/// decision of 2026-12-30): without a local VOD all of it is downloaded.
pub const MAX_SPAN_SECONDS: f64 = 900.0;
/// A kept part shorter than this is dropped, as in `cuts.subtract` of the core.
const MIN_PART_SECONDS: f64 = 0.05;

/// The clips (0-based) that are part of a combined clip in use, also through another combined one.
#[must_use]
pub fn used(clips: &[ReviewClip]) -> HashSet<usize> {
    let mut used = HashSet::new();
    // A combined clip always comes after its own clips
    for (i, c) in clips.iter().enumerate().rev() {
        if !c.discarded || used.contains(&i) {
            used.extend(c.combined_from.iter().filter_map(|n| n.checked_sub(1)));
        }
    }
    used
}

/// Combine the clips `numbers` (from 1) into a new one and return its number. Title, hook, caption
/// and music are those of the earliest clip.
///
/// # Errors
/// Fewer than two clips, clips too far apart, or a file that cannot be read or written.
pub fn combine(dir: &Path, numbers: &[usize]) -> Result<usize, String> {
    let mut stored = selection(dir)?;
    let transcript = transcript_words(dir)?;
    let mut numbers = numbers.to_vec();
    numbers.sort_unstable();
    numbers.dedup();
    if numbers.len() < 2 {
        return Err("choose at least two clips to combine".into());
    }
    let mut parts = Vec::new();
    for &n in &numbers {
        let clip = n.checked_sub(1).and_then(|i| stored.get(i));
        let clip = clip.ok_or_else(|| format!("there is no clip {n}"))?;
        parts.push(from_json(clip, &transcript)?);
    }
    parts.sort_by(|a, b| a.start.total_cmp(&b.start));

    let clip = with_segments(&Value::Null, &joined(&parts, &transcript, &numbers));
    validate(&clip)?;
    let mut new = Map::new();
    new.insert("combined_from".into(), json!(numbers));
    apply(&mut new, &clip, &transcript);
    for n in numbers {
        if let Some(Value::Object(single)) = stored.get_mut(n - 1) {
            single.insert("discarded".into(), Value::Bool(true));
            single.remove("discard_reason");
        }
    }
    stored.push(Value::Object(new));
    write_selection(dir, &stored)?;
    Ok(stored.len())
}

/// Undo [`combine`]: the clips of the combined clip `number` come back, and it is set aside. It
/// stays in the selection, so that no number is given twice.
///
/// # Errors
/// Not a combined clip, or a file that cannot be read or written.
pub fn split(dir: &Path, number: usize) -> Result<(), String> {
    let mut stored = selection(dir)?;
    let clip = number.checked_sub(1).and_then(|i| stored.get_mut(i));
    let numbers: Vec<usize> = clip
        .as_ref()
        .and_then(|c| c.get("combined_from"))
        .and_then(|n| serde_json::from_value(n.clone()).ok())
        .ok_or_else(|| format!("clip {number} is not a combined clip"))?;
    if let Some(Value::Object(combined)) = clip {
        combined.insert("discarded".into(), Value::Bool(true));
    }
    for n in numbers {
        if let Some(Value::Object(single)) = n.checked_sub(1).and_then(|i| stored.get_mut(i)) {
            single.remove("discarded");
        }
    }
    write_selection(dir, &stored)
}

/// The combined clip of `parts`, which are in time order and not empty.
fn joined(parts: &[ReviewClip], transcript: &[Word], numbers: &[usize]) -> ReviewClip {
    // Pauses decided in one editor stay decided. The other clips then lose the pauses the core
    // would have cut; otherwise the core cuts the pauses of the combined clip as usual.
    let decided = parts.iter().any(|c| c.cuts_decided);
    let mut kept: Vec<Segment> = parts.iter().flat_map(|c| segments(c, decided)).collect();
    kept.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut segments: Vec<Segment> = Vec::new();
    for mut s in kept {
        // Nothing is shown twice: where clips overlap, the earlier one counts
        if let Some(last) = segments.last() {
            s.start = s.start.max(last.end);
        }
        if s.end - s.start >= MIN_PART_SECONDS {
            segments.push(s);
        }
    }
    let first = &parts[0];
    let start = segments.first().map_or(first.start, |s| s.start);
    let end = segments.last().map_or(first.end, |s| s.end);

    let mut sfx: Vec<Sfx> = Vec::new();
    for c in parts {
        for s in &c.sfx {
            let at = round2(c.start + s.at - start);
            let known = sfx
                .iter()
                .any(|o| o.file == s.file && (o.at - at).abs() < 0.01);
            if at >= 0.0 && at < end - start && !known {
                sfx.push(Sfx {
                    file: s.file.clone(),
                    at,
                });
            }
        }
    }
    let words_edited = parts.iter().any(|c| c.words_edited);
    ReviewClip {
        start,
        end,
        sfx,
        words: if words_edited {
            words(parts, transcript)
        } else {
            Vec::new()
        },
        words_edited,
        removed: Vec::new(),
        segments,
        cuts_decided: decided,
        discarded: false,
        discard_reason: None,
        // Chosen by the user: not dropped as a duplicate of a Twitch clip (#328)
        duplicate: Some(false),
        combined_from: numbers.to_vec(),
        ..first.clone()
    }
}

/// The kept parts of a clip; with `decided` also without the pauses the core cuts by itself.
fn segments(c: &ReviewClip, decided: bool) -> Vec<Segment> {
    let (mut out, mut without) = if c.segments.is_empty() {
        let whole = Segment {
            start: c.start,
            end: c.end,
            layout: None,
            crop: None,
        };
        (vec![whole], c.removed.clone())
    } else {
        (c.segments.clone(), Vec::new())
    };
    if decided && !c.cuts_decided {
        without.extend(&c.pause_cuts);
    }
    for [a, b] in without {
        out = out
            .into_iter()
            .flat_map(|s| {
                [
                    Segment {
                        end: s.end.min(a),
                        ..s
                    },
                    Segment {
                        start: s.start.max(b),
                        ..s
                    },
                ]
            })
            .filter(|s| s.end - s.start >= MIN_PART_SECONDS)
            .collect();
    }
    out
}

/// The words of every clip as they are, and those of the transcript between the clips, so that a
/// part can still be made longer in the editor.
fn words(parts: &[ReviewClip], transcript: &[Word]) -> Vec<Word> {
    let taken = |w: &Word, before: &[ReviewClip]| before.iter().any(|c| in_clip(w, c.start, c.end));
    let mut out: Vec<Word> = transcript
        .iter()
        .filter(|w| !taken(w, parts))
        .cloned()
        .collect();
    for (i, c) in parts.iter().enumerate() {
        out.extend(c.words.iter().filter(|w| !taken(w, &parts[..i])).cloned());
    }
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    out
}
