# vod2clips-core

Python pipeline core of VOD2Clips. The desktop app runs it as a sidecar process
(see `docs/adr/0002-sidecar-protocol.md`); it can also be run by hand.

```powershell
uv sync                      # add --extra cuda on NVIDIA machines
uv run vod2clips-core --version
uv run ruff check
uv run ruff format --check
uv run pytest
```

## Running the pipeline

```powershell
uv run vod2clips-core run --config path\to\config.json [--vod ID] [--reselect] [--all] [--dry-run] [--keep-awake] [--json]
```

For the review before rendering (#33), `--select-only --vod ID` stops after the selection
(`selection.json` in the VOD's data folder) and emits `selection_ready`; the VOD is not marked
done. `--clips 2,4 --vod ID` then renders only those clips into the VOD's existing output folder.
A clip in `selection.json` may carry its own subtitle `words` (`start`, `end`, `word`, absolute
times), which replace the transcript's words for that clip.

With `--json` (used by the app), stdout carries only protocol events
(`protocol/v1/events.schema.json`, one JSON object per line). Logs become `log` events, stray library
output goes to stderr, and a line `cancel` on stdin stops the run between steps, keeping finished
clips and the cached download, transcript and selection for the next run. Exit codes: `0` ok,
`1` a VOD failed, `2` VOD list unavailable, `130` cancelled. Error codes in `error` events:
`channel_not_found`, `claude_unavailable`, `vod_failed`.

The config file holds the pipeline settings with the same keys as the original pipeline's
`config.json`, plus a `paths` object. Relative paths are resolved against the config file's folder.

```json
{
  "channel": "examplechannel",
  "clips_per_vod": 10,
  "...": "all other pipeline keys",
  "paths": {
    "data": "data", "output": "output", "logs": "logs", "models": "models",
    "assets": "assets",           "music": "assets/music (default)",
    "sfx": "assets/sfx (default)", "fonts": "assets/fonts (default)",
    "prompt": null,
    "ffmpeg": null, "ffprobe": null, "twitch_downloader": null, "claude": null,
    "resolve_scripts": null
  }
}
```

Binaries left at `null` are searched on `PATH` (`claude` also in `~/.local/bin`); `ffprobe`
defaults to the folder of a configured `ffmpeg`. `overlay.file` and `endcard` are resolved
against `assets`. `resolve_scripts: null` means Resolve's default utility-script folder.

## Logo

The settings key is still `overlay`; the app calls it the logo (#221). All keys but `enabled` and
`file` are optional; without them a full-frame 1080x1920 overlay is placed as in the original
pipeline (its line on the seam, split layout only).

| Key | Type | Default | Effect |
| --- | --- | --- | --- |
| `overlay.file` | path | `overlay/Overlay.png` | PNG with transparency, any size. Without a position it is centred on the seam |
| `overlay.x`, `overlay.y` | number | none | Centre of the logo in the 1080x1920 frame; both are needed |
| `overlay.width` | number | the image's, at most 1080 | Width it is drawn at, keeping its aspect ratio |
| `overlay.source` | `image` or `name` | `image` | The file, or the channel name (`prompt.channel_name`, else `channel`) drawn in the hook font |
| `overlay.name_style` | `outline`, `box` or `handle` | `outline` | White with an outline, white on a half-transparent dark box, or `@name` with a shadow; drawn once into `data/logo/` |
| `overlay.layouts` | `split` or `all` | `split` | Draw it only where camera and game are visible together, or in every layout |

The hook keeps `title_overlay.gap` from the logo's visible edge when the logo reaches the seam.

## AI for the selection

| Key | Default | Effect |
| --- | --- | --- |
| `ai.provider` | `claude` | `claude` (Claude Code), `codex` (OpenAI Codex CLI) or `local` (a server on this computer) |
| `ai.cut_model` | `same` | Claude model for the AI edit: `same` as `claude_model`, or a model of its own |
| `ai.codex_model` | empty | Model for Codex; empty uses Codex's default |
| `ai.local_url` | `http://localhost:11434/v1` | OpenAI-compatible server; only `localhost` is allowed. LM Studio uses port 1234 |
| `ai.local_model` | empty | Name of the local model; it needs a context of 32k tokens or more |

`claude_timeout_seconds` is the time limit for all of them, and `paths.codex` points to the Codex CLI
(`null`: search `PATH`). How they are called and why: `docs/adr/0010-other-ai-providers.md`.

## Highlight prompt

`paths.prompt: null` uses the packaged, channel-neutral template for the configured `language`
(`highlights.de.md` for `de*`, otherwise `highlights.en.md`). A path there uses an own template
instead. Channel-specific style lives in the optional `prompt` settings, all of them optional:

| Key | Type | Default | Effect |
| --- | --- | --- | --- |
| `prompt.channel_name` | string | `channel` | Display name of the channel in the prompt |
| `prompt.title_examples` | list of strings | `[]` | Example title overlays in the channel's style |
| `prompt.chat_hints` | list of strings | `[]` | Typical chat emotes and slang (plain words, unlike the regexes in `chat_reactions`) |

Templates are Python format strings: `{channel_name}`, `{title_examples}`, `{chat_hints}`,
`{channel}`, `{clips}`, `{clips_max}`, `{min}`, `{max}` and `{max_sfx}` are filled in, literal
braces are written as `{{` and `}}`. These keys become part of the app's settings schema (ADR 0004).

## Style references

`vod2clips-core reference --config path\to\config.json --video path\to\video.mp4` analyses a short
video (up to 10 minutes) on this computer and prints its style profile as JSON: `duration_s`,
`cuts_per_minute`, `words_per_minute`, `hook` (the words of the first 3 seconds) and `text`. The app
stores the profiles and passes them as `references` (`[{"note": "...", "profile": {...}}]`); the
first 5 get their own section in the selection prompt. Without references the prompt stays the same.

## Transcript corrections

All are optional; with the defaults the transcription stays as it was.

| Key | Type | Default | Effect |
| --- | --- | --- | --- |
| `transcribe.hotwords` | list of strings | `[]` | Words Whisper should prefer (faster-whisper `hotwords`); used for new transcriptions |
| `transcribe.replacements` | list of `wrong = right` | `[]` | Whole-word, case-insensitive corrections. They are applied to `transcript.json` itself, also to a cached one, so Claude's input, the subtitles and the app's review see the same words. A rule with several words on the left only matches segment text, not single subtitle words |
| `transcribe.second_pass` | bool | `false` | After the selection, the chosen clips are transcribed again with `whisper_model`, also on the CPU, and the transcript is updated there. Skipped for clips with edited words, for windows done before and when the transcript already came from `whisper_model` |

## Jump cuts

Off by default; with `cuts.enabled` false the clips stay as they were.

| Key | Type | Default | Effect |
| --- | --- | --- | --- |
| `cuts.enabled` | bool | `false` | Quiet gaps between words are cut out of each clip before it is rendered (`cuts.py`). Claude may then pick windows up to 1.5 × `clip_max_seconds`; after cutting, the clip is trimmed to `clip_max_seconds` after a whole word. A gap stays when it is loud (game audio without speech), when it holds a loudness or chat peak (`analyze.peak_seconds`) or when cutting would leave the clip below `clip_min_seconds` |
| `cuts.min_pause_seconds` | number | `0.8` | Shortest gap that is cut |
| `cuts.padding_seconds` | number | `0.15` | Kept on the speech side of each cut |

## Camera

| Key | Type | Default | Effect |
| --- | --- | --- | --- |
| `camera.source` | `""`, `none`, `facecam`, `vtuber` | `""` | `none`: no face detection, `layout = auto` uses blur. Empty (not answered yet) keeps the whole-frame detection |
| `camera.corner` | `top_left`, `top_right`, `bottom_left`, `bottom_right` | `""` | Faces in this corner win, then faces in the other corners, then any face (`facecam.pick_face`) |

## Tests against the original pipeline

`tests/test_equivalence.py` imports the original modules from `.local-fixtures/original-pipeline/`
and compares their output with the port on real cached data from `.local-fixtures/data/<vod>/`.
It is skipped when those git-ignored fixtures are missing (e.g. in CI).
