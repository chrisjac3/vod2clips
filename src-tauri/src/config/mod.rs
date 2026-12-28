//! Settings file (ADR 0004): `%APPDATA%\VOD2Clips\config.json` with `schema_version`, migrated step
//! by step on load (the previous file is kept as `config.json.bak-v<N>`), validated with field paths,
//! unknown keys preserved. Each core run gets a resolved snapshot with the paths (`write_core_config`).

mod pipeline;

use std::fmt;
use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

pub use pipeline::*;

use crate::references::Reference;

/// Current version of the settings file.
pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Config {
    pub schema_version: u32,
    pub app: App,
    pub pipeline: Pipeline,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            app: App::default(),
            pipeline: Pipeline::default(),
            extra: Map::new(),
        }
    }
}

/// Settings of the app itself (not passed to the core).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent on/off settings stored as JSON booleans"
)]
pub struct App {
    /// UI language `de` or `en`; empty follows the OS.
    pub locale: String,
    /// Where finished clips go; empty means `VOD2Clips` in the user's videos folder.
    pub output_dir: String,
    /// Where the runtime, tools, VOD data, the state DB and logs go; empty means
    /// `%LOCALAPPDATA%\VOD2Clips`.
    pub data_dir: String,
    /// Closing the window hides it to the tray instead of quitting.
    pub close_to_tray: bool,
    /// A desktop notification when a VOD is done or failed (while the window is not focused).
    pub notifications: bool,
    /// How new VODs are checked for daily (#30).
    pub daily_check: DailyCheck,
    /// When the scheduled task runs, `HH:MM` (24 h).
    pub daily_check_time: String,
    /// Stop after the selection so the clips can be reviewed before rendering (#33).
    pub review_before_render: bool,
    /// The dashboard shows Claude Code's token usage (#166); the usage log is written either way.
    pub show_usage: bool,
    /// The clip whose frame the subtitle and hook previews show, as `<vod id>/<number>` (#165):
    /// empty is the newest clip, `none` the plain background.
    pub preview_clip: String,
    /// The first-run wizard was finished or closed (#504): the app does not start in it again.
    pub setup_done: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// How VOD2Clips looks for new VODs every day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DailyCheck {
    /// Only when the user starts it.
    #[default]
    Off,
    /// A Windows scheduled task starts the app without a window (`--check`).
    Task,
    /// The app starts with Windows into the tray and checks once a day.
    Autostart,
}

/// `HH:MM` (24 h) as hour and minute.
#[must_use]
pub fn parse_time(text: &str) -> Option<(u8, u8)> {
    let (h, m) = text.trim().split_once(':')?;
    if h.len() != 2 || m.len() != 2 {
        return None;
    }
    let (h, m): (u8, u8) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some((h, m))
}

impl Default for App {
    fn default() -> Self {
        Self {
            locale: String::new(),
            output_dir: String::new(),
            data_dir: String::new(),
            close_to_tray: false,
            notifications: true,
            daily_check: DailyCheck::Off,
            daily_check_time: "06:00".into(),
            review_before_render: false,
            show_usage: false,
            preview_clip: String::new(),
            setup_done: false,
            extra: Map::new(),
        }
    }
}

/// One invalid setting: JSON path (e.g. `pipeline.audio.sfx_volume`) and what is wrong.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FieldError {
    pub path: String,
    pub message: String,
}

impl fmt::Display for FieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.message)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("settings file: {0}")]
    Io(#[from] std::io::Error),
    #[error("settings file is not valid JSON: {0}")]
    Syntax(serde_json::Error),
    #[error("settings file was written by a newer version (schema {0})")]
    TooNew(u64),
    #[error("invalid settings: {}", .0.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    Invalid(Vec<FieldError>),
}

/// Parse and validate a settings document that is already at [`SCHEMA_VERSION`].
///
/// # Errors
/// [`ConfigError::Invalid`] with the path of the first type error or of every out-of-range value.
pub fn parse(value: Value) -> Result<Config, ConfigError> {
    let config: Config = serde_path_to_error::deserialize(value).map_err(|e| {
        ConfigError::Invalid(vec![FieldError {
            path: e.path().to_string(),
            message: e.inner().to_string(),
        }])
    })?;
    let errors = validate(&config);
    if errors.is_empty() {
        Ok(config)
    } else {
        Err(ConfigError::Invalid(errors))
    }
}

