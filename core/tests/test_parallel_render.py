import threading
import time

import pytest

from vod2clips_core import main


def test_run_all_runs_n_at_once_and_keeps_order():
    running = peak = 0
    lock = threading.Lock()

    def fn(i):
        nonlocal running, peak
        with lock:
            running += 1
            peak = max(peak, running)
        time.sleep(0.05)
        with lock:
            running -= 1
        return i * 10

    assert main._run_all(fn, [1, 2, 3, 4], 2) == {1: 10, 2: 20, 3: 30, 4: 40}
    assert peak == 2


def test_run_all_stops_items_not_started_after_a_failure():
    started = []

    def fn(i):
        started.append(i)
        if i == 1:
            raise RuntimeError("clip 1 broke")
        time.sleep(0.1)

    with pytest.raises(RuntimeError, match="clip 1"):
        main._run_all(fn, [1, 2, 3, 4, 5], 2)
    assert 5 not in started


@pytest.mark.parametrize(
    ("setting", "cores", "encoder", "clips", "expected"),
    [
        (0, 16, "libx264", 10, 2),
        (0, 4, "libx264", 10, 1),
        (0, 16, "h264_nvenc", 10, 1),
        (3, 4, "h264_nvenc", 10, 3),  # an explicit setting wins
        (4, 16, "libx264", 2, 2),  # never more than clips
    ],
)
def test_workers(monkeypatch, setting, cores, encoder, clips, expected):
    monkeypatch.setattr(main.os, "cpu_count", lambda: cores)
    monkeypatch.setattr(main.render, "video_codec", lambda pref: ("-c:v", encoder))
    assert main._workers({"parallel_renders": setting}, clips) == expected


def test_workers_without_ffmpeg_falls_back_to_one(monkeypatch):
    def no_ffmpeg(pref):
        raise FileNotFoundError("ffmpeg not found")

    monkeypatch.setattr(main.os, "cpu_count", lambda: 16)
    monkeypatch.setattr(main.render, "video_codec", no_ffmpeg)
    assert main._workers({"parallel_renders": 0}, 10) == 1
