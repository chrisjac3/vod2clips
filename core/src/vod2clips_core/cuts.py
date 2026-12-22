"""Jump cuts (#124): the pieces of a clip that stay once speech pauses are cut out.

All times are in VOD seconds. A clip without cuts is one piece ``[(start, end)]``; everything
downstream (render, subtitles, SFX, Resolve export) maps VOD time to clip time with
:func:`to_clip_time`, so a clip with cuts and one without go through the same code.

With ``cuts.enabled`` off (the default) nothing changes. With it on, :func:`cut_source` joins the
kept pieces into one intermediate file and :func:`remap` moves the clip, its words and its sound
effects onto that file's timeline, so the render itself stays the same.
"""

import math
from collections.abc import Iterable, Sequence
from pathlib import Path

import numpy as np

from .util import ffmpeg, log, run

DEFAULTS = {"enabled": False, "min_pause_seconds": 0.8, "padding_seconds": 0.15}
# With cuts on, Claude may pick a window this much longer than clip_max_seconds; the clip is
# trimmed to clip_max_seconds after the pauses are cut.
RAW_WINDOW_FACTOR = 1.5
# A kept piece shorter than this is joined to the one before it, so cuts do not flicker.
MIN_PIECE_SECONDS = 0.4
# A pause only counts as dead air when it is this much quieter than the clip's speech.
QUIET_DB = 6.0
# Inside a transcribed word the audio must be this much quieter still: soft syllables and quietly
# spoken words are not silence.
WORD_QUIET_DB = 6.0
# The first part of every transcribed word is never cut, however quiet it is.
WORD_HEAD_SECONDS = 0.3
# Loudness values per second for the cuts (#259): whole seconds are too coarse, since a short
# pause shares its seconds with the speech around it and then never looks quiet.
FRAME_RATE = 10

# Times are stored with two decimals: closer than this they are the same.
_SAME = 0.011

Piece = tuple[float, float]


def settings(cfg: dict) -> dict:
    """``cfg["cuts"]`` with the defaults filled in."""
    return {**DEFAULTS, **(cfg.get("cuts") or {})}


def raw_max_seconds(cfg: dict) -> float:
    """Longest window the selection may pick: ``clip_max_seconds``, or more with cuts on."""
    hi = cfg["clip_max_seconds"]
    return round(hi * RAW_WINDOW_FACTOR) if settings(cfg)["enabled"] else hi


def pauses(words: Sequence[dict], start: float, end: float) -> list[Piece]:
    """Gaps without speech inside ``[start, end]``, including before the first and after the last word."""
    inside = sorted((w for w in words if w["end"] > start and w["start"] < end), key=lambda w: w["start"])
    if not inside:
        return [(start, end)] if end > start else []
    gaps = []
    t = start
    for w in inside:
        if w["start"] > t:
            gaps.append((t, min(w["start"], end)))
        t = max(t, w["end"])
    if end > t:
        gaps.append((t, end))
    return gaps


def _frames(a: float, b: float, n: int, rate: int) -> range:
    """Indices of the loudness values that cover ``[a, b]``."""
    return range(max(0, int(a * rate)), min(n, max(int(a * rate) + 1, math.ceil(b * rate))))


def _speech_level(
    words: Sequence[dict], start: float, end: float, loud: np.ndarray, rate: int
) -> float | None:
    idx = {
        i
        for w in words
        if w["end"] > start and w["start"] < end
        for i in _frames(w["start"], w["end"], len(loud), rate)
    }
    return float(np.median(loud[sorted(idx)])) if idx else None


def _quiet_runs(
    loud: np.ndarray, rate: int, start: float, end: float, limit: float, words: Sequence[dict]
) -> list[Piece]:
    """Stretches of ``[start, end]`` whose audio is quieter than ``limit``.

    Only the audio decides, so speech the transcript missed is never cut. Whisper often lets a
    word end run on into the silence after it, so a run may reach into a word, but there the
    audio must be :data:`WORD_QUIET_DB` quieter still, and the word's first
    :data:`WORD_HEAD_SECONDS` always stay.
    """
    n = len(loud)
    i0, i1 = max(0, int(start * rate)), min(n, math.ceil(end * rate))
    if i1 <= i0:
        return []
    window = loud[i0:i1]
    quiet = window <= limit
    for w in words:
        if w["end"] > start and w["start"] < end:
            r = _frames(w["start"], w["end"], n, rate)
            a, b = max(r.start, i0) - i0, max(min(r.stop, i1) - i0, 0)
            quiet[a:b] &= window[a:b] <= limit - WORD_QUIET_DB
            r = _frames(w["start"], min(w["end"], w["start"] + WORD_HEAD_SECONDS), n, rate)
            quiet[max(r.start, i0) - i0 : max(min(r.stop, i1) - i0, 0)] = False
    runs: list[Piece] = []
    a = None
    for k in range(len(quiet) + 1):
        q = k < len(quiet) and quiet[k]
        if q and a is None:
            a = k
        elif not q and a is not None:
            runs.append((max(start, (i0 + a) / rate), min(end, (i0 + k) / rate)))
            a = None
    return runs