/// Upgrade a settings document to [`SCHEMA_VERSION`]. Returns the version it had.
///
/// v0 is the original pipeline's flat `config.json` (no `schema_version`): it becomes `pipeline`.
///
/// # Errors
/// [`ConfigError::TooNew`] for a file from a newer app.
pub fn migrate(value: Value) -> Result<(Value, u64), ConfigError> {
    let from = value
        .get("schema_version")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if from > u64::from(SCHEMA_VERSION) {
        return Err(ConfigError::TooNew(from));
    }
    let mut value = value;
    if from == 0 {
        value = json!({ "schema_version": 1, "pipeline": value });
    }
    // Future steps: if version == 1 { …; value["schema_version"] = 2 } and so on.
    Ok((value, from))
}

/// Reads and writes the settings file.
pub struct ConfigStore {
    path: PathBuf,
}

impl ConfigStore {
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Load the settings; defaults if the file does not exist. An older file is migrated, saved,
    /// and the previous version kept as `config.json.bak-v<N>`.
    ///
    /// # Errors
    /// Unreadable file, invalid JSON, a newer schema, or invalid values.
    pub fn load(&self) -> Result<Config, ConfigError> {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
            Err(e) => return Err(e.into()),
        };
        let raw: Value = serde_json::from_str(&text).map_err(ConfigError::Syntax)?;
        let (migrated, from) = migrate(raw)?;
        let config = parse(migrated)?;
        if from < u64::from(SCHEMA_VERSION) {
            std::fs::copy(&self.path, self.backup_path(from))?;
            self.save(&config)?;
            tracing::info!(from, to = SCHEMA_VERSION, "settings migrated");
        }
        Ok(config)
    }

    /// Validate and write atomically (temp file + rename).
    ///
    /// # Errors
    /// Invalid values or a failed write.
    ///
    /// # Panics
    /// Never: the settings types always serialize.
    pub fn save(&self, config: &Config) -> Result<(), ConfigError> {
        let errors = validate(config);
        if !errors.is_empty() {
            return Err(ConfigError::Invalid(errors));
        }
        write_json_atomic(
            &self.path,
            &serde_json::to_value(config).expect("settings serialize"),
        )
    }

    #[must_use]
    pub fn backup_path(&self, version: u64) -> PathBuf {
        let mut name = self.path.file_name().unwrap_or_default().to_os_string();
        name.push(format!(".bak-v{version}"));
        self.path.with_file_name(name)
    }
}

pub(crate) fn write_json_atomic(path: &Path, value: &Value) -> Result<(), ConfigError> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(
        &tmp,
        serde_json::to_vec_pretty(value).expect("JSON value serializes"),
    )?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Locations the core needs, mirrored from `vod2clips_core.paths` (see `core/README.md`).
#[derive(Debug, Clone, Default, Serialize)]
pub struct CorePaths {
    pub data: PathBuf,
    pub output: PathBuf,
    pub logs: PathBuf,
    pub assets: PathBuf,
    pub models: PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ffmpeg: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ffprobe: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub twitch_downloader: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claude: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codex: Option<PathBuf>,
}

/// Write the resolved settings snapshot for one core run: the pipeline keys plus `paths`
/// the style references (#167) the review decisions to learn from (#324) and
/// the viewers' clips of the VOD (#370).
///
/// # Errors
/// If the file cannot be written.
///
/// # Panics
/// Never: the settings types always serialize.
pub fn write_core_config(
    pipeline: &Pipeline,
    paths: &CorePaths,
    references: &[Reference],
    learned: &[crate::learned::Decision],
    hints: &SelectionHints,
    file: &Path,
) -> Result<(), ConfigError> {
    let mut value = serde_json::to_value(pipeline).expect("settings serialize");
    value["paths"] = serde_json::to_value(paths).expect("paths serialize");
    value["references"] = json!(references);
    value["learned"] = json!(learned);
    value["viewer_clips"] = json!(hints.viewer_clips);
    value["posted"] = json!(hints.posted);
    write_json_atomic(file, &value)
}

/// What the selection of a run may look at besides the VOD itself.
#[derive(Debug, Default)]
pub struct SelectionHints {
    /// The viewers' Twitch clips of the VOD (#370).
    pub viewer_clips: Vec<crate::twitch::ViewerClip>,
    /// How earlier clips did on TikTok (#476).
    pub posted: Vec<crate::db::PostedClip>,
}

/// JSON Schema of the settings file, for the settings UI.
///
/// # Panics
/// Never: a generated schema always serializes.
#[must_use]
pub fn json_schema() -> Value {
    serde_json::to_value(schemars::schema_for!(Config)).expect("schema serializes")
}

const QUALITIES: &[&str] = &[
    "1080p60", "1080p30", "1080p", "936p60", "720p60", "720p30", "720p", "480p", "360p", "160p",
    "audio",
];

