//! The clip selection of one VOD for the review before rendering (#33).
//!
//! The core writes `selection.json` next to the VOD's transcript. The review reads it together
//! with the transcript's words and writes the edits back into the same objects, so fields the
//! app does not know survive. Music and sound effects are stored by name; the core looks the
//! files up when it renders. Subtitle words are stored in a clip only when they differ from
//! the transcript and the review marks them as edited.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use combine::MAX_SPAN_SECONDS;

/// Longest clip the review accepts, in seconds.
pub const MAX_CLIP_SECONDS: f64 = 600.0;
/// Height of the portrait frame the hook and subtitle heights refer to.
const FRAME_HEIGHT: i32 = 1920;
/// Latest second of a track the music may start at.
const MUSIC_OFFSET_MAX: f64 = 3600.0;
/// Range of a clip's own music loudness, as for `audio.music_lufs`.
const MUSIC_LUFS_MIN: i32 = -60;
const MUSIC_LUFS_MAX: i32 = -6;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Word {
    /// Seconds in the VOD.
    pub start: f64,
    pub end: f64,
    pub word: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sfx {
    /// Name in the sound effects folder, with `/`.
    pub file: String,
    /// Seconds after the clip start.
    pub at: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    Crop,
    Split,
    Fullcam,
    Blur,
}

/// A rectangle in 0–1 of the source frame.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// The parts of the picture chosen for the camera and the game.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Crop {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facecam: Option<Rect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<Rect>,
}

/// A part of the source the clip keeps (#306), in VOD seconds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub start: f64,
    pub end: f64,
    /// `None`: automatic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<Layout>,
    /// Only with a layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<Crop>,
}

/// The part of the picture a render used, 0–1 of the source; without `y` and `h` the full height.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct PlanParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub w: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<Rect>,
}

/// A layout the last render used (#308), in VOD seconds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PlanSegment {
    pub start: f64,
    pub end: f64,
    pub layout: Layout,
    #[serde(default)]
    pub params: PlanParams,
}

/// Why the user discarded a suggestion (#475); the core puts it into words (`learned.py`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscardReason {
    Boring,
    NoContext,
    NoPayoff,
    TooLong,
    TooShort,
    /// The moment itself is fine, but the user does not want to post it.
    Unwanted,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)] // independent fields of the stored clip
