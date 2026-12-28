import json
import shutil
from collections import namedtuple

import pytest

from vod2clips_core import paths, space

Usage = namedtuple("Usage", "total used free")


@pytest.fixture
def free(monkeypatch):
    def set_free(gb: float) -> None:
        monkeypatch.setattr(shutil, "disk_usage", lambda _: Usage(0, 0, gb * space.GB))

    return set_free


def test_folders_on_one_drive_share_its_space(tmp_path, free):
    needs = [(tmp_path / "data", 2 * space.GB), (tmp_path / "not" / "yet", 1 * space.GB)]
    free(3.6)
    space.check(needs)
    free(3.4)
    with pytest.raises(
        RuntimeError, match=r"^not enough disk space on .+ - 3.4 GB free, about 3.5 GB needed$"
    ):
        space.check(needs)


def test_the_full_vod_needs_far_more_than_its_audio(tmp_path, cfg):
    cfg = {**cfg, "quality": "1080p60"}
    hours = 4 * 3600
    full = space.for_vod(hours, cfg, tmp_path, audio_only=False, download=True)
    audio = space.for_vod(hours, cfg, tmp_path, audio_only=True, download=True)
    assert 25 * space.GB < full < 40 * space.GB
    assert 0.5 * space.GB < audio < 2 * space.GB
    assert space.for_vod(hours, cfg, tmp_path, audio_only=True, download=False) == 0
    (tmp_path / "vod.mp4").touch()
    (tmp_path / "audio.wav").touch()
    assert space.for_vod(hours, cfg, tmp_path, audio_only=False, download=True) == 0
    assert space.video_rate("720p60") < space.video_rate("source") == space.video_rate("1080p60")


def test_length_comes_from_the_chat_log(tmp_path):
    chat = tmp_path / "chat.json"
    assert space.vod_seconds(chat) == 0
    chat.write_text(json.dumps({"video": {"length": 90.5}}), encoding="utf-8")
    assert space.vod_seconds(chat) == 90.5


def test_a_run_stops_before_the_download(tmp_path, cfg, free, monkeypatch):
    from vod2clips_core import main, twitch

    base = {k: tmp_path / k for k in ("data", "output", "logs", "assets", "models", "prompt")}
    monkeypatch.setattr(paths, "current", lambda: namedtuple("P", base)(**base))
    monkeypatch.setattr(twitch, "download_chat", lambda *_: None)
    monkeypatch.setattr(twitch, "download_video", lambda *_: pytest.fail("downloaded"))
    free(0.1)
    with pytest.raises(RuntimeError, match="not enough disk space"):
        main.process_vod("1", cfg)
