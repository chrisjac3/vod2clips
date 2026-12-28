//! Pipeline settings with the key names of the original `config.json` (ADR 0004), so importing an
//! existing installation is a copy. Defaults are the original pipeline's values. Every struct keeps
//! unknown keys in `extra` and writes them back unchanged.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

type Extra = Map<String, Value>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent on/off settings stored as JSON booleans"
)]
pub struct Pipeline {
    /// Twitch channel login name.
    pub channel: String,
    pub max_vods_per_run: u32,
    pub look_back_vods: u32,
    /// `1080p60`, `720p60`, … as offered by `TwitchDownloaderCLI`.
    pub quality: String,
    pub download_threads: u32,
    /// Download only the VOD's audio (~300 MB instead of ~10 GB) and render every clip from a
    /// download of its own section (#160). On by default, also when the key is missing.
    pub download_audio_only: bool,
    pub keep_vod: bool,
    /// Make the editor's preview of each clip right after rendering and keep it in `proxy/`, so
    /// the editor opens offline and after the VOD was deleted (#299). On by default.
    pub keep_editor_previews: bool,
    pub clips_per_vod: u32,
    pub clips_max_per_vod: u32,
    pub clip_min_seconds: u32,
    pub clip_max_seconds: u32,
    pub candidate_count: u32,
    pub candidate_window_seconds: u32,
    /// Regular expressions for chat reactions that count as hype.
    pub chat_reactions: Vec<String>,
    /// `auto`, `full` or `candidates`.
    pub transcribe_mode: String,
    pub whisper_model: String,
    pub whisper_model_cpu: String,
    /// `auto`, `cuda` or `cpu`.
    pub whisper_device: String,
    /// Language of the stream (Whisper code, e.g. `de`).
    pub language: String,
    /// Which AI selects the clips (#130).
    pub ai: Ai,
    pub claude_model: String,
    /// Time limit of the selection, for every provider.
    pub claude_timeout_seconds: u32,
    /// `auto`, `split`, `blur` or `crop`.
    pub layout: String,
    pub blur_fg_zoom: f64,
    pub crop_center_x: f64,
    pub facecam: Rect,
    pub split_cam_height: u32,
    pub facecam_detect: FacecamDetect,
    /// `auto`, `nvenc`, `videotoolbox`, `qsv`, `amf` or `libx264`.
    pub encoder: String,
    /// Clips of one VOD rendered at the same time; 0 picks from the encoder and CPU count.
    pub parallel_renders: u32,
    pub loudnorm: bool,
    pub subtitles: Subtitles,
    pub title_overlay: TitleOverlay,
    pub audio: Audio,
    /// Path to an end card video, relative to the assets folder; empty for none.
    pub endcard: String,
    pub denoise: Denoise,
    pub overlay: Overlay,
    pub resolve_export: ResolveExport,
    /// Channel style for the highlight prompt (#8).
    pub prompt: PromptStyle,
    /// Hotwords and corrections for the transcript (#41).
    pub transcribe: Transcribe,
    /// Jump cuts: speech pauses cut out of the clips (#124).
    pub cuts: Cuts,
    /// Clips the streamer asks for out loud, e.g. "Clip das" (#234).
    pub triggers: Triggers,
    /// How the streamer is shown and where the camera sits (#133).
    pub camera: Camera,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for Pipeline {
    fn default() -> Self {
        Self {
            channel: String::new(),
            max_vods_per_run: 1,
            look_back_vods: 3,
            quality: "1080p60".into(),
            download_threads: 6,
            download_audio_only: true,
            keep_vod: false,
            keep_editor_previews: true,
            clips_per_vod: 10,
            clips_max_per_vod: 20,
            clip_min_seconds: 15,
            clip_max_seconds: 45,
            candidate_count: 30,
            candidate_window_seconds: 150,
            chat_reactions: Vec::new(),
            transcribe_mode: "auto".into(),
            whisper_model: "large-v3-turbo".into(),
            whisper_model_cpu: "small".into(),
            whisper_device: "auto".into(),
            language: "de".into(),
            ai: Ai::default(),
            claude_model: "sonnet".into(),
            claude_timeout_seconds: 900,
            layout: "auto".into(),
            blur_fg_zoom: 1.25,
            crop_center_x: 0.5,
            facecam: Rect {
                x: 1440,
                y: 0,
                w: 480,
                h: 270,
                extra: Extra::new(),
            },
            split_cam_height: 620,
            facecam_detect: FacecamDetect::default(),
            encoder: "auto".into(),
            parallel_renders: 0,
            loudnorm: true,
            subtitles: Subtitles::default(),
            title_overlay: TitleOverlay::default(),
            audio: Audio::default(),
            endcard: String::new(),
            denoise: Denoise::default(),
            overlay: Overlay::default(),
            // Most users never open a video editor; the package costs time and space (#235).
            resolve_export: ResolveExport::default(),
            prompt: PromptStyle::default(),
            transcribe: Transcribe::default(),
            cuts: Cuts::default(),
            triggers: Triggers::default(),
            camera: Camera::default(),
            extra: Extra::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct FacecamDetect {
    pub sample_fps: u32,
    pub min_score: f64,
    pub fullcam_face_height: f64,
    pub cam_zoom: f64,
    pub min_segment_seconds: u32,
    pub max_gap_seconds: u32,
    pub inset: f64,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for FacecamDetect {
    fn default() -> Self {
        Self {
            sample_fps: 2,
            min_score: 0.7,
            fullcam_face_height: 0.2,
            cam_zoom: 5.0,
            min_segment_seconds: 3,
            max_gap_seconds: 8,
            inset: 0.03,
            extra: Extra::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Subtitles {
    pub enabled: bool,
    pub font: String,
    pub size: u32,
    pub words_per_chunk: u32,
    pub uppercase: bool,
    pub y: u32,
    /// ASS colour `&HAABBGGRR`.
    pub color: String,
    pub highlight_color: String,
    pub outline: u32,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for Subtitles {
    fn default() -> Self {
        Self {
            enabled: true,
            font: "Anton".into(),
            size: 140,
            words_per_chunk: 2,
            uppercase: true,
            y: 1150,
            color: "&H00FFFFFF".into(),
            highlight_color: "&H00D84FFF".into(),
            outline: 7,
            extra: Extra::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct TitleOverlay {
    pub enabled: bool,
    pub style: String,
    pub size: u32,
    pub radius: u32,
    pub pad_x: u32,
    pub pad_y: u32,
    pub position: String,
    pub gap: u32,
    /// Font family of the hook (#162); empty: the first font in the assets, else Impact.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub font: String,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for TitleOverlay {
    fn default() -> Self {
        Self {
            enabled: true,
            style: "box".into(),
            size: 80,
            radius: 26,
            pad_x: 30,
            pad_y: 14,
            position: "above".into(),
            gap: 14,
            font: String::new(),
            extra: Extra::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools)] // the original config's switches, kept as they are
pub struct Audio {
    pub music: bool,
    pub sfx: bool,
    pub sfx_volume: f64,
    pub max_sfx: u32,
    pub music_always: bool,
    /// No track for a clip whose own sound already has music (#238); beats `music_always`.
    pub skip_if_music: bool,
    pub ducking: bool,
    pub both_versions: bool,
    /// Music loudness in LUFS (original: −30).
    pub music_lufs: i32,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for Audio {
    fn default() -> Self {
        Self {
            music: true,
            sfx: true,
            sfx_volume: 0.8,
            max_sfx: 3,
            music_always: true,
            skip_if_music: true,
            ducking: true,
            both_versions: true,
            music_lufs: -30,
            extra: Extra::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Denoise {
    /// `off`, `light` or `strong`.
    pub mode: String,
    pub light_nr: u32,
    pub strong_mix: f64,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for Denoise {
    fn default() -> Self {
        Self {
            mode: "light".into(),
            light_nr: 12,
            strong_mix: 0.85,
            extra: Extra::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Overlay {
    pub enabled: bool,
    /// `image`: the file below; `name`: the channel name drawn in `name_style`.
    pub source: String,
    /// The logo (#221): a PNG with transparency, relative to the assets folder.
    pub file: String,
    /// `outline`, `box` or `handle` (`@name`).
    pub name_style: String,
    /// Centre of the logo in the 1080×1920 frame; without both it sits on the seam.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    /// Width it is drawn at; without it the image's own width (at most 1080).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// `split`: only where camera and game are visible together; `all`: in every layout.
    pub layouts: String,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for Overlay {
    fn default() -> Self {
        Self {
            enabled: true,
            source: "image".into(),
            file: "overlay/Overlay.png".into(),
            name_style: "outline".into(),
            x: None,
            y: None,
            width: None,
            layouts: "split".into(),
            extra: Extra::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct ResolveExport {
    pub enabled: bool,
    /// Colour the word being spoken in the Resolve subtitles, like in the clips (#40).
    pub word_highlight: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct PromptStyle {
    /// Display name in the prompt; empty means the channel login.
    pub channel_name: String,
    pub title_examples: Vec<String>,
    pub chat_hints: Vec<String>,
    /// Show the AI which suggestions were kept or discarded in earlier reviews (#324).
    pub learn_from_review: bool,
    /// Show the AI which moments viewers made Twitch clips of (#370); needs the Twitch login.
    pub viewer_clips: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for PromptStyle {
    fn default() -> Self {
        Self {
            channel_name: String::new(),
            title_examples: Vec::new(),
            chat_hints: Vec::new(),
            learn_from_review: true, // maintainer decision of 2026-12-20
            viewer_clips: true,      // maintainer decision of 2026-12-22
            extra: Extra::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Transcribe {
    /// Names and words Whisper should prefer (channel, people, game terms).
    pub hotwords: Vec<String>,
    /// `wrong = right`, applied to whole words of the transcript.
    pub replacements: Vec<String>,
    /// Transcribe the chosen clips again with `whisper_model`, also on the CPU.
    pub second_pass: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Cuts {
    /// Off by default: the clips stay as they were (CLAUDE.md rule 8).
    pub enabled: bool,
    /// A quiet gap between words at least this long is cut out.
    pub min_pause_seconds: f64,
    /// Kept on the speech side of each cut.
    pub padding_seconds: f64,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for Cuts {
    fn default() -> Self {
        Self {
            enabled: false,
            min_pause_seconds: 0.8,
            padding_seconds: 0.15,
            extra: Extra::new(),
        }
    }
}

/// Phrases that make a clip of what happened before them (#234); same defaults as the core.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Triggers {
    pub enabled: bool,
    /// Matched case-insensitively, whole words; "Klipp" and "clipp" count as "clip".
    pub phrases: Vec<String>,
    /// The clip starts this long before the phrase.
    pub lead_seconds: u32,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for Triggers {
    fn default() -> Self {
        Self {
            enabled: true,
            phrases: ["clip das", "clippt das", "clip that", "clip it"]
                .map(String::from)
                .to_vec(),
            lead_seconds: 35,
            extra: Extra::new(),
        }
    }
}

/// The AI for the clip selection (#130, ADR 0010).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Ai {
    /// `claude`, `codex` or `local`.
    pub provider: String,
    /// Claude's model for the AI edit (#493): `same` as `claude_model`, `sonnet`, `opus` or `haiku`.
    pub cut_model: String,
    /// Empty: Codex's default model.
    pub codex_model: String,
    /// OpenAI-compatible server on this computer.
    pub local_url: String,
    pub local_model: String,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for Ai {
    fn default() -> Self {
        Self {
            provider: "claude".into(),
            cut_model: "same".into(),
            codex_model: String::new(),
            local_url: "http://localhost:11434/v1".into(),
            local_model: String::new(),
            extra: Extra::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Camera {
    /// `none`, `facecam` or `vtuber`; empty until the user answered the question, and the face
    /// detection then scans the whole frame as before.
    pub source: String,
    /// `top_left`, `top_right`, `bottom_left` or `bottom_right`; scanned first (#133).
    pub corner: String,
    #[serde(flatten)]
    pub extra: Extra,
}
