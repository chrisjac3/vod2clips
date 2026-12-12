"""Find a font by its family name among the asset fonts and the installed ones (#162).

The family name comes from the font's ``name`` table (name ID 1, Windows names first), the same
way the app lists fonts, so a family picked in the settings is found here.
"""

from __future__ import annotations

import struct
from functools import lru_cache
from pathlib import Path

from . import paths, platform

EXTENSIONS = (".ttf", ".otf")


def family(path: Path) -> str | None:
    """The family name of a TrueType/OpenType file; None if it cannot be read."""
    try:
        with path.open("rb") as f:
            head = f.read(12)
            (tables,) = struct.unpack(">H", head[4:6])
            directory = f.read(16 * tables)
            for i in range(tables):
                tag, _, offset, length = struct.unpack(">4sIII", directory[16 * i : 16 * i + 16])
                if tag == b"name":
                    f.seek(offset)
                    return _family_in_name_table(f.read(min(length, 1 << 20)))
    except (OSError, struct.error):
        return None
    return None


def _family_in_name_table(data: bytes) -> str | None:
    _, count, strings = struct.unpack(">HHH", data[:6])
    mac = None
    for i in range(count):
        rec = data[6 + 12 * i : 18 + 12 * i]
        if len(rec) < 12:
            break
        platform_id, _, _, name_id, length, offset = struct.unpack(">HHHHHH", rec)
        if name_id != 1:
            continue
        raw = data[strings + offset : strings + offset + length]
        if platform_id in (0, 3):
            try:
                return raw.decode("utf-16-be")
            except UnicodeDecodeError:
                continue
        if platform_id == 1 and mac is None:
            mac = raw.decode("latin-1")
    return mac


def _files(folder: Path, depth: int) -> list[Path]:
    try:
        entries = sorted(folder.iterdir())
    except OSError:
        return []
    found = []
    for p in entries:
        if p.name.startswith("."):
            continue
        if p.is_dir():
            if depth > 0:
                found += _files(p, depth - 1)
        elif p.suffix.lower() in EXTENSIONS:
            found.append(p)
    return found


def _by_family(files: list[Path]) -> dict[str, Path]:
    """Lower-case family → file; of several files the shortest name (usually the regular style)."""
    fonts: dict[str, Path] = {}
    for f in files:
        name = family(f)
        if not name or not name.strip():
            continue
        key = name.lower()
        if key not in fonts or len(f.name) < len(fonts[key].name):
            fonts[key] = f
    return fonts


@lru_cache(maxsize=1)
def installed() -> dict[str, Path]:
    """The fonts installed on this computer by family; read once per process."""
    return _by_family([f for d in platform.font_dirs() for f in _files(d, platform.font_depth())])


def asset_fonts() -> list[Path]:
    return sorted(p for p in paths.current().fonts.glob("*") if p.suffix.lower() in EXTENSIONS)


def find(name: str) -> Path | None:
    """The file for ``name``: an asset font whose file name contains it (as before #162), an asset
    font of that family, or an installed font of that family. None if there is none."""
    if not name.strip():
        return None
    key = name.lower().replace(" ", "")
    assets = asset_fonts()
    for f in assets:
        if key in f.stem.lower():
            return f
    return _by_family(assets).get(name.lower()) or installed().get(name.lower())
