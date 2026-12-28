"""The editor's proxy of a rendered clip (#299, ADR 0012).

Same format, name and range as the app makes on demand (`src-tauri/src/review/proxy.rs`, #298):
H.264 main, 480 px high, 30 fps, a keyframe every half second, AAC, ``+faststart``, for the clip and
:data:`MARGIN` seconds around it, in ``proxy/<clip>_<from>_<to>.mp4`` with whole VOD seconds. Made
after all clips are rendered (#369), so the editor opens it at once and offline, also after the VOD
was deleted. The cleanup stage keeps ``proxy/``.
"""

from __future__ import annotations

import contextlib
import logging
import math
import shutil
from pathlib import Path

from . import events, twitch
from .util import ffmpeg, run_ffmpeg

log = logging.getLogger(__name__)

MARGIN = 30  # seconds around the clip, as the editor asks for
HEIGHT = 480
FPS = 30
KEYFRAME_EVERY = 15
SECTION_QUALITY = "480p30"  # as the app's own preview sections (review::PREVIEW_QUALITY)


def covered(start: float, end: float) -> tuple[int, int]:
    """The whole VOD seconds the proxy of a clip from ``start`` to ``end`` covers."""
    return max(0, math.floor(start) - MARGIN), math.ceil(end) + MARGIN


def ffmpeg_args(source: Path, seek: float, length: float, out: Path) -> list[str]:
    """ffmpeg's arguments for ``length`` seconds of ``source`` from ``seek`` into ``out``.

    The picture of a downloaded section can start later than its sound (measured: 1 s). The gap is
    filled with the first picture and silence: a file that does not start at 0 is read at other times
    by ffmpeg's ``-ss`` and the webview's audio decoder than by its player.
    """
    k = str(KEYFRAME_EVERY)
    return [
        *["-v", "error", "-y", "-ss", f"{seek:.3f}", "-i", str(source), "-t", f"{length:.3f}"],
        *["-map", "0:v:0", "-map", "0:a:0?", "-vf"],
        *[f"scale=-2:{HEIGHT},fps={FPS}:start_time=0,format=yuv420p"],
        *["-af", "aresample=async=1:first_pts=0"],
        *["-c:v", "libx264", "-profile:v", "main", "-preset", "veryfast", "-crf", "26"],
        *["-g", k, "-keyint_min", k, "-sc_threshold", "0"],
        *["-c:a", "aac", "-b:a", "128k", "-ac", "2", "-movflags", "+faststart", "-map_chapters", "-1"],
        str(out),
    ]


def make(vod_id: str, d: Path, number: int, clip: dict, video: Path | None, cfg: dict) -> Path | None:
    """Make the proxy of clip ``number`` of the VOD in ``d``; ``None`` if it could not be made.

    The source is the local ``video`` if there is one, else a 480p section downloaded for it (the
    render's own section only reaches a few seconds around the clip). A failure only costs the
    editor's head start: it makes the proxy itself when the clip is opened.
    """
    start, end = covered(clip["start"], clip["end"])
    folder = d / "proxy"
    out = folder / f"{number:02d}_{start}_{end}.mp4"
    if out.is_file() and out.stat().st_size > 0:
        return out
    # A folder of its own, removed below
    section_dir = d / "sections" / f"proxy_{number:02d}"
    section = section_dir / f"{start}_{end}.mp4"
    # Not the app's name for it (`.part.mp4`): it may make the same preview for an open editor (#369)
    part = out.with_name(out.stem + ".core.mp4")
    try:
        folder.mkdir(parents=True, exist_ok=True)
        if video is not None and video.is_file():
            source, seek = video, float(start)
        else:
            section_dir.mkdir(parents=True, exist_ok=True)
            twitch.download_section(vod_id, section, start, end, SECTION_QUALITY, cfg["download_threads"])
            source, seek = section, 0.0
        length = float(end - start)
        cmd = [ffmpeg(), *ffmpeg_args(source, seek, length, part)]
        run_ffmpeg(cmd, length, lambda _: events.current().check_cancel())
        part.replace(out)
    except events.Cancelled:
        part.unlink(missing_ok=True)
        raise
    except Exception:  # noqa: BLE001  (the rendered clip matters more than its preview)
        log.warning("Editor preview of clip %d could not be made", number, exc_info=True)
        part.unlink(missing_ok=True)
        return None
    finally:
        shutil.rmtree(section_dir, ignore_errors=True)
    for old in folder.glob(f"{number:02d}_*.mp4"):
        if old != out and not old.name.endswith(".part.mp4"):
            with contextlib.suppress(OSError):  # locked on Windows while the editor shows it
                old.unlink()  # older times of this clip
    return out
