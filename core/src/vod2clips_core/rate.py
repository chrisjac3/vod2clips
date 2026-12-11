"""Rate and time left over a sliding window (#170).

A download's first seconds (connecting, reading the playlist) and short stalls made the old
estimate, ``elapsed / pct * (100 - pct)`` from the start of a step, jump around. :class:`Rate`
looks only at the last ``window`` seconds and says nothing until it has seen ``warmup`` seconds.
"""

from __future__ import annotations

import time
from collections import deque
from collections.abc import Callable


class Rate:
    """How fast a growing value (percent, bytes) grows, from samples of the last ``window`` s."""

    def __init__(
        self,
        window: float = 45.0,
        warmup: float = 10.0,
        clock: Callable[[], float] = time.monotonic,
    ) -> None:
        self.window = window
        self.warmup = warmup
        self.clock = clock
        self._samples: deque[tuple[float, float]] = deque()
        self._first: float | None = None

    def reset(self) -> None:
        """Start over, e.g. when the next step begins."""
        self._samples.clear()
        self._first = None

    def add(self, value: float) -> None:
        t = self.clock()
        if self._first is None:
            self._first = t
        if self._samples and value < self._samples[-1][1]:
            # The value went back (a new file, a restarted step): measure from here.
            self._samples.clear()
        self._samples.append((t, value))
        # Keep one sample older than the window, so the window is always fully covered.
        while len(self._samples) > 2 and t - self._samples[1][0] >= self.window:
            self._samples.popleft()

    @property
    def last(self) -> float | None:
        return self._samples[-1][1] if self._samples else None

    def per_second(self) -> float | None:
        """Growth per second, or ``None`` during the warm-up."""
        if self._first is None or len(self._samples) < 2:
            return None
        (t0, v0), (t1, v1) = self._samples[0], self._samples[-1]
        if t1 - self._first < self.warmup or t1 <= t0:
            return None
        return (v1 - v0) / (t1 - t0)

    def eta(self, total: float) -> float | None:
        """Seconds until the value reaches ``total``; ``None`` while unknown or stalled."""
        rate = self.per_second()
        last = self.last
        if rate is None or rate <= 0 or last is None:
            return None
        return max(0.0, (total - last) / rate)
