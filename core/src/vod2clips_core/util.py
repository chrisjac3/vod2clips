import json
import logging
import os
import shutil
import subprocess
import sys
import tempfile
from collections.abc import Callable, Iterator
from contextlib import contextmanager, suppress
from pathlib import Path

from . import paths

log = logging.getLogger("clipper")


def setup_logging(console: logging.Handler | None = None) -> None:
    """Log to ``logs/pipeline.log`` and to ``console`` (default: stdout for humans)."""
    logs = paths.current().logs
    logs.mkdir(parents=True, exist_ok=True)
    fmt = logging.Formatter("%(asctime)s %(levelname)s %(message)s", "%Y-%m-%d %H:%M:%S")
    log.setLevel(logging.INFO)
    for h in list(log.handlers):  # a second run in the same process (tests) must not log twice
        log.removeHandler(h)
        h.close()
    file_handler = logging.FileHandler(logs / "pipeline.log", encoding="utf-8")
    file_handler.setFormatter(fmt)
    if console is None:
        console = logging.StreamHandler(sys.stdout)
        console.setFormatter(fmt)
    for h in (console, file_handler):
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
        raise FileNotFoundError(f"{name} not found: {explicit}")
    found = shutil.which(name)
    if found:
        return found
    raise FileNotFoundError(f"{name} not found (neither configured nor on PATH)")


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
    if "input" not in kw:
        # Never inherit our stdin: in --json mode it is the app's command pipe, and ffmpeg blocks on it.
        kw.setdefault("stdin", subprocess.DEVNULL)
    res = subprocess.run(
        [str(c) for c in cmd], capture_output=True, text=True, encoding="utf-8", errors="replace", **kw
    )
    if res.returncode != 0:
        tail = (res.stderr or res.stdout or "")[-2000:]
        raise RuntimeError(f"Command failed ({res.returncode}): {cmd[0]}\n{tail}")
    return res


def failure_text(error: Exception, limit: int = 500) -> str:
    """The error for the app, at most ``limit`` characters with the cause kept (#401).

    ffmpeg names the cause at the end of its output, TwitchDownloaderCLI before a .NET stack trace.
    """
    lines = [line.rstrip() for line in str(error).splitlines()]
    text = "\n".join(x for x in lines if x and not x.lstrip().startswith(("at ", "bei "))) or repr(error)
    if len(text) <= limit:
        return text
    head = text.partition("\n")[0][: limit // 3]
    return f"{head}\n…{text[len(head) + 2 - limit :]}"


def run_ffmpeg(cmd: list, duration: float, on_pct: Callable[[float], None], **kw) -> None:
    """Like :func:`run` for ffmpeg, reporting progress (0-100) from ``-progress pipe:1``.

    What ``on_pct`` raises, such as a cancel, stops ffmpeg."""
    full = [str(cmd[0]), "-progress", "pipe:1", "-nostats", *map(str, cmd[1:])]
    log.debug("run: %s", " ".join(full))
    # stderr goes to a file: a full pipe would block ffmpeg while we read stdout.
    with tempfile.TemporaryFile("w+", encoding="utf-8", errors="replace") as err:
        proc = subprocess.Popen(
            full,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=err,
            text=True,
            encoding="utf-8",
            errors="replace",
            **kw,
        )
        assert proc.stdout is not None
        try:
            for line in proc.stdout:
                key, _, value = line.strip().partition("=")
                if key == "out_time_us" and value.isdigit() and duration > 0:
                    on_pct(min(100.0, int(value) / 1e6 / duration * 100))
        except BaseException:
            proc.kill()
            proc.wait()  # until then Windows keeps its files locked
            raise
        if proc.wait() != 0:
            err.seek(0)
            raise RuntimeError(f"Command failed ({proc.returncode}): {cmd[0]}\n{err.read()[-2000:]}")
    on_pct(100.0)  # ffmpeg's last time is a little before the end


@contextmanager
def finished_video(out: Path) -> Iterator[Path]:
    """The path to write ``out`` to; it gets its name when it is complete.

    After an error or a cancel nothing stays behind: the folder holds the user's finished clips.
    """
    part = out.with_name(out.stem + ".part.mp4")
    try:
        yield part
        part.replace(out)
    except BaseException:
        with suppress(OSError):
            part.unlink(missing_ok=True)
        raise


def hms(sec: float) -> str:
    sec = max(0, int(sec))
    return f"{sec // 3600:02d}:{sec % 3600 // 60:02d}:{sec % 60:02d}"


class ProgressBar:
    """Single-line progress display in the terminal. Without a terminal (scheduled task) it stays silent."""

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
