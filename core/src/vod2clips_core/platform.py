"""Platform-specific helpers. Everything OS-dependent in the core lives here (ADR 0007)."""

from __future__ import annotations

import sys
from pathlib import Path
from typing import IO


def keep_awake() -> None:
    """Prevent standby while this process runs (screen may turn off).

    The desktop app does this itself; the CLI calls it only with ``--keep-awake``.
    """
    if sys.platform == "win32":
        import ctypes

        es_continuous, es_system_required = 0x80000000, 0x00000001
        ctypes.windll.kernel32.SetThreadExecutionState(es_continuous | es_system_required)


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


def resolve_scripts_dir() -> Path | None:
    """Default folder for DaVinci Resolve utility scripts, or None if Resolve is not installed."""
    if sys.platform != "win32":
        return None
    import os

    base = Path(os.environ.get("APPDATA", "")) / "Blackmagic Design" / "DaVinci Resolve"
    if not base.is_dir():
        return None
    return base / "Support" / "Fusion" / "Scripts" / "Utility"
