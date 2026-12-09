import time

import pytest

from vod2clips_core import twitch

NOW = 1_800_000_000


@pytest.mark.parametrize(
    ("info", "finished"),
    [
        ({"is_live": True, "timestamp": NOW - 86_400, "duration": 3600}, False),
        ({"timestamp": NOW - 3600, "duration": 3000}, False),  # ended 10 min ago, inside the grace time
        ({"timestamp": NOW - 7200, "duration": 3600}, True),  # ended an hour ago
        ({"timestamp": NOW - 3600}, True),  # no duration: cannot tell, treat as finished
        ({"duration": 3600}, True),
        ({"timestamp": 0, "duration": 0}, True),
        ({}, True),
    ],
)
def test_is_finished(monkeypatch, info, finished):
    monkeypatch.setattr(time, "time", lambda: NOW)
    assert twitch.is_finished(info) is finished


def test_dir_size_counts_files_and_skips_vanished_ones(tmp_path, monkeypatch):
    (tmp_path / "a").write_bytes(b"x" * 10)
    (tmp_path / "sub").mkdir()
    (tmp_path / "sub" / "b").write_bytes(b"x" * 5)
    assert twitch._dir_size(tmp_path) == 15

    real = twitch.os.path.getsize

    def flaky(path):
        if path.endswith("b"):
            raise FileNotFoundError(path)  # deleted while walking
        return real(path)

    monkeypatch.setattr(twitch.os.path, "getsize", flaky)
    assert twitch._dir_size(tmp_path) == 10
