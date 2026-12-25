import csv

import pytest

from vod2clips_core import assets, highlights


def words(*items):
    return [{"start": s, "end": e, "word": w} for s, e, w in items]


WORDS = words((100.0, 100.4, "Hallo"), (101.2, 101.6, "Leute"), (129.5, 130.1, "Ende"), (300.0, 300.5, "x"))


@pytest.mark.parametrize(
    ("value", "expected"),
    [(12, 12.0), (1.5, 1.5), ("0:01:05", 65.0), ("01:00:00.5", 3600.5), (" 0:00:10 ", 10.0)],
)
def test_parse_ts(value, expected):
    assert highlights.parse_ts(value) == expected


def test_parse_ts_rejects_garbage():
    with pytest.raises(ValueError):
        highlights.parse_ts("1:2")


def test_normalize_snaps_to_word_bounds_and_validates_assets(cfg, tmp_paths):
    (tmp_paths.music / "chill.mp3").write_bytes(b"x")
    (tmp_paths.sfx / "boom.wav").write_bytes(b"x")
    raw = [
        {
            "start": "0:01:40.5",
            "end": "0:02:10",
            "title": "t",
            "overlay": "HOOK",
            "caption": "c",
            "reason": "r",
            "music": "chill.mp3",
            "sfx": [{"time": "0:01:50", "file": "boom.wav"}, {"time": "0:01:55", "file": "missing.wav"}],
        },
        {"start": "0:01:45", "end": "0:02:00", "title": "overlapping"},
        {"start": "0:10:00", "end": "0:10:30", "title": "outside spans"},
        {"start": "bad", "end": "0:00:10"},
    ]
    clips = highlights.normalize(raw, cfg, WORDS, duration=3600, spans=[(0, 400)])
    assert len(clips) == 1
    c = clips[0]
    assert c["start"] == pytest.approx(100.0 - 0.25)  # snapped to the word start, minus lead-in
    assert c["end"] == pytest.approx(130.1 + 0.5)  # snapped to the word end, plus tail
    assert c["music"] == "chill.mp3" and c["music_path"].endswith("chill.mp3")
    assert [s["file"] for s in c["sfx_paths"]] == ["boom.wav"]
    assert c["sfx_paths"][0]["at"] == pytest.approx(110.0 - c["start"])


def test_resolve_assets_follows_the_names_from_the_review(tmp_paths, monkeypatch):
    monkeypatch.setattr(assets, "playable", lambda file: True)
    (tmp_paths.music / "chill.mp3").write_bytes(b"x")
    (tmp_paths.sfx / "boom.wav").write_bytes(b"x")
    clip = {
        "music": "chill.mp3",
        "music_path": "",
        "sfx_paths": [{"file": "boom.wav", "at": 1.5}, {"file": "gone.wav", "at": 2}],
    }
    highlights.resolve_assets(clip)
    assert clip["music_path"] == str(tmp_paths.music / "chill.mp3")
    assert clip["sfx_paths"] == [{"file": "boom.wav", "at": 1.5, "path": str(tmp_paths.sfx / "boom.wav")}]
    clip["music"] = "removed.mp3"
    highlights.resolve_assets(clip)
    assert clip["music"] == "" and clip["music_path"] == ""


def test_unreadable_audio_is_replaced_or_dropped(cfg, tmp_paths, monkeypatch):
    """One damaged MP3 aborted the whole VOD."""
    monkeypatch.setattr(assets, "playable", lambda file: "bad" not in file.name)
    for name in ("a_bad.mp3", "b_bad.mp3", "c_good.mp3"):
        (tmp_paths.music / name).write_bytes(b"x" * 1_000_001)
    (tmp_paths.sfx / "bad.wav").write_bytes(b"x")
    for start in (0, 0.01, 0.02):  # whichever track is first in line
        clip = {"start": start, "music": "a_bad.mp3", "sfx_paths": [{"file": "bad.wav", "at": 1}]}
        highlights.resolve_assets(clip)
        assert clip["music"] == "" and clip["music_path"] == "" and clip["sfx_paths"] == []
        highlights.ensure_music(clip, cfg)
        assert clip["music"] == "c_good.mp3"
    (tmp_paths.music / "c_good.mp3").unlink()
    clip = {"start": 0, "music": "", "music_path": ""}
    highlights.ensure_music(clip, cfg)
    assert clip["music_path"] == ""


