"""Music and sound effects from assets/ for Claude to choose from."""

import logging
from functools import cache
from pathlib import Path

from . import paths
from .util import ffmpeg, run

log = logging.getLogger(__name__)

AUDIO_EXT = {".mp3", ".wav", ".m4a", ".ogg", ".flac", ".aac"}


def _scan(folder: Path) -> dict[str, Path]:
    found = {}
    if not folder.is_dir():
        return found
    for f in sorted(folder.rglob("*")):
        # "._file" entries are macOS metadata, not audio files
        if f.is_file() and f.suffix.lower() in AUDIO_EXT and not f.name.startswith("._"):
            found[f.relative_to(folder).as_posix()] = f
    return found


def music() -> dict[str, Path]:
    return _scan(paths.current().music)


def sfx() -> dict[str, Path]:
    return _scan(paths.current().sfx)


def playable(file: Path) -> bool:
    """Whether ffmpeg can decode ``file``; a damaged download must not abort the render."""
    try:
        st = file.stat()
    except OSError as e:
        log.warning("Audio file '%s' cannot be read, ignored: %s", file.name, e)
        return False
    return _decodes(file, st.st_size, st.st_mtime_ns)


@cache
def _decodes(file: Path, size: int, mtime: int) -> bool:
    """Decodes the first audio frame. Size and time are cache keys: a replaced file is checked again."""
    cmd = [ffmpeg(), "-v", "error", "-i", file.resolve(), "-map", "0:a:0", "-frames:a", "1"]
    try:
        out = run([*cmd, "-f", "framecrc", "-"]).stdout
    except RuntimeError as e:
        log.warning("Audio file '%s' is damaged or not audio, ignored: %s", file.name, e)
        return False
    # Only "#" header lines: the file has an audio stream without any sound in it
    if all(line.startswith("#") for line in out.splitlines()):
        log.warning("Audio file '%s' is empty, ignored", file.name)
        return False
    return True