def _union(spans: Iterable[Piece]) -> list[Piece]:
    out: list[Piece] = []
    for a, b in sorted(spans):
        if out and a <= out[-1][1]:
            out[-1] = (out[-1][0], max(out[-1][1], b))
        else:
            out.append((a, b))
    return out


def keep_pieces(
    words: Sequence[dict],
    start: float,
    end: float,
    cfg: dict,
    loud: np.ndarray | None = None,
    protect: Iterable[int] = (),
    rate: int = 1,
) -> list[Piece]:
    """The pieces of ``[start, end]`` to keep.

    A pause is cut when it lasts at least ``cuts.min_pause_seconds``. Without ``loud`` the pauses
    are the gaps between transcript words. With ``loud`` (dB, ``rate`` values per second, see
    ``analyze.loudness_per_second``) the pauses come from the audio alone: stretches
    :data:`QUIET_DB` quieter than the clip's speech (median), see :func:`_quiet_runs`. They may reach
    into a word's tail (#259), but speech the transcript missed is never cut. Pauses touching a
    second in ``protect`` (e.g. loudness or chat peaks) are kept.
    ``cuts.padding_seconds`` stays on the speech side of each cut, except at the clip's own start
    and end.
    """
    st = settings(cfg)
    if not st["enabled"] or end <= start:
        return [(start, end)]
    min_pause, pad = float(st["min_pause_seconds"]), float(st["padding_seconds"])
    protected = set(protect)
    has_loud = loud is not None and len(loud) > 0
    ref = _speech_level(words, start, end, loud, rate) if has_loud else None

    if ref is not None:
        found = _quiet_runs(loud, rate, start, end, ref - QUIET_DB, words)
    else:
        found = [(a, b) for a, b in pauses(words, start, end) if b - a >= min_pause]

    cuts: list[Piece] = []
    for a, b in _union(found):
        if b - a < min_pause or protected.intersection(range(int(a), math.ceil(b))):
            continue
        ca = a if a <= start else a + pad
        cb = b if b >= end else b - pad
        if cb - ca > 0.05:
            cuts.append((ca, cb))

    pieces: list[Piece] = []
    t = start
    for ca, cb in cuts:
        if ca > t:
            pieces.append((t, ca))
        t = cb
    if end > t:
        pieces.append((t, end))

    merged: list[Piece] = []
    for s, e in pieces:
        if merged and e - s < MIN_PIECE_SECONDS:
            merged[-1] = (merged[-1][0], e)
        else:
            merged.append((s, e))
    if len(merged) > 1 and merged[0][1] - merged[0][0] < MIN_PIECE_SECONDS:
        merged[0:2] = [(merged[0][0], merged[1][1])]
    return [(round(s, 2), round(e, 2)) for s, e in merged] or [(start, end)]


def subtract(pieces: Sequence[Piece], removed: Iterable[Sequence[float]]) -> list[Piece]:
    """The pieces without the ranges cut out by hand (#261); slivers under 0.05 s are dropped."""
    out = list(pieces)
    for ra, rb in removed:
        nxt: list[Piece] = []
        for s, e in out:
            if rb <= s or ra >= e:
                nxt.append((s, e))
                continue
            if ra > s:
                nxt.append((s, ra))
            if rb < e:
                nxt.append((rb, e))
        out = nxt
    return [(round(s, 2), round(e, 2)) for s, e in out if e - s >= 0.05]


def edited(clip: dict) -> dict:
    """The clip with the editor's ``segments`` (#306) if they still say the same as ``start``,
    ``end`` and ``removed``, else without them.

    An older app version changes only the times and leaves the segments as they were; then the
    times count. Segments must be in time order and must not overlap.
    """
    segs = clip.get("segments")
    plain = {k: v for k, v in clip.items() if k not in ("segments", "cuts_decided")}
    if not segs:
        return plain if "segments" in clip or "cuts_decided" in clip else clip
    gaps = [[a["end"], b["start"]] for a, b in zip(segs, segs[1:], strict=False)]
    bounds = [segs[0]["start"], *(t for g in gaps if g[1] - g[0] > _SAME for t in g), segs[-1]["end"]]
    times = [clip["start"], *(t for r in sorted(clip.get("removed") or []) for t in r), clip["end"]]
    ordered = all(s["end"] > s["start"] for s in segs) and all(b >= a - _SAME for a, b in gaps)
    if (
        not ordered
        or len(bounds) != len(times)
        or any(abs(a - b) > _SAME for a, b in zip(bounds, times, strict=True))
    ):
        log.warning("The segments of clip '%s' do not match its times: ignored", clip.get("title", ""))
        return plain
    return clip