def test_no_music_stays_without_music_even_with_music_always(cfg, tmp_paths, monkeypatch):
    """The app's "No music" (#223) beats audio.music_always."""
    monkeypatch.setattr(assets, "playable", lambda file: True)
    (tmp_paths.music / "long.mp3").write_bytes(b"x" * 1_000_001)
    cfg = dict(cfg, audio={**cfg.get("audio", {}), "music": True, "music_always": True})
    clip = {"start": 0, "music": "long.mp3", "no_music": True, "sfx_paths": []}
    highlights.resolve_assets(clip)
    highlights.ensure_music(clip, cfg)
    assert clip["music"] == "" and clip["music_path"] == ""
    clip = {"start": 0, "music": "", "music_path": ""}
    highlights.ensure_music(clip, cfg)
    assert clip["music"] == "long.mp3"


def test_normalize_enforces_min_and_max_length(cfg, tmp_paths):
    raw = [{"start": 10, "end": 12}, {"start": 1000, "end": 1200}]
    clips = highlights.normalize(raw, cfg, [], duration=3600, spans=[(0, 3600)])
    lengths = [round(c["end"] - c["start"], 2) for c in clips]
    assert lengths == [cfg["clip_min_seconds"], cfg["clip_max_seconds"]]


def test_normalize_drops_malformed_entries_and_keeps_the_rest(cfg, tmp_paths):
    raw = [
        "a note",
        {"start": None, "end": 50},
        {"start": 100, "end": 130, "title": None, "caption": None, "reason": None, "sfx": {"time": 1}},
    ]
    (clip,) = highlights.normalize(raw, cfg, [], duration=3600, spans=[(0, 3600)])
    assert (clip["title"], clip["caption"], clip["reason"], clip["sfx_paths"]) == ("clip", "", "", [])


def test_fallback_takes_strongest_peaks_without_overlap(cfg):
    cands = [{"peak": 500, "score": 1.0}, {"peak": 510, "score": 3.0}, {"peak": 2000, "score": 2.0}]
    out = highlights.fallback(cands, cfg, duration=3600, count=3)
    assert [c["title"] for c in out] == ["peak_00:08:30", "peak_00:33:20"]
    for c in out:
        assert c["end"] - c["start"] == 40


def test_build_input_fills_template_and_lists_assets(cfg, tmp_paths):
    (tmp_paths.music / "a.mp3").write_bytes(b"x")
    segs = [{"start": 5.0, "end": 6.0, "text": "hallo", "words": []}]
    text = highlights.build_input(cfg, segs, ["00:01:00  chat=2.0x"], [], full=True)
    assert text.startswith("Kanal examplechannel: 10 bis 20 Clips, 15-45 s, max 3 Effekte.")
    assert "a.mp3" in text and "[00:00:05] hallo" in text and "chat=2.0x" in text


def test_record_usage_appends_csv_in_logs(tmp_paths):
    env = {
        "usage": {"input_tokens": 2, "cache_creation_input_tokens": 100, "output_tokens": 7},
        "total_cost_usd": 0.5,
        "duration_ms": 1500,
    }
    highlights.record_usage(env, "123", "sonnet")
    with open(tmp_paths.logs / "claude_usage.csv", encoding="utf-8") as f:
        rows = list(csv.DictReader(f, delimiter=";"))
    assert rows[0]["vod"] == "123" and rows[0]["cache_write"] == "100" and rows[0]["dauer_s"] == "1.5"
