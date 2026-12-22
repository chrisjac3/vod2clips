"""Sections download while clips render (#369)."""

import shutil
import sys
import threading
import time

import pytest

from vod2clips_core import events, main, proxy, twitch, util
from vod2clips_core.ahead import Ahead


def until(check, seconds=5.0):
    end = time.monotonic() + seconds
    while not check():
        assert time.monotonic() < end, "waited too long"
        time.sleep(0.005)


def test_the_next_items_are_fetched_in_order_and_no_more_than_the_limit():
    fetched = []
    with Ahead(fetched.append, [1, 2, 3, 4, 5], 2) as ahead:
        assert fetched == [], "nothing before the first one is needed"
        ahead.take(1)
        until(lambda: len(fetched) == 3)
        time.sleep(0.05)
        assert fetched == [1, 2, 3]
        ahead.take(2)
        until(lambda: len(fetched) == 4)
        ahead.take(3)
        ahead.take(4)
        ahead.take(5)
    assert fetched == [1, 2, 3, 4, 5], "each once"


def test_a_failed_fetch_is_raised_for_its_own_item():
    def fetch(i):
        if i == 2:
            raise RuntimeError("no section 2")

    with Ahead(fetch, [1, 2, 3], 1) as ahead:
        ahead.take(1)
        with pytest.raises(RuntimeError, match="no section 2"):
            ahead.take(2)


def test_leaving_drops_what_has_not_started():
    fetched, go = [], threading.Event()

    def fetch(i):
        fetched.append(i)
        if i == 2:
            go.wait(5)

    with Ahead(fetch, [1, 2, 3, 4], 3) as ahead:
        ahead.take(1)
        until(lambda: 2 in fetched)
        threading.Timer(0.05, go.set).start()
    assert fetched == [1, 2]


def test_an_item_outside_the_order_is_fetched_when_needed():
    fetched = []
    with Ahead(fetched.append, [], 1) as ahead:
        ahead.take(7)
    assert fetched == [7]


def test_two_sections_at_once_keep_their_own_temp_folder(monkeypatch, tmp_path):
    both = threading.Barrier(2, timeout=5)
    kept = {}

    def download(vod_id, cmd, temp, **kw):
        assert kw == {"quiet": True}
        temp.mkdir()
        (temp / "part").write_bytes(b"x")
        both.wait()  # the other one has cleared and filled its folder too
        kept[temp.name] = (temp / "part").exists()
        cmd[cmd.index("-o") + 1].write_bytes(b"video")

    monkeypatch.setattr(twitch, "_download_with_progress", download)
    monkeypatch.setattr(twitch, "twitch_downloader", lambda: "TwitchDownloaderCLI")
    monkeypatch.setattr(twitch, "ffmpeg", lambda: "ffmpeg")
    threads = [
        threading.Thread(target=twitch.download_section, args=("1", tmp_path / f"{i}.mp4", 0, 5, "1080p", 4))
        for i in (1, 2)
    ]
    for t in threads:
        t.start()
    for t in threads:
        t.join(10)
    assert kept == {"1.tmp": True, "2.tmp": True}
    assert (tmp_path / "1.mp4").exists() and (tmp_path / "2.mp4").exists()


def test_cancelling_leaves_out_the_remaining_previews(monkeypatch, tmp_path):
    em = events.Emitter(enabled=False)
    monkeypatch.setattr(events, "_current", em)
    made = []

    def make(vod_id, d, number, clip, video, cfg):
        made.append(number)
        if number == 2:
            em.cancel_requested.set()
            em.check_cancel()  # as the download and ffmpeg do while they run

    monkeypatch.setattr(proxy, "make", make)
    main._editor_previews("1", tmp_path, [{}, {}, {}], [1, 2, 3], None, {})
    assert made == [1, 2]


def test_a_cancel_stops_a_running_section_download(monkeypatch, tmp_path):
    em = events.Emitter(enabled=False)
    monkeypatch.setattr(events, "_current", em)
    em.cancel_requested.set()
    code = "import time; print('[STATUS] - Downloading 1% [1/4]', flush=True); time.sleep(30)"
    began = time.monotonic()
    with pytest.raises(events.Cancelled):
        twitch._download_with_progress("1", [sys.executable, "-c", code], tmp_path, quiet=True)
    assert time.monotonic() - began < 10


@pytest.mark.skipif(shutil.which("ffmpeg") is None, reason="ffmpeg not on PATH")
def test_a_cancel_stops_a_running_ffmpeg(tmp_path):
    def cancel(pct):
        raise events.Cancelled

    out = tmp_path / "out.mp4"
    source = ["-re", "-f", "lavfi", "-i", "color=s=64x64:d=30"]
    began = time.monotonic()
    with pytest.raises(events.Cancelled):
        util.run_ffmpeg(["ffmpeg", "-v", "error", "-y", *source, str(out)], 30.0, cancel)
    assert time.monotonic() - began < 10
    out.unlink()  # not locked any more