/// Collects value errors with their paths below `pipeline`.
struct Checker(Vec<FieldError>);

impl Checker {
    fn check(&mut self, ok: bool, path: &str, message: impl Into<String>) {
        if !ok {
            self.0.push(FieldError {
                path: format!("pipeline.{path}"),
                message: message.into(),
            });
        }
    }

    fn one_of(&mut self, value: &str, allowed: &[&str], path: &str) {
        self.check(
            allowed.contains(&value),
            path,
            format!("must be one of {}", allowed.join(", ")),
        );
    }
}

/// All value errors, each with its path. Types are already checked by deserialization.
#[must_use]
pub fn validate(config: &Config) -> Vec<FieldError> {
    let mut c = Checker(Vec::new());
    check_source(&config.pipeline, &mut c);
    check_selection(&config.pipeline, &mut c);
    check_video(&config.pipeline, &mut c);
    check_logo(&config.pipeline, &mut c);
    check_cuts(&config.pipeline, &mut c);
    check_triggers(&config.pipeline, &mut c);
    check_camera(&config.pipeline, &mut c);
    check_audio(&config.pipeline, &mut c);
    let mut errors = c.0;
    if parse_time(&config.app.daily_check_time).is_none() {
        errors.push(FieldError {
            path: "app.daily_check_time".into(),
            message: "must be a time like 06:00".into(),
        });
    }
    let output = config.app.output_dir.trim();
    if !output.is_empty()
        && let Some(message) = unsafe_output_dir(Path::new(output), std::env::home_dir().as_deref())
    {
        errors.push(FieldError {
            path: "app.output_dir".into(),
            message: message.into(),
        });
    }
    errors
}

/// Why `dir` must not be the output folder, if it must not. The app lets its window read every
/// file below the output folder (to play clips), so that folder must not hold the whole drive,
/// the home folder or the system's own files (#346).
#[must_use]
pub fn unsafe_output_dir(dir: &Path, home: Option<&Path>) -> Option<&'static str> {
    if !dir.is_absolute()
        || dir
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Some("must be a full path without ..");
    }
    let dir = normalized(dir);
    if dir.parent().is_none() {
        return Some("must not be a whole drive; choose a folder on it");
    }
    if let Some(home) = home.map(normalized)
        && home.starts_with(&dir)
    {
        return Some("must not be your home folder or above it; choose a folder in it");
    }
    if system_dirs().iter().any(|s| dir.starts_with(normalized(s))) {
        return Some("must not be a system folder");
    }
    None
}

/// `path` without `.` parts and trailing separators, lower case on Windows (its paths ignore case).
fn normalized(path: &Path) -> PathBuf {
    let clean: PathBuf = path
        .components()
        .filter(|c| !matches!(c, std::path::Component::CurDir))
        .collect();
    if cfg!(windows) {
        PathBuf::from(clean.to_string_lossy().to_lowercase())
    } else {
        clean
    }
}

/// Folders of the system and of installed programs.
fn system_dirs() -> Vec<PathBuf> {
    if cfg!(windows) {
        [
            "SystemRoot",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ProgramData",
        ]
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .chain([
            PathBuf::from(r"C:\Windows"),
            PathBuf::from(r"C:\Program Files"),
        ])
        .collect()
    } else {
        [
            "/bin",
            "/boot",
            "/dev",
            "/etc",
            "/lib",
            "/proc",
            "/sbin",
            "/sys",
            "/usr",
            "/System",
            "/Library",
            "/Applications",
        ]
        .iter()
        .map(PathBuf::from)
        .collect()
    }
}

fn check_source(p: &Pipeline, c: &mut Checker) {
    c.check(
        p.channel.is_empty()
            || p.channel
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_'),
        "channel",
        "must be a Twitch login name (letters, digits, _)",
    );
    c.check(
        p.max_vods_per_run >= 1,
        "max_vods_per_run",
        "must be at least 1",
    );
    c.check(
        p.look_back_vods >= 1,
        "look_back_vods",
        "must be at least 1",
    );
    c.one_of(&p.quality, QUALITIES, "quality");
    c.check(
        (1..=32).contains(&p.download_threads),
        "download_threads",
        "must be between 1 and 32",
    );
    c.check(
        p.parallel_renders <= 8,
        "parallel_renders",
        "must be between 0 and 8",
    );
}