pub struct ReviewClip {
    /// Seconds in the VOD.
    pub start: f64,
    pub end: f64,
    pub title: String,
    /// Title overlay text (`overlay` in `selection.json`).
    pub hook: String,
    pub caption: String,
    /// Why the clip was chosen; read only.
    #[serde(default)]
    pub reason: String,
    /// Name in the music folder; empty for none.
    pub music: String,
    /// "No music" chosen on purpose (#223): no track is added, even with `music_always`.
    /// Without it an empty `music` means "automatic".
    #[serde(default)]
    pub no_music: bool,
    /// Loudness of the music in this clip (#260); `None` takes `audio.music_lufs`.
    #[serde(default)]
    pub music_lufs: Option<i32>,
    /// Second of the track the music starts at (#314); `None` is its beginning.
    #[serde(default)]
    pub music_offset: Option<f64>,
    pub sfx: Vec<Sfx>,
    /// The subtitle words in the clip.
    pub words: Vec<Word>,
    /// The words were edited instead of coming from the transcript. Unless set, saving drops
    /// `words` and the core takes the transcript's words for the (maybe new) range.
    #[serde(default)]
    pub words_edited: bool,
    /// Length after jump cuts (#124) as planned at the selection; read only. `None` without cuts
    /// or once start or end were changed.
    #[serde(default)]
    pub cut_seconds: Option<f64>,
    /// Not rendered (#169): kept in the selection so it can be taken back.
    #[serde(default)]
    pub discarded: bool,
    /// Why, if the user said so (#475).
    #[serde(default)]
    pub discard_reason: Option<DiscardReason>,
    /// Start and end as they were suggested, once the user changed them (#475); read only.
    #[serde(default)]
    pub suggested: Option<[f64; 2]>,
    /// The app discarded it because the user already made the moment from a Twitch clip (#328);
    /// `false` once the user took it back, so it is not discarded again. `None`: not looked at.
    #[serde(default)]
    pub duplicate: Option<bool>,
    /// Ranges cut out by hand (#261), `[start, end]` in VOD seconds.
    #[serde(default)]
    pub removed: Vec<[f64; 2]>,
    /// The kept parts with a layout each (#306), in time order; empty when not edited. `start`,
    /// `end` and `removed` are derived from them.
    #[serde(default)]
    pub segments: Vec<Segment>,
    /// The pause cuts were decided in the editor: the core takes the segments as they are.
    #[serde(default)]
    pub cuts_decided: bool,
    /// Ranges the core leaves out by itself (#308), in VOD seconds; read-only, and gone when
    /// the times change.
    #[serde(default)]
    pub pause_cuts: Vec<[f64; 2]>,
    /// The layouts of the last render (#308); read-only, empty before it.
    #[serde(default)]
    pub layout_plan: Vec<PlanSegment>,
    /// Centre of the hook moved by hand (#225), in pixels of the 1920 px high frame; `None`
    /// follows the seam.
    #[serde(default)]
    pub hook_y: Option<i32>,
    /// When the hook shows (#313), in seconds of the finished clip; `None` is the clip's own
    /// start or end.
    #[serde(default)]
    pub hook_start: Option<f64>,
    #[serde(default)]
    pub hook_end: Option<f64>,
    /// Centre of the subtitles moved by hand (#225); `None` takes `subtitles.y`.
    #[serde(default)]
    pub subtitle_y: Option<i32>,
    /// Length of the Twitch clip the clip comes from (#237); read only. The end cannot go past it.
    #[serde(default)]
    pub source_seconds: Option<f64>,
    /// Numbers (from 1) of the clips this one was combined from (#555); read only.
    #[serde(default)]
    pub combined_from: Vec<usize>,
}

/// `vod_id` is a Twitch VOD id (digits only), so it is safe as a folder name.
#[must_use]
pub fn valid_vod_id(vod_id: &str) -> bool {
    !vod_id.is_empty() && vod_id.len() <= 20 && vod_id.bytes().all(|b| b.is_ascii_digit())
}

/// The clips of the VOD whose data folder is `dir`.
///
/// # Errors
/// No selection yet, or a file that cannot be read.
pub fn load(dir: &Path) -> Result<Vec<ReviewClip>, String> {
    let words = transcript_words(dir)?;
    selection(dir)?
        .iter()
        .map(|c| from_json(c, &words))
        .collect()
}

/// Write the edited clips back. The number of clips must stay the same.
///
/// # Errors
/// Invalid clips, or a file that cannot be read or written.
pub fn save(dir: &Path, clips: &[ReviewClip]) -> Result<(), String> {
    let mut stored = selection(dir)?;
    if stored.len() != clips.len() {
        return Err(format!(
            "the selection has {} clips, not {}",
            stored.len(),
            clips.len()
        ));
    }
    let clips: Vec<ReviewClip> = stored
        .iter()
        .zip(clips)
        .map(|(old, c)| with_segments(old, c))
        .collect();
    for (i, c) in clips.iter().enumerate() {
        validate(c).map_err(|e| format!("clip {}: {e}", i + 1))?;
    }
    let words = transcript_words(dir)?;
    for (target, c) in stored.iter_mut().zip(&clips) {
        let Value::Object(obj) = target else {
            return Err("selection.json: a clip is not an object".into());
        };
        apply(obj, c, &words);
    }
    write_selection(dir, &stored)
}

