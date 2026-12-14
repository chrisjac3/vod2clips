"""Clips the streamer asks for out loud, e.g. "Clip das" (#234).

The phrase marks the end of a moment: the clip ends where the phrase starts and begins
``lead_seconds`` before it, moved to the start of a sentence when one is close. The AI is told
about these moments so it can write a hook; the ones it leaves out are added as clips of their own.
"""

import re

from .util import hms

DEFAULTS = {
    "enabled": True,
    "phrases": ["clip das", "clippt das", "clip that", "clip it"],
    "lead_seconds": 35,
}
# Two marks closer than this are one moment ("clip das, clip das!")
SAME_MOMENT = 20.0
# A sentence start this close to the computed start is used instead of cutting into the sentence
SNAP = 6.0


def settings(cfg: dict) -> dict:
    return {**DEFAULTS, **cfg.get("triggers", {})}


def _norm(word: str) -> str:
    """Lower case without punctuation; Whisper's spellings of "clip" become one ("Klipp", "clipt")."""
    w = re.sub(r"[^\w]", "", word.lower())
    w = re.sub(r"^klip", "clip", w)
    return re.sub(r"^clipp", "clip", w)


def find(words: list[dict], phrases: list[str]) -> list[tuple[float, float, str]]:
    """(start, end, phrase) of every phrase said, in time order; repeats of one moment count once."""
    tokens = [_norm(w["word"]) for w in words]
    wanted = [(p.strip(), [_norm(t) for t in p.split()]) for p in phrases if p.strip()]
    hits: list[tuple[float, float, str]] = []
    for i in range(len(tokens)):
        for phrase, parts in wanted:
            if parts and tokens[i : i + len(parts)] == parts:
                start, end = words[i]["start"], words[i + len(parts) - 1]["end"]
                if hits and start - hits[-1][0] < SAME_MOMENT:
                    break
                hits.append((start, end, phrase))
                break
    return hits


def moments(segments: list[dict], cfg: dict) -> list[dict]:
    """The moments marked by a phrase: ``start``/``end`` of the clip before it and the phrase."""
    s = settings(cfg)
    if not s["enabled"]:
        return []
    words = [w for seg in segments for w in seg.get("words", [])]
    starts = sorted(seg["start"] for seg in segments)
    lead = max(5.0, min(float(s["lead_seconds"]), float(cfg["clip_max_seconds"])))
    out = []
    for at, _end, phrase in find(words, s["phrases"]):
        start = max(0.0, at - lead)
        near = [t for t in starts if abs(t - start) <= SNAP and t < at - 3]
        if near:
            start = min(near, key=lambda t: abs(t - start))
        out.append({"start": round(start, 2), "end": round(at, 2), "phrase": phrase})
    return out


def prompt_lines(marks: list[dict]) -> list[str]:
    return [f'[{hms(m["end"])}] "{m["phrase"]}"' for m in marks]


def add_missing(clips: list[dict], marks: list[dict]) -> list[dict]:
    """``clips`` plus a clip for each marked moment none of them covers, those first."""
    added = []
    for m in marks:
        if any(c["start"] - 2 <= m["end"] <= c["end"] + 3 for c in clips):
            continue
        added.append(
            {
                "start": m["start"],
                "end": m["end"],
                "title": f"clip_{hms(m['end']).replace(':', '-')}",
                "overlay": "",
                "caption": "",
                "reason": f'Streamer: "{m["phrase"]}"',
                "music": "",
                "music_path": "",
                "sfx_paths": [],
            }
        )
    return added + clips
