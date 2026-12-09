"""Musik und Soundeffekte aus assets/ fuer die Auswahl durch Claude."""

from pathlib import Path

from . import paths

AUDIO_EXT = {".mp3", ".wav", ".m4a", ".ogg", ".flac", ".aac"}


def _scan(folder: Path) -> dict[str, Path]:
    found = {}
    if not folder.is_dir():
        return found
    for f in sorted(folder.rglob("*")):
        # "._datei" sind macOS-Metadaten, keine Audiodateien
        if f.is_file() and f.suffix.lower() in AUDIO_EXT and not f.name.startswith("._"):
            found[f.relative_to(folder).as_posix()] = f
    return found


def music() -> dict[str, Path]:
    return _scan(paths.current().music)


def sfx() -> dict[str, Path]:
    return _scan(paths.current().sfx)