fn check_selection(p: &Pipeline, c: &mut Checker) {
    c.check(p.clips_per_vod >= 1, "clips_per_vod", "must be at least 1");
    c.check(
        p.clips_max_per_vod >= p.clips_per_vod,
        "clips_max_per_vod",
        "must not be smaller than clips_per_vod",
    );
    c.check(
        p.clip_min_seconds >= 1,
        "clip_min_seconds",
        "must be at least 1",
    );
    c.check(
        p.clip_max_seconds > p.clip_min_seconds,
        "clip_max_seconds",
        "must be greater than clip_min_seconds",
    );
    c.check(
        p.candidate_count >= 1,
        "candidate_count",
        "must be at least 1",
    );
    c.check(
        p.candidate_window_seconds >= 10,
        "candidate_window_seconds",
        "must be at least 10",
    );
    for (i, r) in p.chat_reactions.iter().enumerate() {
        c.check(
            !r.trim().is_empty(),
            &format!("chat_reactions[{i}]"),
            "must not be empty",
        );
    }
    for (i, w) in p.transcribe.hotwords.iter().enumerate() {
        c.check(
            !w.trim().is_empty(),
            &format!("transcribe.hotwords[{i}]"),
            "must not be empty",
        );
    }
    for (i, r) in p.transcribe.replacements.iter().enumerate() {
        c.check(
            r.split_once('=')
                .is_some_and(|(wrong, _)| !wrong.trim().is_empty()),
            &format!("transcribe.replacements[{i}]"),
            "must look like wrong = right",
        );
    }
    c.one_of(
        &p.transcribe_mode,
        &["auto", "full", "candidates"],
        "transcribe_mode",
    );
    c.one_of(
        &p.whisper_device,
        &["auto", "cuda", "cpu"],
        "whisper_device",
    );
    c.check(
        p.language.len() >= 2 && p.language.chars().all(|ch| ch.is_ascii_lowercase()),
        "language",
        "must be a language code like de or en",
    );
    for (key, model) in [
        ("whisper_model", &p.whisper_model),
        ("whisper_model_cpu", &p.whisper_model_cpu),
    ] {
        c.check(!model.trim().is_empty(), key, "must not be empty");
    }
    c.check(
        !p.claude_model.trim().is_empty(),
        "claude_model",
        "must not be empty",
    );
    c.check(
        p.claude_timeout_seconds >= 30,
        "claude_timeout_seconds",
        "must be at least 30",
    );
    c.one_of(&p.ai.provider, &["claude", "codex", "local"], "ai.provider");
    c.check(
        !p.ai.cut_model.trim().is_empty(),
        "ai.cut_model",
        "must not be empty",
    );
    c.check(
        crate::local_ai::is_local(&p.ai.local_url),
        "ai.local_url",
        "must be a server on this computer, like http://localhost:11434/v1",
    );
    c.check(
        p.ai.provider != "local" || !p.ai.local_model.trim().is_empty(),
        "ai.local_model",
        "must not be empty for a local model",
    );
}

fn check_camera(p: &Pipeline, c: &mut Checker) {
    c.one_of(
        &p.camera.source,
        &["", "none", "facecam", "vtuber"],
        "camera.source",
    );
    c.one_of(
        &p.camera.corner,
        &["", "top_left", "top_right", "bottom_left", "bottom_right"],
        "camera.corner",
    );
}

fn check_cuts(p: &Pipeline, c: &mut Checker) {
    c.check(
        (0.3..=5.0).contains(&p.cuts.min_pause_seconds),
        "cuts.min_pause_seconds",
        "must be between 0.3 and 5",
    );
    c.check(
        (0.0..=1.0).contains(&p.cuts.padding_seconds)
            && p.cuts.padding_seconds * 2.0 < p.cuts.min_pause_seconds,
        "cuts.padding_seconds",
        "must be between 0 and 1 and less than half the minimum pause",
    );
}

fn check_triggers(p: &Pipeline, c: &mut Checker) {
    c.check(
        (5..=120).contains(&p.triggers.lead_seconds),
        "triggers.lead_seconds",
        "must be between 5 and 120",
    );
    c.check(
        !p.triggers.enabled || p.triggers.phrases.iter().any(|s| !s.trim().is_empty()),
        "triggers.phrases",
        "needs at least one phrase",
    );
}