def decided_pieces(clip: dict) -> list[Piece]:
    """The kept pieces exactly as set in the editor: its segments, joined where they touch."""
    out: list[Piece] = []
    for s in clip["segments"]:
        if out and s["start"] - out[-1][1] <= _SAME:
            out[-1] = (out[-1][0], s["end"])
        else:
            out.append((s["start"], s["end"]))
    return out


def duration(pieces: Sequence[Piece]) -> float:
    """Length of the clip after cutting."""
    return round(sum(e - s for s, e in pieces), 2)


def to_clip_time(t: float, pieces: Sequence[Piece]) -> float | None:
    """VOD time ``t`` as seconds from the start of the cut clip; ``None`` when ``t`` was cut out."""
    offset = 0.0
    for s, e in pieces:
        if s <= t <= e:
            return round(offset + t - s, 3)
        offset += e - s
    return None


def trim(pieces: Sequence[Piece], max_seconds: float) -> list[Piece]:
    """The pieces cut off at ``max_seconds`` of clip time."""
    out: list[Piece] = []
    left = max_seconds
    for s, e in pieces:
        if left <= 0:
            break
        out.append((s, round(min(e, s + left), 2)))
        left -= e - s
    return out


def fit(pieces: Sequence[Piece], max_seconds: float, words: Sequence[dict], pad: float = 0.15) -> list[Piece]:
    """The pieces trimmed to ``max_seconds`` of clip time, ending after a whole word where possible."""
    if duration(pieces) <= max_seconds:
        return list(pieces)
    out = trim(pieces, max_seconds)
    s, e = out[-1]
    ends = [w["end"] for w in words if s < w["end"] <= e - pad]
    if ends:
        out[-1] = (s, round(min(e, max(ends) + pad), 2))
    return out


def _piece_end(t: float, pieces: Sequence[Piece]) -> float | None:
    """Clip time of the end of the piece that holds VOD time ``t``."""
    offset = 0.0
    for s, e in pieces:
        if s <= t <= e:
            return round(offset + e - s, 3)
        offset += e - s
    return None


def remap(clip: dict, words: Sequence[dict], pieces: Sequence[Piece]) -> tuple[dict, list[dict]]:
    """The clip and its words on the timeline of :func:`cut_source` (starting at 0).

    Words starting inside a cut, or right where it begins, are dropped; a word running into a cut
    ends with its piece. Sound effects (``at`` relative to the clip start) that fall into a cut are
    dropped.
    """
    out_words = []
    for w in words:
        s = to_clip_time(w["start"], pieces)
        # A word that starts where a piece ends is the first one cut out (#311)
        if s is None or not any(a <= w["start"] < b for a, b in pieces):
            continue
        e = to_clip_time(w["end"], pieces)
        out_words.append(
            {**w, "start": s, "end": e if e is not None and e >= s else _piece_end(w["start"], pieces)}
        )
    sfx = []
    for x in clip.get("sfx_paths") or []:
        at = to_clip_time(clip["start"] + x["at"], pieces)
        if at is not None:
            sfx.append({**x, "at": round(at, 2)})
    out = {**clip, "start": 0.0, "end": duration(pieces), "sfx_paths": sfx}
    if clip.get("segments"):
        out["segments"] = _remap_segments(clip["segments"], pieces)
    return out, out_words


def _remap_segments(segments: Sequence[dict], pieces: Sequence[Piece]) -> list[dict]:
    """The editor's segments (#306) on the timeline of the joined pieces."""
    out = []
    offset = 0.0
    for s, e in pieces:
        for seg in segments:
            a, b = max(s, seg["start"]), min(e, seg["end"])
            if b - a > _SAME:
                out.append({**seg, "start": round(offset + a - s, 3), "end": round(offset + b - s, 3)})
        offset += e - s
    return out


def cut_source(video: Path, pieces: Sequence[Piece], out: Path) -> Path:
    """Join the kept pieces of ``video`` into ``out`` (near-lossless H.264 and PCM, for the render)."""
    first, last = pieces[0][0], pieces[-1][1]
    parts, labels = [], ""
    for k, (s, e) in enumerate(pieces):
        a, b = s - first, e - first
        parts.append(f"[0:v]trim=start={a:.3f}:end={b:.3f},setpts=PTS-STARTPTS[v{k}]")
        parts.append(f"[0:a:0]atrim=start={a:.3f}:end={b:.3f},asetpts=PTS-STARTPTS[a{k}]")
        labels += f"[v{k}][a{k}]"
    parts.append(f"{labels}concat=n={len(pieces)}:v=1:a=1[v][a]")
    out.parent.mkdir(parents=True, exist_ok=True)
    run(
        [
            ffmpeg(),
            "-y",
            "-v",
            "error",
            "-ss",
            f"{first:.3f}",
            "-to",
            f"{last:.3f}",
            "-i",
            str(video.resolve()),
            "-filter_complex",
            ";".join(parts),
            "-map",
            "[v]",
            "-map",
            "[a]",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "12",
            "-c:a",
            "pcm_s16le",
            str(out.resolve()),
        ]
    )
    return out