/// Change only the caption of clip `number` (from 1), so that rendering it again keeps the one from
/// the gallery (#478). Nothing happens without a selection, or when that number now holds another
/// passage than `start` to `end`.
///
/// # Errors
/// If the selection cannot be read or written.
pub fn set_caption(
    dir: &Path,
    number: usize,
    [start, end]: [f64; 2],
    caption: &str,
) -> Result<(), String> {
    if !dir.join("selection.json").is_file() {
        return Ok(());
    }
    let mut stored = selection(dir)?;
    let Some(Value::Object(clip)) = number.checked_sub(1).and_then(|i| stored.get_mut(i)) else {
        return Ok(());
    };
    let time = |k: &str| clip.get(k).and_then(Value::as_f64).unwrap_or_default();
    if time("end") <= start || time("start") >= end {
        return Ok(());
    }
    clip.insert("caption".into(), json!(caption));
    write_selection(dir, &stored)
}

/// Change the caption of the clip `name` (`01_title.mp4`) in the `captions.md` of a VOD's output
/// folder (#492), which the core writes at the end of a run (`_note` in `main.py`). Nothing happens
/// without the file or when it does not list the clip.
///
/// # Errors
/// If the file cannot be read or written.
pub fn set_listed_caption(out_dir: &Path, name: &str, caption: &str) -> Result<(), String> {
    let file = out_dir.join("captions.md");
    if !file.is_file() {
        return Ok(());
    }
    let failed = |e: std::io::Error| format!("{}: {e}", file.display());
    let stored = std::fs::read_to_string(&file).map_err(failed)?;
    let Some(text) = with_listed_caption(&stored, name, caption) else {
        return Ok(());
    };
    if text == stored {
        return Ok(());
    }
    let tmp = file.with_added_extension("tmp");
    std::fs::write(&tmp, text).map_err(failed)?;
    std::fs::rename(&tmp, &file).map_err(failed)
}

/// The text of `captions.md` with another caption for the clip `name`; none if it is not listed.
/// A caption may have several lines: it ends at the line with the music.
fn with_listed_caption(stored: &str, name: &str, caption: &str) -> Option<String> {
    const CAPTION: &str = "\n- Caption: ";
    let text = stored.replace("\r\n", "\n");
    let heading = format!("\n## {name}\n");
    let clip = text.find(&heading)? + heading.len();
    let from = clip + text[clip..].find(CAPTION)? + CAPTION.len();
    let to = from + text[from..].find("\n- Musik: ")?;
    let caption = caption.replace("\r\n", "\n");
    let new = format!("{}{caption}{}", &text[..from], &text[to..]);
    // Python writes the line ends of the system
    Some(if stored.contains("\r\n") {
        new.replace('\n', "\r\n")
    } else {
        new
    })
}

