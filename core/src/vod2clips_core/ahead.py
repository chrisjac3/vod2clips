"""Fetch what the next items need while the current ones are worked on (#369)."""

import threading
from collections.abc import Callable
from concurrent.futures import Future, ThreadPoolExecutor


class Ahead:
    """Calls ``fetch`` for the items of ``order`` in the background, one at a time.

    At most ``limit`` items are fetched and not taken yet. The first item is fetched by the one who
    needs it, so a download never competes with the one somebody is waiting for at the start.
    """

    def __init__(self, fetch: Callable[[int], None], order: list[int], limit: int) -> None:
        self._fetch = fetch
        self._todo = list(order)
        self._limit = limit
        self._waiting: dict[int, Future] = {}
        self._lock = threading.Lock()
        self._pool = ThreadPoolExecutor(1, thread_name_prefix="ahead")

    def __enter__(self) -> "Ahead":
        return self

    def __exit__(self, *exc) -> None:
        with self._lock:
            self._todo.clear()
        self._pool.shutdown(cancel_futures=True)

    def take(self, item: int) -> None:
        """Return once ``item`` is fetched, or raise what its ``fetch`` raised; then fetch ahead."""
        with self._lock:
            started = self._waiting.pop(item, None)
            if item in self._todo:
                self._todo.remove(item)
        if started:
            started.result()
        else:
            self._fetch(item)
        with self._lock:
            while self._todo and len(self._waiting) < self._limit:
                following = self._todo.pop(0)
                self._waiting[following] = self._pool.submit(self._fetch, following)
