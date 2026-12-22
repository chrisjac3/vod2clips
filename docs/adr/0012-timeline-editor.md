# 0012 Timeline editor: live preview in the webview, edit list in the selection

- Status: Accepted
- Date: 2026-12-19
- Issue: #294

## Context
The clip editor gets a real multi-track timeline (#294). Since #292 it has a ruler, a playhead, tracks and a monitor that plays the edit without rendering: the source drawn in the layout on a canvas, hand cuts skipped, hook and subtitles as HTML on top, music in an `<audio>`. The edit is stored per clip in `selection.json` as `start`, `end`, `removed`, `words`, `overlay` (hook), `hook_y`, `subtitle_y`, `music`, `music_lufs` and `sfx_paths`.

Facts that shape the design:
- The final picture comes from `render.py`: an ffmpeg filter graph per layout segment, libass for the subtitles, a Pillow PNG for the hook. The layout segments come from `plan_layout` at render time, on the already cut source, with times relative to the cut clip. They are not stored; only the Resolve export gets them.
- Pause cuts (#124) are planned again at render time from loudness and peaks. The editor never sees them, so with pause cutting on the monitor plays a different cut than the render.
- Most VODs are never on disk in full: by default only the audio is downloaded (#160) and each clip renders from a full-quality section ±2 s (#128). The monitor fetches a 480p30 section with TwitchDownloaderCLI on demand into `preview/`, and the cleanup stage deletes that folder. Twitch deletes VODs after 7 to 60 days; after that nothing can be fetched.
- The monitor's geometry is a second copy of `render._chain`, and the fallback defaults already differ (`split_cam_height` 640 in `_chain`, 620 elsewhere; `blur_fg_zoom` 1.0 in Python, 1.25 in the app). This is harmless today only because the app always writes both keys. The monitor uses the layout from the settings, not the per-VOD facecam plan, and has no `fullcam`, logo or overlay.
- WebView2 (Chromium) and WKWebView both play H.264 with AAC in MP4. HEVC, VP9 and AV1 are not reliable on both. How fast a seek is depends on the keyframe interval; Twitch's 480p30 has a keyframe about every 2 s.

## Decision

### 1. Preview: drawn in the webview, the render stays in ffmpeg
- Keep the approach of #292: the source plays in a hidden `<video>`, each frame is drawn into a 9:16 canvas in the layout of its segment, hook and subtitles are HTML/CSS with the same font files, music and sound effects play through Web Audio. No ffmpeg run per edit.
- One spec for the geometry: `render.py` gets a pure function that returns the draw operations of a layout (source rectangle to frame rectangle, blur and brightness of the background), and `_chain` is built from it. The monitor implements the same function in TypeScript. Both are tested against shared vectors in `protocol/v1/layout-cases.json`, written by a Python script and checked by pytest and vitest, like the event examples. Geometry defaults come from the config the app writes, not from fallbacks in code.
- The monitor plays what the render will cut and show: the stored layout plan and pause cuts (section 3), not the settings.
- Playback over cuts without a stall: two video elements take turns; the hidden one is sought to the next piece ahead of time.
- Accepted differences: text rendering of libass against the browser (line breaks may differ by a few pixels), blur strength, denoise and loudness normalization, ducking (approximated from the word times). To check, "Compare with render" renders one still frame at the playhead through the real filter graph (a new core subcommand).

### 2. Source material: a proxy per clip
- H.264 (main profile), 480 px high, 30 fps, a keyframe every 0.5 s, AAC 128 kbit/s, MP4 with `+faststart`; about 1.2 Mbit/s, so about 9 MB per minute.
- Covers the clip ±30 s, the part of the VOD the timeline shows and the clip can be extended into.
- Made once with ffmpeg from the 480p section the editor fetches today, or from a local `vod.mp4` or `clip.mp4`.
- Proxies are made after each clip is rendered and kept past the cleanup (decided 2026-12-19). A setting switches this off, and the settings show their disk usage with a button to delete them. Fetching on demand stays as the fallback for older clips and for clips extended past their proxy.
- Disk space: a 60 s clip with its margins is 2 min, about 18 MB; 10 to 15 clips per VOD are about 180 to 270 MB; a 3 min clip about 36 MB.
- Waveform and thumbnails are made in the webview from the proxy (Web Audio `decodeAudioData` into peaks, a second hidden video for the frames) and kept in memory per clip. No new pipeline files. Chat activity per second comes from the stored `chat.json` through a Rust command.

### 3. Edit model: an edit list in the selection, in time order
- The editor keeps one edit object per clip in a TypeScript store with snapshot undo and redo (Ctrl+Z, Ctrl+Y, Ctrl+Shift+Z); a drag is one step.
- New optional fields per clip in `selection.json`:
  - `segments`: `[{start, end, layout?, crop?}]` in VOD seconds, sorted and not overlapping: the parts of the source the clip keeps, in output order. `layout` is `crop`, `split`, `fullcam` or `blur`; missing means automatic. `crop` holds the facecam and game rectangles normalized to 0–1 of the source frame, so they fit both the 480p proxy and the full-quality render.
  - `cuts_decided: true`: the pause cuts were accepted or rejected in the editor. The core then takes `segments` as they are; without it, pause cuts are planned on top of the segments as today.
  - `hook_start`, `hook_end` (seconds of the output) and `music_offset` (seconds into the track), only when set.
- `start`, `end` and `removed` are still written, derived from `segments`, so older app versions and the Resolve and Premiere exports keep working.
- A clip without `segments` renders exactly as today (CLAUDE.md rule 8). Tests compare the filter graph and the cut pieces of unedited clips before and after each change.
- The core writes two read-only fields for the editor, both in VOD seconds: `layout_plan` (the layouts the last render used, with normalized parameters; only after a render) and `pause_cuts` (the ranges it leaves out by itself; after the selection and after each render).
- Time order only (decided 2026-12-19): segments cannot be moved past each other or used twice. Words and sound effects stay anchored in VOD time, so there is one simple mapping from VOD time to output time. Reordering would need output-time anchors in a second version of the model.
- Contract: a new `protocol/v1/selection.schema.json` describes the clip fields that Rust (`review.rs`) and Python both read and write; tests in both languages validate the fixtures against it. `events.schema.json` changes only if proxies are made at render time (an optional `proxy` path on `clip_done`).

## Considered options
- A low-resolution ffmpeg render per edit: exact, but 1 to 5 s per change and no scrubbing. Kept only as the single still frame for comparison.
- Geometry from the sidecar at run time: exact, but a Python start of about a second per change and a sidecar running while editing. Shared test vectors give the same safety without it.
- Sections on demand only: no disk space, but a wait and network on every open, and no editing once Twitch has deleted the VOD.
- Free reordering of segments: more flexible, but subtitles, effects and hook would need output-time anchors and repeated source ranges, for little use with stream highlights.

## Maintainer decisions (2026-12-19)
- Proxies are kept after rendering (section 2). This changes the cleanup stage, so it has its own issue (#299) and a setting to switch it off.
- The editor becomes its own full-window view, not a dialog.
- Segments stay in time order.
- No stage 3 features for now (zoom/punch-in, stickers, bleep censoring, transitions, subtitle style presets, templates, other aspect ratios).

## Consequences
- `render.py` and `main.py` honour `segments` with a layout per segment and the stored pause-cut decisions; facecam detection runs per kept segment where the layout is automatic.
- Two implementations of the geometry, kept equal by shared tests.
- Kept proxies cost disk space (estimate above); the cleanup stage keeps `proxy/` and still deletes video, audio and WAV.
- With the stored plan, the monitor shows the real cut, pause cuts included.
