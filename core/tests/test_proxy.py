"""The editor's proxy made after rendering (#299)."""

import json
import shutil
import subprocess
from pathlib import Path

import pytest

from vod2clips_core import events, proxy, twitch

MAKE = proxy.make  # conftest replaces proxy.make for the pipeline tests


@pytest.fixture
def ffmpeg_runs(monkeypatch) -> list[list[str]]:
    runs: list[list[str]] = []

    def run(cmd, duration, on_pct):
        runs.append(cmd)
        Path(cmd[-1]).write_bytes(b"proxy")

    monkeypatch.setattr(proxy, "ffmpeg", lambda: "ffmpeg")
    monkeypatch.setattr(proxy, "run_ffmpeg", run)
    return runs


def test_the_range_matches_what_the_editor_asks_for():
    assert proxy.covered(95.4, 120.2) == (65, 151)
    assert proxy.covered(10.0, 30.0) == (0, 60), "never before the VOD's start"


def test_made_from_the_local_video(tmp_path, ffmpeg_runs, monkeypatch):
    video = tmp_path / "vod.mp4"
    video.write_bytes(b"video")
    monkeypatch.setattr(twitch, "download_section", pytest.fail)
    old = tmp_path / "proxy" / "01_0_40.mp4"
    old.parent.mkdir()
    old.write_bytes(b"old times")
    other = tmp_path / "proxy" / "02_0_40.mp4"
    other.write_bytes(b"other clip")

    out = MAKE("123", tmp_path, 1, {"start": 40.5, "end": 60.0}, video, {"download_threads": 4})

    assert out == tmp_path / "proxy" / "01_10_90.mp4" and out.read_bytes() == b"proxy"
    (cmd,) = ffmpeg_runs
    assert cmd[cmd.index("-i") + 1] == str(video)
    assert cmd[cmd.index("-ss") + 1] == "10.000" and cmd[cmd.index("-t") + 1] == "80.000"
    assert cmd[cmd.index("-g") + 1] == str(proxy.KEYFRAME_EVERY)
    assert not old.exists(), "older times of the clip go"
    assert other.exists()
    # Made once: a second render keeps it
    assert MAKE("123", tmp_path, 1, {"start": 40.5, "end": 60.0}, video, {}) == out
    assert len(ffmpeg_runs) == 1


def test_made_from_a_480p_section_without_the_video(tmp_path, ffmpeg_runs, monkeypatch):
    sections = []

    def download_section(vid, out, start, end, quality, threads):
        sections.append((vid, start, end, quality, threads))
        out.write_bytes(b"section")

    monkeypatch.setattr(twitch, "download_section", download_section)
    out = MAKE("123", tmp_path, 3, {"start": 100.0, "end": 120.0}, None, {"download_threads": 4})
    assert sections == [("123", 70, 150, proxy.SECTION_QUALITY, 4)]
    (cmd,) = ffmpeg_runs
    assert cmd[cmd.index("-ss") + 1] == "0.000"
    assert out == tmp_path / "proxy" / "03_70_150.mp4"
    assert not (tmp_path / "sections" / "proxy_03").exists(), "the section goes"


def test_a_failure_leaves_nothing_and_does_not_stop_the_run(tmp_path, monkeypatch):
    def broken(cmd, duration, on_pct):
        Path(cmd[-1]).write_bytes(b"half")
        raise RuntimeError("ffmpeg failed")

    monkeypatch.setattr(proxy, "ffmpeg", lambda: "ffmpeg")
    monkeypatch.setattr(proxy, "run_ffmpeg", broken)
    video = tmp_path / "vod.mp4"
    video.write_bytes(b"video")
    assert MAKE("123", tmp_path, 1, {"start": 40.0, "end": 60.0}, video, {}) is None
    assert list((tmp_path / "proxy").iterdir()) == []


def test_cancel_is_not_swallowed(tmp_path, monkeypatch):
    def cancelled(*a):
        raise events.Cancelled

    monkeypatch.setattr(twitch, "download_section", cancelled)
    with pytest.raises(events.Cancelled):
        MAKE("123", tmp_path, 1, {"start": 40.0, "end": 60.0}, None, {"download_threads": 4})


def test_an_editor_open_at_the_same_time_is_not_disturbed(tmp_path, ffmpeg_runs, monkeypatch):
    """Clips count as finished before their previews are made (#369), so the app may make one too."""
    video = tmp_path / "vod.mp4"
    video.write_bytes(b"video")
    folder = tmp_path / "proxy"
    folder.mkdir()
    in_progress = folder / "01_10_90.part.mp4"
    in_progress.write_bytes(b"the app's")
    shown = folder / "01_0_95.mp4"
    shown.write_bytes(b"open in the editor")
    unlink = Path.unlink

    def locked(path, missing_ok=False):
        if path == shown:
            raise PermissionError("in use")
        unlink(path, missing_ok=missing_ok)

    monkeypatch.setattr(Path, "unlink", locked)
    out = MAKE("123", tmp_path, 1, {"start": 40.0, "end": 60.0}, video, {})
    assert out is not None and out.read_bytes() == b"proxy"
    assert in_progress.read_bytes() == b"the app's"


@pytest.mark.skipif(not (shutil.which("ffmpeg") and shutil.which("ffprobe")), reason="needs ffmpeg")
@pytest.mark.parametrize(("late", "sound"), [(1, True), (0, False)])
def test_the_proxy_starts_at_zero_even_if_the_picture_of_its_source_starts_late(tmp_path, late, sound):
    """Twitch sections start at a keyframe, their sound earlier: the preview was 0.9 s off."""
    section, out = tmp_path / "section.mp4", tmp_path / "proxy.mp4"
    picture = ["-itsoffset", str(late), "-f", "lavfi", "-i", f"testsrc=s=320x180:r=30:d={4 - late}"]
    tone = ["-f", "lavfi", "-i", "sine=d=4"] if sound else []
    subprocess.run(["ffmpeg", "-v", "error", *picture, *tone, str(section)], check=True)
    subprocess.run(["ffmpeg", *proxy.ffmpeg_args(section, 0.0, 4.0, out)], check=True)
    probe = ["ffprobe", "-v", "error", "-show_entries", "stream=start_time,duration", "-of", "json", str(out)]
    streams = json.loads(subprocess.run(probe, check=True, capture_output=True).stdout)["streams"]
    assert len(streams) == 1 + sound
    for s in streams:
        assert float(s["start_time"]) == 0
        assert float(s["duration"]) == pytest.approx(4.0, abs=0.05)
