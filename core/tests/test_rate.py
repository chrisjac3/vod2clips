import pytest

from vod2clips_core.rate import Rate


class Clock:
    def __init__(self) -> None:
        self.t = 0.0

    def __call__(self) -> float:
        return self.t


def feed(rate: Rate, clock: Clock, points: list[tuple[float, float]]) -> None:
    for t, value in points:
        clock.t = t
        rate.add(value)


def test_nothing_is_said_during_the_warm_up():
    clock = Clock()
    rate = Rate(window=30, warmup=10, clock=clock)
    feed(rate, clock, [(0, 0), (3, 5), (6, 10)])
    assert rate.per_second() is None
    assert rate.eta(100) is None
    feed(rate, clock, [(10, 16)])
    assert rate.per_second() == pytest.approx(1.6)


def test_a_slow_start_does_not_spoil_the_estimate():
    # 20 s to connect, then 1 % per second: the old estimate from the step start said 140 s
    # at 30 %, the real time left is 70 s.
    clock = Clock()
    rate = Rate(window=20, warmup=10, clock=clock)
    feed(rate, clock, [(0, 0), (20, 0)] + [(20 + s, s) for s in range(1, 31)])
    assert rate.eta(100) == pytest.approx(70, abs=1)


def test_the_window_follows_a_change_of_speed():
    clock = Clock()
    rate = Rate(window=10, warmup=5, clock=clock)
    feed(rate, clock, [(t, t * 2.0) for t in range(0, 31)])  # 2 %/s
    feed(rate, clock, [(30 + t, 60 + t * 0.5) for t in range(1, 21)])  # then 0.5 %/s
    assert rate.per_second() == pytest.approx(0.5)
    assert rate.eta(100) == pytest.approx(60)


def test_a_stall_or_a_restart_gives_no_estimate():
    clock = Clock()
    rate = Rate(window=10, warmup=0, clock=clock)
    feed(rate, clock, [(t, 40) for t in range(0, 15)])
    assert rate.eta(100) is None
    feed(rate, clock, [(15, 5)])  # went back: measure again from here
    assert rate.per_second() is None
    feed(rate, clock, [(17, 9)])
    assert rate.per_second() == pytest.approx(2)


def test_reset_starts_a_new_warm_up():
    clock = Clock()
    rate = Rate(window=10, warmup=5, clock=clock)
    feed(rate, clock, [(t, t) for t in range(0, 10)])
    assert rate.per_second() == pytest.approx(1)
    rate.reset()
    feed(rate, clock, [(10, 0), (12, 4)])
    assert rate.per_second() is None
