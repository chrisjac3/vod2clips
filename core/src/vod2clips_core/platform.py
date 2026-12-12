"""Platform-specific helpers. Everything OS-dependent in the core lives here (ADR 0007)."""

from __future__ import annotations

import os
import shutil
import subprocess
import sys
from pathlib import Path
from typing import IO

_awake: subprocess.Popen | None = None


def keep_awake() -> None:
    """Prevent standby while this process runs (screen may turn off).

    The desktop app does this itself; the CLI calls it only with ``--keep-awake``.
    """
    if sys.platform == "win32":
        import ctypes

        es_continuous, es_system_required = 0x80000000, 0x00000001
        ctypes.windll.kernel32.SetThreadExecutionState(es_continuous | es_system_required)
        return
    # Both helpers end by themselves when this process exits.
    pid = str(os.getpid())
    if sys.platform == "darwin":
        cmd = ["/usr/bin/caffeinate", "-i", "-w", pid]
    elif inhibit := shutil.which("systemd-inhibit"):
        cmd = [inhibit, "--what=sleep:idle", "--who=VOD2Clips", "--why=Making clips"]
        cmd += ["tail", f"--pid={pid}", "-f", "/dev/null"]
    else:
        return
    global _awake  # noqa: PLW0603 (one helper per process)
    if _awake is None or _awake.poll() is not None:
        _awake = subprocess.Popen(  # noqa: S603
            cmd,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )


def try_lock(lock_file: Path) -> IO | None:
    """Non-blocking exclusive lock on ``lock_file``. Returns the open handle, or None if taken.

    Different VODs may run in parallel; the same VOD must not run twice.
    """
    lock_file.parent.mkdir(parents=True, exist_ok=True)
    fh = open(lock_file, "a+")  # noqa: SIM115 (the handle is the lock and is returned)
    try:
        if sys.platform == "win32":
            import msvcrt

            fh.seek(0)
            msvcrt.locking(fh.fileno(), msvcrt.LK_NBLCK, 1)
        else:
            import fcntl

            fcntl.flock(fh.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        fh.close()
        return None
    return fh


def font_dirs() -> list[Path]:
    """Folders with the fonts installed on this computer (#162), as in the app's Platform trait."""
    if sys.platform == "win32":
        dirs = [Path(os.environ.get("WINDIR", "C:/Windows")) / "Fonts"]
        if os.environ.get("LOCALAPPDATA"):
            dirs.append(Path(os.environ["LOCALAPPDATA"]) / "Microsoft" / "Windows" / "Fonts")
        return dirs
    if sys.platform == "darwin":
        return [Path("/System/Library/Fonts"), Path("/Library/Fonts"), Path.home() / "Library" / "Fonts"]
    return [
        Path("/usr/share/fonts"),
        Path("/usr/local/share/fonts"),
        Path.home() / ".local" / "share" / "fonts",
    ]


def font_depth() -> int:
    """How many levels of subfolders hold fonts; Linux sorts them by type and family
    (``truetype/dejavu``)."""
    return 2 if sys.platform == "linux" else 1


def fallback_font() -> Path | None:
    """Impact from the system, for titles when no font is bundled; None where there is none."""
    if sys.platform == "win32":
        font = Path("C:/Windows/Fonts/impact.ttf")
    elif sys.platform == "darwin":
        font = Path("/System/Library/Fonts/Supplemental/Impact.ttf")
    else:
        return None
    return font if font.is_file() else None


def resolve_scripts_dir() -> Path | None:
    """Default folder for DaVinci Resolve utility scripts, or None if Resolve is not installed."""
    if sys.platform == "win32":
        base = Path(os.environ.get("APPDATA", "")) / "Blackmagic Design" / "DaVinci Resolve"
        scripts = base / "Support" / "Fusion" / "Scripts" / "Utility"
    elif sys.platform == "darwin":
        base = Path.home() / "Library" / "Application Support" / "Blackmagic Design" / "DaVinci Resolve"
        scripts = base / "Fusion" / "Scripts" / "Utility"
    else:
        base = Path.home() / ".local" / "share" / "DaVinciResolve"
        scripts = base / "Fusion" / "Scripts" / "Utility"
    return scripts if base.is_dir() else None