fn write_selection(dir: &Path, stored: &[Value]) -> Result<(), String> {
    let text = serde_json::to_string_pretty(stored).map_err(|e| e.to_string())?;
    let file = dir.join("selection.json");
    let tmp = dir.join("selection.json.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &file).map_err(|e| format!("{}: {e}", file.display()))
}

/// The clip with its times taken from its segments, rounded as they are stored. A gap shorter than
/// a cut may be is closed. Segments that came back unchanged while the times were edited are from
/// a view that does not know them: the times count and the segments go.
fn with_segments(stored: &Value, c: &ReviewClip) -> ReviewClip {
    let mut c = c.clone();
    let same = |k: &str, v: f64| stored.get(k).and_then(Value::as_f64) == Some(round2(v));
    let times_edited = !same("start", c.start)
        || !same("end", c.end)
        || removed_in(&c.removed, c.start, c.end) != ranges_of(stored, "removed");
    if times_edited && c.segments == segments_of(stored) {
        c.segments.clear();
    }
    for s in &mut c.segments {
        s.start = round2(s.start);
        s.end = round2(s.end);
    }
    for i in 1..c.segments.len() {
        let next = c.segments[i].start;
        let gap = next - c.segments[i - 1].end;
        if gap > 0.0 && gap < MIN_REMOVED_SECONDS - 1e-6 {
            c.segments[i - 1].end = next;
        }
    }
    if let (Some(first), Some(last)) = (c.segments.first(), c.segments.last()) {
        (c.start, c.end) = (first.start, last.end);
        c.removed = c
            .segments
            .windows(2)
            .filter(|w| w[1].start > w[0].end)
            .map(|w| [w[0].end, w[1].start])
            .collect();
    } else {
        c.cuts_decided = false;
    }
    c
}

fn valid_rect(r: Rect) -> bool {
    [r.x, r.y].iter().all(|v| (0.0..=1.0).contains(v))
        && [r.w, r.h].iter().all(|v| *v > 0.0 && *v <= 1.0)
}

fn validate_segments(segments: &[Segment]) -> Result<(), String> {
    let finite = |s: &Segment| s.start.is_finite() && s.end.is_finite() && s.start >= 0.0;
    if segments.iter().any(|s| !finite(s) || s.end <= s.start) {
        return Err("a segment must end after it starts".into());
    }
    if segments.windows(2).any(|w| w[1].start < w[0].end) {
        return Err("the segments must be in time order and must not overlap".into());
    }
    for s in segments {
        let Some(crop) = s.crop else { continue };
        if s.layout.is_none() {
            return Err("a segment with a crop needs a layout".into());
        }
        let mut rects = [crop.facecam, crop.game].into_iter().flatten().peekable();
        if rects.peek().is_none() || !rects.all(valid_rect) {
            return Err("a crop must lie between 0 and 1 of the picture".into());
        }
    }
    Ok(())
}

fn validate(c: &ReviewClip) -> Result<(), String> {
    validate_segments(&c.segments)?;
    let finite = [c.start, c.end].iter().all(|t| t.is_finite());
    if !finite || c.start < 0.0 || c.end <= c.start {
        return Err("the end must be after the start".into());
    }
    // The time between combined clips is cut out and does not count (#555)
    let (span, left_out) = if c.combined_from.is_empty() {
        (MAX_CLIP_SECONDS, 0.0)
    } else {
        let cut = removed_in(&c.removed, c.start, c.end);
        (MAX_SPAN_SECONDS, cut.iter().map(|[a, b]| b - a).sum())
    };
    if c.end - c.start > span {
        return Err(format!("longer than {span} s"));
    }
    if c.end - c.start - left_out > MAX_CLIP_SECONDS {
        return Err(format!("longer than {MAX_CLIP_SECONDS} s"));
    }
    if c.music_lufs
        .is_some_and(|l| !(MUSIC_LUFS_MIN..=MUSIC_LUFS_MAX).contains(&l))
    {
        return Err(format!(
            "the music loudness must be between {MUSIC_LUFS_MIN} and {MUSIC_LUFS_MAX} LUFS"
        ));
    }
    if c.music_offset
        .is_some_and(|at| !(0.0..=MUSIC_OFFSET_MAX).contains(&at))
    {
        return Err(format!(
            "the music must start between 0 and {MUSIC_OFFSET_MAX} s into the track"
        ));
    }
    if [c.hook_y, c.subtitle_y]
        .into_iter()
        .flatten()
        .any(|y| !(0..=FRAME_HEIGHT).contains(&y))
    {
        return Err(format!("a height must be between 0 and {FRAME_HEIGHT}"));
    }
    let hook_start = c.hook_start.unwrap_or(0.0);
    let hook_end = c.hook_end.unwrap_or(f64::MAX);
    if !hook_start.is_finite()
        || !hook_end.is_finite()
        || hook_start < 0.0
        || round2(hook_end) <= round2(hook_start)
    {
        return Err("the hook must end after it starts".into());
    }
    if c.removed
        .iter()
        .any(|[a, b]| !a.is_finite() || !b.is_finite() || b <= a)
    {
        return Err("a cut range must end after it starts".into());
    }
    if c.sfx
        .iter()
        .any(|s| !s.at.is_finite() || s.at < 0.0 || s.at >= c.end - c.start)
    {
        return Err("a sound effect lies outside the clip".into());
    }
    Ok(())
}

fn apply(obj: &mut Map<String, Value>, c: &ReviewClip, transcript: &[Word]) {
    let moved = |k: &str, v: f64| obj.get(k).and_then(Value::as_f64) != Some(round2(v));
    if moved("start", c.start) || moved("end", c.end) {
        // Planned for the old range
        obj.remove("cut_seconds");
        obj.remove("pause_cuts");
        // The first change shows what the suggestion got wrong (#475)
        if obj.get("times_by_user").is_none()
            && let (Some(start), Some(end)) = (obj.get("start"), obj.get("end"))
        {
            let suggested = json!([start, end]);
            obj.insert("suggested".into(), suggested);
        }
        // Set by hand: the core keeps the length, even above clip_max_seconds (#227)
        obj.insert("times_by_user".into(), Value::Bool(true));
    }
    obj.insert("start".into(), json!(round2(c.start)));
    obj.insert("end".into(), json!(round2(c.end)));
    obj.insert("title".into(), json!(c.title.trim()));
    obj.insert("overlay".into(), json!(c.hook.trim()));
    obj.insert("caption".into(), json!(c.caption));
    // A track chosen by name wins over "No music"
    if c.no_music && c.music.is_empty() {
        obj.insert("music".into(), json!(""));
        obj.insert("no_music".into(), Value::Bool(true));
    } else {
        obj.insert("music".into(), json!(c.music));
        obj.remove("no_music");
    }
    match c.music_lufs {
        Some(l) => obj.insert("music_lufs".into(), json!(l)),
        None => obj.remove("music_lufs"),
    };
    // Chosen for this track: without one it means nothing
    match c.music_offset.map(round2) {
        Some(at) if at > 0.0 && !c.music.is_empty() => obj.insert("music_offset".into(), json!(at)),
        _ => obj.remove("music_offset"),
    };
    let sfx: Vec<Value> = c
        .sfx
        .iter()
        .map(|s| json!({ "file": s.file, "at": round2(s.at) }))
        .collect();
    obj.insert("sfx_paths".into(), Value::Array(sfx));
    for (key, value) in [("hook_y", c.hook_y), ("subtitle_y", c.subtitle_y)] {
        match value {
            Some(y) => obj.insert(key.into(), json!(y)),
            None => obj.remove(key),
        };
    }
    for (key, value) in [("hook_start", c.hook_start), ("hook_end", c.hook_end)] {
        match value {
            Some(t) => obj.insert(key.into(), json!(round2(t))),
            None => obj.remove(key),
        };
    }
    let removed = removed_in(&c.removed, c.start, c.end);
    if removed.is_empty() {
        obj.remove("removed");
    } else {
        obj.insert("removed".into(), json!(removed));
    }
    if c.segments.is_empty() {
        obj.remove("segments");
    } else {
        obj.insert("segments".into(), json!(c.segments));
    }
    if c.cuts_decided {
        obj.insert("cuts_decided".into(), Value::Bool(true));
    } else {
        obj.remove("cuts_decided");
    }
    if c.discarded {
        obj.insert("discarded".into(), Value::Bool(true));
    } else {
        obj.remove("discarded");
    }
    match c.discard_reason {
        Some(why) if c.discarded => obj.insert("discard_reason".into(), json!(why)),
        _ => obj.remove("discard_reason"),
    };
    if let Some(duplicate) = c.duplicate {
        obj.insert("duplicate".into(), Value::Bool(duplicate));
    } else {
        obj.remove("duplicate");
    }
    let words: Vec<Word> = c
        .words
        .iter()
        .filter(|w| in_clip(w, c.start, c.end))
        .cloned()
        .collect();
    if !c.words_edited || words == words_in(transcript, c.start, c.end) {
        obj.remove("words");
    } else {
        obj.insert("words".into(), json!(words));
    }
}

fn from_json(c: &Value, transcript: &[Word]) -> Result<ReviewClip, String> {
    let num = |k: &str| c.get(k).and_then(Value::as_f64);
    let text = |k: &str| c.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
    let int = |k: &str| {
        c.get(k)
            .and_then(Value::as_i64)
            .and_then(|v| i32::try_from(v).ok())
    };
    let (Some(start), Some(end)) = (num("start"), num("end")) else {
        return Err("selection.json: a clip has no start or end".into());
    };
    let sfx = c
        .get("sfx_paths")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|s| {
                    Some(Sfx {
                        file: s.get("file")?.as_str()?.to_owned(),
                        at: s.get("at")?.as_f64()?,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let own: Option<Vec<Word>> = c
        .get("words")
        .and_then(|w| serde_json::from_value(w.clone()).ok());
    Ok(ReviewClip {
        start,
        end,
        title: text("title"),
        hook: text("overlay"),
        caption: text("caption"),
        reason: text("reason"),
        music: text("music"),
        no_music: c.get("no_music").and_then(Value::as_bool) == Some(true),
        music_offset: num("music_offset"),
        music_lufs: c
            .get("music_lufs")
            .and_then(Value::as_i64)
            .and_then(|l| i32::try_from(l).ok()),
        sfx,
        words_edited: own.is_some(),
        words: own.unwrap_or_else(|| words_in(transcript, start, end)),
        cut_seconds: num("cut_seconds"),
        discarded: c.get("discarded").and_then(Value::as_bool) == Some(true),
        discard_reason: c
            .get("discard_reason")
            .and_then(|r| serde_json::from_value(r.clone()).ok()),
        suggested: c
            .get("suggested")
            .and_then(|r| serde_json::from_value(r.clone()).ok()),
        duplicate: c.get("duplicate").and_then(Value::as_bool),
        hook_y: int("hook_y"),
        hook_start: num("hook_start"),
        hook_end: num("hook_end"),
        subtitle_y: int("subtitle_y"),
        removed: ranges_of(c, "removed"),
        pause_cuts: ranges_of(c, "pause_cuts"),
        layout_plan: c
            .get("layout_plan")
            .and_then(|p| serde_json::from_value(p.clone()).ok())
            .unwrap_or_default(),
        segments: segments_of(c),
        cuts_decided: c.get("cuts_decided").and_then(Value::as_bool) == Some(true),
        source_seconds: num("source_seconds"),
        combined_from: c
            .get("combined_from")
            .and_then(|n| serde_json::from_value(n.clone()).ok())
            .unwrap_or_default(),
    })
}

fn ranges_of(c: &Value, key: &str) -> Vec<[f64; 2]> {
    c.get(key)
        .and_then(|r| serde_json::from_value(r.clone()).ok())
        .unwrap_or_default()
}

fn segments_of(c: &Value) -> Vec<Segment> {
    c.get("segments")
        .and_then(|s| serde_json::from_value(s.clone()).ok())
        .unwrap_or_default()
}

fn selection(dir: &Path) -> Result<Vec<Value>, String> {
    let file = dir.join("selection.json");
    let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))
}

/// All words of the transcript; none when it is missing.
fn transcript_words(dir: &Path) -> Result<Vec<Word>, String> {
    #[derive(Deserialize)]
    struct Segment {
        #[serde(default)]
        words: Vec<Word>,
    }
    #[derive(Deserialize)]
    struct Transcript {
        segments: Vec<Segment>,
    }
    let file = dir.join("transcript.json");
    let Ok(text) = std::fs::read_to_string(&file) else {
        return Ok(Vec::new());
    };
    let t: Transcript =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(t.segments.into_iter().flat_map(|s| s.words).collect())
}

/// The words the core puts into a clip's subtitles (same rule as `render.build_ass`).
/// Shortest range cut out by hand that is kept, in seconds.
const MIN_REMOVED_SECONDS: f64 = 0.2;

/// The ranges cut out by hand, inside the clip, sorted and joined where they overlap.
fn removed_in(ranges: &[[f64; 2]], start: f64, end: f64) -> Vec<[f64; 2]> {
    let mut inside: Vec<[f64; 2]> = ranges
        .iter()
        .map(|[a, b]| [round2(a.max(start)), round2(b.min(end))])
        .filter(|[a, b]| b - a >= MIN_REMOVED_SECONDS - 1e-6) // 0.29 - 0.09 is just below 0.2
        .collect();
    inside.sort_by(|x, y| x[0].total_cmp(&y[0]));
    let mut out: Vec<[f64; 2]> = Vec::new();
    for [a, b] in inside {
        match out.last_mut() {
            Some(last) if a <= last[1] => last[1] = last[1].max(b),
            _ => out.push([a, b]),
        }
    }
    out
}

fn in_clip(w: &Word, start: f64, end: f64) -> bool {
    w.end > start && w.start < end && !w.word.trim().is_empty()
}

fn words_in(words: &[Word], start: f64, end: f64) -> Vec<Word> {
    words
        .iter()
        .filter(|w| in_clip(w, start, end))
        .cloned()
        .collect()
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

pub mod chat;
pub mod combine;
pub mod proxy;

#[cfg(test)]
mod tests;

/// Seconds of the VOD before and after a clip in its preview (#169).
pub const PREVIEW_MARGIN: f64 = 3.0;
/// Quality of a preview section: enough to judge the moment, quick to fetch.
pub const PREVIEW_QUALITY: &str = "480p30";

/// Where `TwitchDownloaderCLI` keeps the parts of the section `file`. Its own folder: the review
/// downloads two previews at a time, and the parts are deleted after each (like #369 in the core).
#[must_use]
pub fn section_temp(file: &Path) -> PathBuf {
    file.with_extension("tmp")
}

/// Where the preview of a clip plays from: `file`, from `start` to `end` seconds in that file.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Preview {
    pub file: std::path::PathBuf,
    pub start: f64,
    pub end: f64,
    /// The section of the VOD (whole seconds) to download into `file` first, if it is not there.
    #[serde(skip)]
    pub fetch: Option<(u64, u64)>,
}

/// What went wrong, from `TwitchDownloaderCLI`'s error output (#319): the message of the innermost
/// exception (an unhandled .NET exception prints its stack trace after it), else the last
/// `[ERROR]` line, else the last line.
#[must_use]
pub fn downloader_error(stderr: &str) -> &str {
    fn message(line: &str) -> &str {
        line.split_once(": ").map_or(line, |(_, m)| m)
    }
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    lines
        .iter()
        .rev()
        .find_map(|l| l.strip_prefix("---> "))
        .or_else(|| {
            lines
                .iter()
                .find_map(|l| l.strip_prefix("Unhandled exception. "))
        })
        .map(message)
        .or_else(|| {
            lines
                .iter()
                .rev()
                .find(|l| l.starts_with("[ERROR]"))
                .copied()
        })
        .or_else(|| lines.last().copied())
        .unwrap_or("")
}

/// The preview of clip `number` (1-based) of the VOD in `dir`, for the times shown in the review
/// (maybe not saved yet): the local `vod.mp4` (a Twitch clip's `clip.mp4`, #292) if there is one,
/// otherwise a section with
/// [`PREVIEW_MARGIN`] around the clip in `preview/`.
///
/// # Errors
/// Times the review would not accept.
pub fn preview(dir: &Path, number: usize, start: f64, end: f64) -> Result<Preview, String> {
    let finite = start.is_finite() && end.is_finite();
    if !finite || start < 0.0 || end <= start || end - start > MAX_SPAN_SECONDS {
        return Err("the end must be after the start".into());
    }
    let local = ["vod.mp4", "clip.mp4"]
        .map(|name| dir.join(name))
        .into_iter()
        .find(|f| std::fs::metadata(f).is_ok_and(|m| m.len() > 0));
    if let Some(vod) = local {
        return Ok(Preview {
            file: vod,
            start,
            end,
            fetch: None,
        });
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "checked to be finite and not negative above"
    )]
    let (from, to) = (
        (start - PREVIEW_MARGIN).max(0.0).floor() as u64,
        (end + PREVIEW_MARGIN).ceil() as u64,
    );
    let file = dir
        .join("preview")
        .join(format!("{number:02}_{from}_{to}.mp4"));
    #[expect(clippy::cast_precision_loss, reason = "seconds of a VOD")]
    let offset = from as f64;
    let fetch = (!std::fs::metadata(&file).is_ok_and(|m| m.len() > 0)).then_some((from, to));
    Ok(Preview {
        file,
        start: start - offset,
        end: end - offset,
        fetch,
    })
}
