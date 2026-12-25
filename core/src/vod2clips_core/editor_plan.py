"""What the render really did, stored in ``selection.json`` for the editor's monitor (#308).

``pause_cuts`` and ``layout_plan`` are read-only for the app and never change a render.
"""

import threading
from collections.abc import Sequence
from pathlib import Path

from . import cuts
from .cuts import Piece
from .util import log, read_json, write_json

_LOCK = threading.Lock()  # clips render in parallel and share the file


def pause_cuts(clip: dict, pieces: Sequence[Piece]) -> list[Piece]:
    """The ranges of the clip that the core left out by itself, without those cut out by hand."""
    left_out = cuts.subtract([(clip["start"], clip["end"])], pieces)
    return cuts.subtract(left_out, clip.get("removed") or [])


def _share(params: dict, width: int, height: int) -> dict:
    """Layout parameters in pixels as 0-1 of the source."""
    size = {"x": width, "w": width, "y": height, "h": height}
    out = {k: round(params[k] / n, 5) for k, n in size.items() if k in params}
    if params.get("game"):
        out["game"] = _share(params["game"], width, height)
    return out


def layout_plan(
    segments: Sequence[dict], pieces: Sequence[Piece], size: tuple[int, int] | None
) -> list[dict]:
    """The rendered ``segments`` (seconds of the clip) in the time of the source.

    ``size`` is the width and height of the source; only needed when a segment has parameters.
    """
    out = []
    offset = 0.0
    for s, e in pieces:
        for seg in segments:
            a, b = max(0.0, seg["start"] - offset), min(e - s, seg["end"] - offset)
            if b - a > 0.011:
                params = _share(seg["params"], *size) if seg["params"] and size else {}
                out.append(
                    {
                        "start": round(s + a, 2),
                        "end": round(s + b, 2),
                        "layout": seg["layout"],
                        "params": params,
                    }
                )
        offset += e - s
    return out


def store(
    sel_file: Path,
    index: int,
    clip: dict,
    rendered: dict,
    segments: Sequence[dict],
    pieces: Sequence[Piece] | None,
    source: Path,
    offset: int = 0,
) -> None:
    """Write both fields of clip ``index`` (from 1) after its render.

    ``clip`` is in the time of the selection; ``rendered``, ``segments`` and ``pieces`` are what
    was rendered from ``source``, which starts ``offset`` seconds later. The file is read again,
    since the app may have saved edits during the render.
    """
    try:
        size = None
        if any(s["params"] for s in segments):
            from .facecam import probe_size

            size = probe_size(str(source))
        kept = [(s + offset, e + offset) for s, e in pieces or [(rendered["start"], rendered["end"])]]
        fields = {"pause_cuts": pause_cuts(clip, kept), "layout_plan": layout_plan(segments, kept, size)}
        with _LOCK:
            clips = read_json(sel_file) or []
            if index > len(clips):
                return
            put(clips[index - 1], fields)
            write_json(sel_file, clips)
    except Exception:  # noqa: BLE001  (only the editor's preview needs it, the clip is rendered)
        log.exception("The plan of clip %d could not be stored for the editor", index)


def store_cuts(sel_file: Path, clips: Sequence[dict]) -> None:
    """Write the planned cuts of ``clips`` before the render.

    The file is read again, since the app may have saved edits since the run read it. A clip whose
    times were changed meanwhile keeps what the app saved.
    """
    times = ("start", "end", "removed", "segments", "cuts_decided")
    with _LOCK:
        saved = read_json(sel_file) or []
        for clip, c in zip(saved, clips, strict=False):
            if all((clip.get(k) or None) == (c.get(k) or None) for k in times):
                clip["cut_seconds"] = c["cut_seconds"]
                put(clip, {"pause_cuts": c.get("pause_cuts")})
        write_json(sel_file, saved)


def put(clip: dict, fields: dict) -> None:
    """Set the fields of the clip; an empty one is left out."""
    for key, value in fields.items():
        if value:
            clip[key] = value
        else:
            clip.pop(key, None)
