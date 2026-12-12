"""Locations of everything the pipeline reads or writes.

The original pipeline derived all paths from its own install folder. Here they come from the
``paths`` object of the config file that the app writes (ADR 0002/0004), so nothing depends on
where the package is installed. Modules read them through :func:`current`.
"""

from __future__ import annotations

import os
from dataclasses import dataclass, fields
from pathlib import Path


@dataclass(frozen=True)
class Paths:
    data: Path  # per-VOD working folders, state.json
    output: Path  # finished clips
    logs: Path  # pipeline.log, claude_usage.csv
    assets: Path  # base for relative asset paths in the config (overlay.file, endcard)
    music: Path
    sfx: Path
    fonts: Path
    models: Path  # face detection and RNNoise models
    ffmpeg: str | None = None  # explicit binaries; None = search PATH
    ffprobe: str | None = None
    twitch_downloader: str | None = None
    claude: str | None = None
    codex: str | None = None
    resolve_scripts: Path | None = None  # Resolve "Scripts/Utility" folder; None = default location
    prompt: Path | None = None  # own highlight prompt template; None = packaged default for the language

    @classmethod
    def from_dict(cls, raw: dict, base: Path) -> Paths:
        """Build from the config's ``paths`` object. Relative paths are resolved against ``base``."""

        def p(key: str, default: Path | None = None) -> Path:
            value = raw.get(key)
            if value is None:
                if default is None:
                    raise KeyError(f"paths.{key} missing in config")
                return default
            path = Path(os.path.expandvars(str(value)))
            return path if path.is_absolute() else base / path

        assets = p("assets")
        binaries = {
            k: (str(raw[k]) if raw.get(k) else None)
            for k in ("ffmpeg", "ffprobe", "twitch_downloader", "claude", "codex")
        }
        if binaries["ffmpeg"] and not binaries["ffprobe"]:
            # A downloaded ffmpeg build ships ffprobe next to it.
            ffmpeg = Path(binaries["ffmpeg"])
            sibling = ffmpeg.with_name(ffmpeg.name.replace("ffmpeg", "ffprobe"))
            binaries["ffprobe"] = str(sibling) if sibling.exists() else None
        return cls(
            data=p("data"),
            output=p("output"),
            logs=p("logs"),
            assets=assets,
            music=p("music", assets / "music"),
            sfx=p("sfx", assets / "sfx"),
            fonts=p("fonts", assets / "fonts"),
            models=p("models"),
            resolve_scripts=p("resolve_scripts") if raw.get("resolve_scripts") else None,
            prompt=p("prompt") if raw.get("prompt") else None,
            **binaries,
        )

    def asset(self, value: str | Path) -> Path:
        """Resolve a path from the pipeline settings (e.g. ``overlay.file``) against ``assets``."""
        path = Path(value)
        return path if path.is_absolute() else self.assets / path


_current: Paths | None = None


def use(paths: Paths) -> None:
    global _current
    _current = paths


def current() -> Paths:
    if _current is None:
        raise RuntimeError("vod2clips_core.paths.use() was not called")
    return _current


PATH_KEYS = tuple(f.name for f in fields(Paths))
