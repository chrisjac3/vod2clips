import json
import logging
import os
import shutil
import subprocess
import sys
from pathlib import Path

from . import paths

log = logging.getLogger("clipper")


def setup_logging() -> None:
    logs = paths.current().logs
    logs.mkdir(parents=True, exist_ok=True)
    fmt = logging.Formatter("%(asctime)s %(levelname)s %(message)s", "%Y-%m-%d %H:%M:%S")
    log.setLevel(logging.INFO)
    for h in (
        logging.StreamHandler(sys.stdout),
        logging.FileHandler(logs / "pipeline.log", encoding="utf-8"),
    ):
        h.setFormatter(fmt)
        log.addHandler(h)


def load_config(config_file: Path) -> dict:
    """Pipeline settings (keys as in the original config.json) plus a ``paths`` object.

    Activates the paths for all modules and returns the settings without ``paths``.
    """
    with open(config_file, encoding="utf-8") as f:
        cfg = json.load(f)
    paths.use(paths.Paths.from_dict(cfg.pop("paths"), Path(config_file).resolve().parent))
    return cfg


def read_json(path: Path, default=None):
    if not path.exists():
        return default
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def write_json(path: Path, data) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(path.suffix + ".tmp")
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(data, f, ensure_ascii=False, indent=2)
    os.replace(tmp, path)


def find_tool(name: str, explicit: str | None = None) -> str:
    if explicit:
        if Path(explicit).exists():
            return explicit
        raise FileNotFoundError(f"{name} nicht gefunden: {explicit}")
    found = shutil.which(name)
    if found:
        return found
    raise FileNotFoundError(f"{name} nicht gefunden (weder konfiguriert noch im PATH)")


def ffmpeg() -> str:
    return find_tool("ffmpeg", paths.current().ffmpeg)


def ffprobe() -> str:
    return find_tool("ffprobe", paths.current().ffprobe)


def twitch_downloader() -> str:
    return find_tool("TwitchDownloaderCLI", paths.current().twitch_downloader)


def claude_cli() -> str:
    configured = paths.current().claude
    if configured:
        return find_tool("claude", configured)
    home = Path.home()
    for p in (home / ".local" / "bin" / "claude.exe", home / ".local" / "bin" / "claude"):
        if p.exists():
            return str(p)
    return find_tool("claude")


def run(cmd: list, **kw) -> subprocess.CompletedProcess:
    log.debug("run: %s", " ".join(map(str, cmd)))
    res = subprocess.run(
        [str(c) for c in cmd], capture_output=True, text=True, encoding="utf-8", errors="replace", **kw
    )
    if res.returncode != 0:
        tail = (res.stderr or res.stdout or "")[-2000:]
        raise RuntimeError(f"Befehl fehlgeschlagen ({res.returncode}): {cmd[0]}\n{tail}")
    return res


def hms(sec: float) -> str:
    sec = max(0, int(sec))
    return f"{sec // 3600:02d}:{sec % 3600 // 60:02d}:{sec % 60:02d}"


class ProgressBar:
    """Einzeilige Fortschrittsanzeige im Terminal. Ohne Terminal (geplante Aufgabe) bleibt sie stumm."""

    def __init__(self, title: str, width: int = 30):
        self.title, self.width = title, width
        self.tty = sys.stdout.isatty()
        self.last_len = 0

    def update(self, pct: float, label: str = "", extra: str = "") -> None:
        if not self.tty:
            return
        pct = max(0.0, min(100.0, pct))
        filled = int(self.width * pct / 100)
        bar = "#" * filled + "-" * (self.width - filled)
        line = f"{self.title} | {label:<14} [{bar}] {pct:5.1f}%  {extra}"
        sys.stdout.write("\r" + line + " " * max(0, self.last_len - len(line)))
        sys.stdout.flush()
        self.last_len = len(line)

    def close(self) -> None:
        if self.tty and self.last_len:
            sys.stdout.write("\n")
            sys.stdout.flush()
        self.last_len = 0


def fmt_duration(sec: float) -> str:
    sec = int(max(0, sec))
    return f"{sec // 3600}:{sec % 3600 // 60:02d}:{sec % 60:02d}"
