import subprocess
import time
from pathlib import Path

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


def _fake_ytdlp(monkeypatch, entries, live_info):
    import json
    import subprocess

    calls = []

    def fake_run(cmd, *a, **kw):
        calls.append(cmd)
        out = json.dumps(live_info if "--dump-json" in cmd else {"entries": entries})
        return subprocess.CompletedProcess(cmd, 0, stdout=out, stderr="")

    monkeypatch.setattr(twitch, "run", fake_run)
    return calls


def test_list_vod_details_marks_only_the_newest_live(monkeypatch):
    calls = _fake_ytdlp(
        monkeypatch,
        [
            {"id": "v2", "title": "Today", "timestamp": NOW, "duration": 120},
            {"id": "clip-xyz", "title": "not a VOD"},
            {"id": "v1", "title": "Yesterday", "timestamp": NOW - 86_400, "duration": 3600.5},
            {"id": "3"},
        ],
        {"is_live": True},
    )
    vods = twitch.list_vod_details("examplechannel", 10)
    assert vods == [
        {"id": "2", "title": "Today", "created_at": NOW * 1000, "duration_s": 120, "live": True},
        {
            "id": "1",
            "title": "Yesterday",
            "created_at": (NOW - 86_400) * 1000,
            "duration_s": 3600,
            "live": False,
        },
        {"id": "3", "title": "", "created_at": None, "duration_s": None, "live": False},
    ]
    assert "filter=archives" in calls[0][-1]
    assert calls[0][calls[0].index("--playlist-end") + 1] == "10"
    assert calls[1][-1] == "https://www.twitch.tv/videos/2"


def test_list_command_prints_json(monkeypatch, capsys):
    import json

    from vod2clips_core.__main__ import main

    _fake_ytdlp(monkeypatch, [{"id": "v5", "title": "Ä", "timestamp": NOW, "duration": 60}], {})
    assert main(["list", "--channel", "examplechannel", "--limit", "3"]) == 0
    assert json.loads(capsys.readouterr().out) == [
        {"id": "5", "title": "Ä", "created_at": NOW * 1000, "duration_s": 60, "live": False}
    ]


def test_list_command_reports_errors_on_stderr(monkeypatch, capsys):
    from vod2clips_core.__main__ import main

    def broken(*a, **kw):
        raise RuntimeError("ERROR: channel does not exist")

    monkeypatch.setattr(twitch, "run", broken)
    assert main(["list", "--channel", "nobody"]) == 2
    captured = capsys.readouterr()
    assert captured.out == ""
    assert "nobody" in captured.err and "does not exist" in captured.err


def test_stream_start_comes_from_the_archive_thumbnail(monkeypatch):
    thumb = "https://static-cdn.jtvnw.net/cf_vods/d2nvs31859zcd8/30f3738ff535638f66df_twitchdev_44926619787_1729103477//thumb/thumb0-320x180.jpg"
    _fake_ytdlp(monkeypatch, [{"id": "v7", "title": "t", "duration": 5.0, "thumbnail": thumb}], {})
    assert twitch.list_vod_details("twitchdev", 1)[0]["created_at"] == 1_729_103_477_000
    assert twitch._started_from_thumbnail("https://example.com/x.jpg") is None
    assert twitch._started_from_thumbnail(None) is None


def test_list_command_output_is_ascii_for_any_console(monkeypatch, capsys):
    import json

    from vod2clips_core.__main__ import main

    title = "Advent \U0001f384 stream"
    _fake_ytdlp(monkeypatch, [{"id": "v5", "title": title, "timestamp": NOW, "duration": 60}], {})
    assert main(["list", "--channel", "examplechannel", "--limit", "3"]) == 0
    out = capsys.readouterr().out
    out.encode("cp1252")  # a Windows console without UTF-8 can print it
    assert json.loads(out)[0]["title"] == title


def test_list_clips_reads_slug_title_views_and_period(monkeypatch):
    calls = _fake_ytdlp(
        monkeypatch,
        [
            {
                "id": "801907874",
                "url": "https://www.twitch.tv/examplechannel/clip/FunnyClipSlug-_Ab1",
                "title": "Clip von someone ",
                "duration": 31.0,
                "timestamp": NOW,
                "view_count": 11,
                "thumbnail": "https://static-cdn.jtvnw.net/x/thumb.jpg",
            },
            {"id": "1", "url": "https://www.twitch.tv/videos/1", "title": "not a clip"},
            {"id": "2", "url": "https://www.twitch.tv/examplechannel/clip/Bare"},
        ],
        {},
    )
    clips = twitch.list_clips("examplechannel", 7, 20)
    assert clips == [
        {
            "slug": "FunnyClipSlug-_Ab1",
            "title": "Clip von someone",
            "created_at": NOW * 1000,
            "duration_s": 31.0,
            "views": 11,
            "thumbnail": "https://static-cdn.jtvnw.net/x/thumb.jpg",
        },
        {
            "slug": "Bare",
            "title": "",
            "created_at": None,
            "duration_s": None,
            "views": 0,
            "thumbnail": None,
        },
    ]
    assert calls[0][-1] == "https://www.twitch.tv/examplechannel/clips?filter=clips&range=7d"
    assert calls[0][calls[0].index("--playlist-end") + 1] == "20"


def test_clip_period_covers_the_requested_days():
    assert [twitch._clip_range(d) for d in (1, 2, 7, 8, 30, 31)] == ["24hr", "7d", "7d", "30d", "30d", "all"]


def test_clips_command_prints_json_and_reports_errors(monkeypatch, capsys):
    import json

    from vod2clips_core.__main__ import main

    url = "https://www.twitch.tv/examplechannel/clip/Slug1"
    _fake_ytdlp(monkeypatch, [{"url": url, "title": "Ä", "view_count": 3}], {})
    assert main(["clips", "--channel", "examplechannel", "--days", "30"]) == 0
    out = capsys.readouterr().out
    assert out.isascii()
    assert json.loads(out)[0] == {
        "slug": "Slug1",
        "title": "Ä",
        "created_at": None,
        "duration_s": None,
        "views": 3,
        "thumbnail": None,
    }

    def broken(*a, **kw):
        raise RuntimeError("ERROR: channel does not exist")

    monkeypatch.setattr(twitch, "run", broken)
    assert main(["clips", "--channel", "nobody"]) == 2
    assert "nobody" in capsys.readouterr().err


def test_download_clip_writes_the_file_once(monkeypatch, tmp_path):
    calls = []

    def fake_run(cmd, *a, **kw):
        calls.append(cmd)
        Path(cmd[cmd.index("-o") + 1]).write_bytes(b"video")
        return subprocess.CompletedProcess(cmd, 0, stdout="", stderr="")

    monkeypatch.setattr(twitch, "run", fake_run)
    monkeypatch.setattr(twitch, "twitch_downloader", lambda: "TwitchDownloaderCLI")
    monkeypatch.setattr(twitch, "ffmpeg", lambda: "ffmpeg")
    out = tmp_path / "clips" / "Slug1" / "clip.mp4"
    twitch.download_clip("Slug1", out)
    twitch.download_clip("Slug1", out)  # already there: no second download
    assert out.read_bytes() == b"video"
    assert len(calls) == 1
    assert calls[0][:4] == ["TwitchDownloaderCLI", "clipdownload", "--id", "Slug1"]
    assert not (out.parent / "clip.part.mp4").exists()
