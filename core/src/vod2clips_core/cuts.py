"""Jump cuts (#124): the pieces of a clip that stay once speech pauses are cut out.

All times are in VOD seconds. A clip without cuts is one piece ``[(start, end)]``; everything
downstream (render, subtitles, SFX, Resolve export) maps VOD time to clip time with
:func:`to_clip_time`, so a clip with cuts and one without go through the same code.

Not wired into the pipeline yet: with ``cuts.enabled`` off (the default) nothing changes.
"""

import math
from collections.abc import Iterable, Sequence

import numpy as np

DEFAULTS = {"enabled": False, "min_pause_seconds": 0.8, "padding_seconds": 0.15}
# A kept piece shorter than this is joined to the one before it, so cuts do not flicker.
MIN_PIECE_SECONDS = 0.4
# A pause only counts as dead air when it is this much quieter than the clip's speech.
QUIET_DB = 6.0

Piece = tuple[float, float]


def settings(cfg: dict) -> dict:
    """``cfg["cuts"]`` with the defaults filled in."""
    return {**DEFAULTS, **(cfg.get("cuts") or {})}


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


def _seconds(a: float, b: float, n: int) -> range:
    return range(max(0, int(a)), min(n, max(int(a) + 1, math.ceil(b))))


def _speech_level(words: Sequence[dict], start: float, end: float, loud: np.ndarray) -> float | None:
    secs = {
        i
        for w in words
        if w["end"] > start and w["start"] < end
        for i in _seconds(w["start"], w["end"], len(loud))
    }
    return float(np.median(loud[sorted(secs)])) if secs else None


def keep_pieces(
    words: Sequence[dict],
    start: float,
    end: float,
    cfg: dict,
    loud: np.ndarray | None = None,
    protect: Iterable[int] = (),
) -> list[Piece]:
    """The pieces of ``[start, end]`` to keep.

    A gap between words is cut when it lasts at least ``cuts.min_pause_seconds`` and, if ``loud``
    (dB per second, see ``analyze.loudness_per_second``) is given, its seconds are on average
    :data:`QUIET_DB` quieter than the clip's speech. Gaps touching a second in ``protect`` (e.g.
    loudness or chat peaks) are kept. ``cuts.padding_seconds`` stays on the speech side of each cut,
    except at the clip's own start and end.
    """
    st = settings(cfg)
    if not st["enabled"] or end <= start:
        return [(start, end)]
    min_pause, pad = float(st["min_pause_seconds"]), float(st["padding_seconds"])
    protected = set(protect)
    ref = _speech_level(words, start, end, loud) if loud is not None and len(loud) else None

    cuts: list[Piece] = []
    for a, b in pauses(words, start, end):
        if b - a < min_pause:
            continue
        secs = _seconds(a, b, len(loud)) if loud is not None else range(0)
        if protected.intersection(range(int(a), math.ceil(b))):
            continue
        if ref is not None and len(secs) and float(np.mean(loud[list(secs)])) > ref - QUIET_DB:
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
