"""Whether a run has room on the data and the output drive, before it downloads or renders (#479).

The numbers are estimates on the safe side: a run that stops here would most likely have failed later,
after hours of downloading.
"""

import os
import re
import shutil
from collections.abc import Sequence
from pathlib import Path

from . import paths
from .util import log, read_json

MB, GB = 1e6, 1e9
RESERVE = 0.5 * GB  # stays free on each drive: Windows and other programs need some, too

AUDIO_RATE = 0.025 * MB  # bytes per second of a VOD's audio rendition
WAV_RATE = 0.032 * MB  # 16 kHz, mono, 16 bit
VIDEO_RATES = {1080: 1.1 * MB, 936: 1.0 * MB, 720: 0.6 * MB, 480: 0.25 * MB, 360: 0.12 * MB, 160: 0.05 * MB}
"""Bytes per second by height, of streams with a high bitrate."""
CLIP_DATA = 150 * MB  # section download and working files of one clip
CLIP_OUTPUT = 150 * MB  # both versions and the package for the editors


def video_rate(quality: str) -> float:
    """Bytes per second of a VOD in ``quality``, e.g. ``1080p60``; the best one when it is unknown."""
    height = re.match(r"\d+", quality)
    return VIDEO_RATES.get(int(height[0]) if height else 1080, VIDEO_RATES[1080])


def vod_seconds(chat_file: Path) -> float:
    """Length of the VOD as its chat log names it; 0 when that is not known."""
    try:
        return float(read_json(chat_file)["video"]["length"])
    except (OSError, ValueError, KeyError, TypeError):
        return 0.0


def for_vod(seconds: float, cfg: dict, d: Path, *, audio_only: bool, download: bool) -> float:
    """Bytes the download and the working audio of a VOD take in its data folder ``d``."""
    video, audio = d / "vod.mp4", d / "audio.m4a"
    need = 0.0
    if download and not (audio if audio_only else video).exists():
        # Twice: the parts are merged into a second file before they are deleted
        need += 2 * seconds * (AUDIO_RATE if audio_only else video_rate(cfg["quality"]))
    if download and not (d / "audio.wav").exists():
        need += seconds * WAV_RATE
    return need


def _existing(path: Path) -> Path:
    path = path.resolve()
    return next((p for p in (path, *path.parents) if p.exists()), path)


def check(needs: Sequence[tuple[Path, float]]) -> None:
    """Raise when a drive has less room than all ``needs`` (folder, bytes) on it take together."""
    drives: dict[int, tuple[Path, float]] = {}
    for folder, need in needs:
        folder = _existing(folder)
        device = os.stat(folder).st_dev
        first, sum_ = drives.get(device, (folder, RESERVE))
        drives[device] = (first, sum_ + need)
    for folder, need in drives.values():
        try:
            free = shutil.disk_usage(folder).free
        except OSError as e:
            log.warning("Free space of %s unknown: %s", folder, e)
            continue
        if free < need:
            where = folder.drive or folder
            # The app reads the numbers from this text (failure.ts)
            raise RuntimeError(
                f"not enough disk space on {where} - {free / GB:.1f} GB free, about {need / GB:.1f} GB needed"
            )


def check_run(data: float, clips: int, *, output: float = 0.0) -> None:
    """:func:`check` for ``clips`` clips, plus ``data`` and ``output`` bytes in those folders."""
    p = paths.current()
    check([(p.data, data + clips * CLIP_DATA), (p.output, output + clips * CLIP_OUTPUT)])
