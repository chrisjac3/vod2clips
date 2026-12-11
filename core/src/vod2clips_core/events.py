"""Structured events for the app (protocol v1, ADR 0002, ``protocol/v1/events.schema.json``).

With ``--json`` the core writes one JSON object per line to stdout and nothing else. Without it,
the emitter is disabled and the CLI logs for humans as before.
"""

from __future__ import annotations

import json
import logging
import sys
import threading
import time
from collections.abc import Iterator
from contextlib import contextmanager
from datetime import UTC, datetime
from typing import Any, Literal, TextIO

from . import __version__

PROTOCOL_MAJOR = 1
PROTOCOL_VERSION = f"{PROTOCOL_MAJOR}.2"  # 1.2: `clip` (#136)
PROGRESS_INTERVAL_S = 0.25  # at most 4 progress events per second and stage

Stage = Literal[
    "list", "download", "audio", "transcribe", "select", "facecam", "render", "resolve", "cleanup"
]


class Emitter:
    def __init__(self, stream: TextIO | None = None, *, enabled: bool = True, clock=time.monotonic) -> None:
        self.stream = stream
        self.enabled = enabled
        self.vod: str | None = None  # added to every event while set
        self.clip: str | None = None  # the same for a Twitch clip job (#136)
        self._clock = clock
        self._last_progress: dict[str, float] = {}
        self._lock = threading.Lock()
        self.cancel_requested = threading.Event()

    def emit(self, type_: str, **fields: Any) -> None:
        if not self.enabled:
            return
        event: dict[str, Any] = {
            "v": PROTOCOL_MAJOR,
            "type": type_,
            "ts": datetime.now(UTC).isoformat(timespec="milliseconds").replace("+00:00", "Z"),
        }
        vod = fields.pop("vod", None) or self.vod
        if vod:
            event["vod"] = str(vod)
        elif self.clip:
            event["clip"] = self.clip
        event.update(fields)
        line = json.dumps(event, ensure_ascii=False, separators=(",", ":"))
        with self._lock:
            stream = self.stream or sys.stdout
            stream.write(line + "\n")
            stream.flush()

    def hello(self, *, cuda: bool) -> None:
        self.emit(
            "hello",
            protocol_version=PROTOCOL_VERSION,
            core_version=__version__,
            python=".".join(map(str, sys.version_info[:3])),
            cuda=cuda,
        )

    def stage(self, name: Stage, state: Literal["start", "end", "skip"]) -> None:
        self._last_progress.pop(name, None)
        self.emit("stage", name=name, state=state)

    @contextmanager
    def stage_span(self, name: Stage) -> Iterator[None]:
        """``start`` before, ``end`` after the block; no ``end`` when it raises (``error`` follows)."""
        self.stage(name, "start")
        yield
        self.stage(name, "end")

    def check_cancel(self) -> None:
        """Raise :class:`Cancelled` at a safe point if the app sent ``cancel``."""
        if self.cancel_requested.is_set():
            raise Cancelled

    def listen_for_cancel(self, stream: TextIO | None = None) -> threading.Thread:
        """Read commands from stdin in the background; ``cancel`` sets :attr:`cancel_requested`."""

        def read() -> None:
            try:
                for line in stream or sys.stdin:
                    if line.strip() == "cancel":
                        self.cancel_requested.set()
                        return
            except (OSError, ValueError):  # no readable stdin (closed or captured): nothing to listen to
                return

        thread = threading.Thread(target=read, name="cancel-listener", daemon=True)
        thread.start()
        return thread

    def progress(
        self,
        stage: Stage,
        pct: float,
        *,
        eta_s: float | None = None,
        speed: float | None = None,
        unit: str | None = None,
    ) -> None:
        """Throttled to PROGRESS_INTERVAL_S per stage; 0 % and 100 % always go through."""
        pct = min(100.0, max(0.0, float(pct)))
        now = self._clock()
        last = self._last_progress.get(stage)
        if last is not None and now - last < PROGRESS_INTERVAL_S and 0.0 < pct < 100.0:
            return
        self._last_progress[stage] = now
        self.emit(
            "progress",
            stage=stage,
            pct=round(pct, 2),
            eta_s=None if eta_s is None else max(0.0, round(eta_s, 1)),
            speed=None if speed is None else max(0.0, round(speed, 3)),
            unit=unit,
        )

    def log(self, level: Literal["debug", "info", "warning", "error"], msg: str) -> None:
        self.emit("log", level=level, msg=msg)

    def usage(
        self,
        *,
        model: str,
        input: int,  # noqa: A002 - protocol field name
        cache_write: int,
        cache_read: int,
        output: int,
        cost_usd: float,
        duration_s: float,
    ) -> None:
        self.emit(
            "usage",
            model=model,
            input=input,
            cache_write=cache_write,
            cache_read=cache_read,
            output=output,
            cost_usd=cost_usd,
            duration_s=duration_s,
        )

    def clip_done(
        self, *, index: int, title: str, hook: str, caption: str, start: float, end: float, files: list[str]
    ) -> None:
        self.emit(
            "clip_done",
            index=index,
            title=title,
            hook=hook,
            caption=caption,
            start=start,
            end=end,
            files=[str(f) for f in files],
        )

    def selection_ready(self, *, clips: int) -> None:
        self.emit("selection_ready", clips=clips)

    def vod_done(self, *, clips: int, out_dir: str) -> None:
        self.emit("vod_done", clips=clips, out_dir=str(out_dir))

    def error(self, code: str, msg: str, *, retryable: bool = False) -> None:
        self.emit("error", code=code, msg=msg, retryable=retryable)

    def done(self, exit_code: int, summary: str) -> None:
        self.emit("done", exit_code=exit_code, summary=summary)


class Cancelled(Exception):  # noqa: N818 - reads better at the raise sites
    """The app asked to stop; raised between atomic steps so caches and part files stay reusable."""


class LogHandler(logging.Handler):
    """Forwards log records as ``log`` events (replaces the console handler in ``--json`` mode)."""

    LEVELS = {logging.DEBUG: "debug", logging.INFO: "info", logging.WARNING: "warning"}

    def __init__(self, emitter: Emitter) -> None:
        super().__init__()
        self.emitter = emitter

    def emit(self, record: logging.LogRecord) -> None:
        try:
            msg = record.getMessage()
            if record.exc_info:
                msg += "\n" + logging.Formatter().formatException(record.exc_info)
            self.emitter.log(self.LEVELS.get(record.levelno, "error"), msg)
        except Exception:  # noqa: BLE001
            self.handleError(record)


_current = Emitter(enabled=False)


def use(emitter: Emitter) -> None:
    global _current
    _current = emitter


def current() -> Emitter:
    return _current
