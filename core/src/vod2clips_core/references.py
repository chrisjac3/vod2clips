"""Style profiles of reference videos (#167).

The user adds short videos whose style the clips should follow. Each is analysed once on this
computer; only the profile is kept and goes into the selection prompt, never the video. One JPEG with small
pictures is kept too: it only goes into the prompt of the AI edit (ADR 0013).
"""

import tempfile
from pathlib import Path

import numpy as np

from . import analyze, transcribe
from .util import ffmpeg, ffprobe, run

MAX_SECONDS = 600  # TikTok's own limit for an upload from the app
HOOK_SECONDS = 3.0
SCENE_CHANGE = 0.3
MAX_IN_PROMPT = 5
MAX_TEXT = 400  # characters of transcript and of the note per reference in the prompt

PROMPT_TEXT = {
    "de": {
        "head": "\n## Stil-Referenzen\n"
        "Kurzvideos, an deren Stil sich die Clips orientieren sollen. Uebernimm Ton und Aufbau fuer "
        "Titel-Overlay, Caption und Einstieg und bevorzuge eine aehnliche Laenge im erlaubten Rahmen. "
        "Uebernimm keine Inhalte und keine Saetze daraus.",
        "item": "{n}. {length} s lang, {cuts} Schnitte pro Minute, {words} Woerter pro Minute",
        "hook": "   Einstieg (erste 3 Sekunden): {}",
        "text": "   Gesprochener Text: {}",
        "note": "   Was daran gefaellt: {}",
    },
    "en": {
        "head": "\n## Style references\n"
        "Short videos whose style the clips should follow. Take over tone and structure for the title "
        "overlay, the caption and the opening, and prefer a similar length within the allowed range. "
        "Do not take over their content or sentences.",
        "item": "{n}. {length} s long, {cuts} cuts per minute, {words} words per minute",
        "hook": "   Opening (first 3 seconds): {}",
        "text": "   Spoken text: {}",
        "note": "   What the user likes about it: {}",
    },
}


def _probe(video: Path) -> tuple[float, bool]:
    """Length in seconds and whether there is sound; raises if it is not a video."""
    res = run(
        [ffprobe(), "-v", "error", "-show_entries", "format=duration:stream=codec_type"]
        + ["-of", "default=noprint_wrappers=1", video]
    )
    fields = [line.strip().partition("=")[::2] for line in res.stdout.splitlines()]
    kinds = {v for k, v in fields if k == "codec_type"}
    length = next((v for k, v in fields if k == "duration"), "N/A")
    if "video" not in kinds or length == "N/A":
        raise ValueError("the file is not a video")
    return float(length), "audio" in kinds


def scene_changes(video: Path) -> int:
    """Number of hard cuts."""
    chain = f"scale=320:-2,select='gt(scene,{SCENE_CHANGE})',metadata=print:file=-"
    res = run([ffmpeg(), "-v", "error", "-i", video, "-an", "-vf", chain, "-f", "null", "-"])
    return res.stdout.count("pts_time:")


def _words(video: Path, length: float, cfg: dict) -> list[dict]:
    with tempfile.TemporaryDirectory() as tmp:
        wav = Path(tmp) / "audio.wav"
        analyze.extract_audio(video, wav)
        samples = np.array(analyze.load_wav(wav))  # a copy: Windows cannot delete a mapped file
    model = transcribe.load_model(cfg)[0]
    segments = transcribe.transcribe_spans(
        model, samples, [(0, int(length) + 1)], cfg["language"], transcribe.hotwords(cfg)
    )
    segments = transcribe.apply_replacements(segments, transcribe.replacements(cfg))
    return [w for s in segments for w in s["words"]]


def profile(video: Path, cfg: dict, sheet: Path | None = None) -> dict:
    """The style profile of one video; ``sheet`` gets small pictures of it for the AI edit."""
    length, sound = _probe(video)
    if not 1 <= length <= MAX_SECONDS:
        raise ValueError(f"the video must be between 1 second and {MAX_SECONDS // 60} minutes long")
    words = _words(video, length, cfg) if sound else []
    if sheet:
        from .ai_cut import FRAMES_PER_SHEET, sheets

        step = max(1.0, length / FRAMES_PER_SHEET)
        sheets(video, 0, length, step, sheet, size=(180, 320), cols=7)

    def text(part: list[dict]) -> str:
        return " ".join("".join(w["word"] for w in part).split())

    return {
        "duration_s": round(length, 1),
        "cuts_per_minute": round(scene_changes(video) * 60 / length, 1),
        "words_per_minute": round(len(words) * 60 / length),
        "hook": text([w for w in words if w["start"] < HOOK_SECONDS]),
        "text": text(words),
    }


def _short(value) -> str:
    text = " ".join(str(value or "").split())
    return text if len(text) <= MAX_TEXT else text[:MAX_TEXT].rsplit(" ", 1)[0] + " ..."


def prompt_lines(cfg: dict, lang: str) -> list[str]:
    """The prompt section for ``references`` (``[{note, profile}]``); empty without references."""
    refs = cfg.get("references") or []
    if not refs:
        return []
    t = PROMPT_TEXT[lang]
    lines = [t["head"]]
    for n, ref in enumerate(refs[:MAX_IN_PROMPT], 1):
        p = ref["profile"]
        lines.append(
            t["item"].format(
                n=n, length=round(p["duration_s"]), cuts=p["cuts_per_minute"], words=p["words_per_minute"]
            )
        )
        for key, value in (("hook", p["hook"]), ("text", p["text"]), ("note", ref.get("note"))):
            if _short(value):
                lines.append(t[key].format(_short(value)))
    return lines