fn check_video(p: &Pipeline, c: &mut Checker) {
    c.one_of(&p.layout, &["auto", "split", "blur", "crop"], "layout");
    c.check(
        (1.0..=3.0).contains(&p.blur_fg_zoom),
        "blur_fg_zoom",
        "must be between 1.0 and 3.0",
    );
    c.check(
        (0.0..=1.0).contains(&p.crop_center_x),
        "crop_center_x",
        "must be between 0 and 1",
    );
    c.check(
        p.facecam.w > 0 && p.facecam.h > 0,
        "facecam",
        "width and height must be positive",
    );
    c.check(
        (100..=1820).contains(&p.split_cam_height),
        "split_cam_height",
        "must be between 100 and 1820",
    );
    let fd = &p.facecam_detect;
    c.check(
        (1..=30).contains(&fd.sample_fps),
        "facecam_detect.sample_fps",
        "must be between 1 and 30",
    );
    c.check(
        (0.0..=1.0).contains(&fd.min_score),
        "facecam_detect.min_score",
        "must be between 0 and 1",
    );
    c.check(
        (0.0..=0.4).contains(&fd.inset),
        "facecam_detect.inset",
        "must be between 0 and 0.4",
    );
    c.check(
        (0.0..=1.0).contains(&fd.fullcam_face_height),
        "facecam_detect.fullcam_face_height",
        "must be between 0 and 1",
    );
    c.check(
        (1.0..=20.0).contains(&fd.cam_zoom),
        "facecam_detect.cam_zoom",
        "must be between 1 and 20",
    );
    c.check(
        fd.min_segment_seconds >= 1,
        "facecam_detect.min_segment_seconds",
        "must be at least 1",
    );
    c.one_of(
        &p.encoder,
        &["auto", "nvenc", "videotoolbox", "qsv", "amf", "libx264"],
        "encoder",
    );
    let s = &p.subtitles;
    c.check(
        (20..=400).contains(&s.size),
        "subtitles.size",
        "must be between 20 and 400",
    );
    c.check(
        (1..=8).contains(&s.words_per_chunk),
        "subtitles.words_per_chunk",
        "must be between 1 and 8",
    );
    c.check(
        s.y < 1920,
        "subtitles.y",
        "must be inside the 1920 px high video",
    );
    for (key, color) in [("color", &s.color), ("highlight_color", &s.highlight_color)] {
        c.check(
            is_ass_color(color),
            &format!("subtitles.{key}"),
            "must be an ASS colour like &H00FFFFFF",
        );
    }
    c.check(s.outline <= 30, "subtitles.outline", "must be at most 30");
    c.check(
        !s.font.trim().is_empty(),
        "subtitles.font",
        "must not be empty",
    );
    let t = &p.title_overlay;
    c.check(
        (20..=400).contains(&t.size),
        "title_overlay.size",
        "must be between 20 and 400",
    );
    c.check(
        !t.style.trim().is_empty(),
        "title_overlay.style",
        "must not be empty",
    );
    c.one_of(&t.position, &["above", "below"], "title_overlay.position");
}

/// The logo (#221; `overlay` in the file).
fn check_logo(p: &Pipeline, c: &mut Checker) {
    let logo = &p.overlay;
    c.one_of(&logo.source, &["image", "name"], "overlay.source");
    c.one_of(
        &logo.name_style,
        &["outline", "box", "handle"],
        "overlay.name_style",
    );
    c.check(
        !logo.enabled || logo.source != "image" || !logo.file.trim().is_empty(),
        "overlay.file",
        "must name an image when the logo is enabled",
    );
    c.one_of(&logo.layouts, &["split", "all"], "overlay.layouts");
    c.check(
        logo.x.is_some() == logo.y.is_some(),
        "overlay.y",
        "x and y are set together",
    );
    for (key, value, max) in [("x", logo.x, 1080.0), ("y", logo.y, 1920.0)] {
        c.check(
            value.is_none_or(|v| (0.0..=max).contains(&v)),
            &format!("overlay.{key}"),
            format!("must be between 0 and {max}"),
        );
    }
    c.check(
        logo.width.is_none_or(|w| (16..=2160).contains(&w)),
        "overlay.width",
        "must be between 16 and 2160",
    );
}

fn check_audio(p: &Pipeline, c: &mut Checker) {
    let a = &p.audio;
    c.check(
        (0.0..=2.0).contains(&a.sfx_volume),
        "audio.sfx_volume",
        "must be between 0 and 2",
    );
    c.check(a.max_sfx <= 10, "audio.max_sfx", "must be at most 10");
    c.check(
        (-60..=-6).contains(&a.music_lufs),
        "audio.music_lufs",
        "must be between -60 and -6 LUFS",
    );
    c.one_of(&p.denoise.mode, &["off", "light", "strong"], "denoise.mode");
    c.check(
        (1..=97).contains(&p.denoise.light_nr),
        "denoise.light_nr",
        "must be between 1 and 97",
    );
    c.check(
        (0.0..=1.0).contains(&p.denoise.strong_mix),
        "denoise.strong_mix",
        "must be between 0 and 1",
    );
}

fn is_ass_color(value: &str) -> bool {
    value.len() == 10
        && value.starts_with("&H")
        && value[2..].chars().all(|c| c.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests;
