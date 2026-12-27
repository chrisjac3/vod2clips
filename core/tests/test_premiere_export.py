import xml.etree.ElementTree as ET
from pathlib import Path

import pytest
from PIL import Image

from vod2clips_core import premiere_export, render


def _data(tmp_path: Path, **over) -> dict:
    data = {
        "name": "01_clutch",
        "fps": 30,
        "video": tmp_path / "video.mp4",
        "video_duration": 12.0,
        "clip_duration": 9.5,
        "pieces": None,
        "music": {"file": tmp_path / "musik.wav", "duration": 9.5, "name": "Hype.wav"},
        "sfx": [
            {"file": tmp_path / "sfx_01.wav", "at": 1.0, "duration": 2.0, "name": "boom.wav"},
            {"file": tmp_path / "sfx_02.wav", "at": 2.0, "duration": 0.5, "name": "ding.wav"},
            {"file": tmp_path / "sfx_03.wav", "at": 4.0, "duration": 0.5, "name": "ding.wav"},
        ],
        "hook": [],
        "subs": [
            {"start": 0.0, "end": 1.25, "text": "OKAY OKAY"},
            {"start": 1.25, "end": 2.5, "text": "DREI HP"},
        ],
    }
    return {**data, **over}


def _items(track: ET.Element) -> list[tuple[int, int, int, int]]:
    return [
        tuple(int(c.findtext(k)) for k in ("start", "end", "in", "out")) for c in track.findall("clipitem")
    ]


def test_timeline_has_the_pieces_their_sound_music_and_effects(tmp_path):
    data = _data(tmp_path, pieces=[[0.0, 4.5], [7.0, 12.0]])
    seq = premiere_export.timeline(data, [])[0]
    assert seq.findtext("name") == "01_clutch"
    assert seq.findtext("duration") == str(round(9.5 * 30))
    assert seq.findtext("rate/timebase") == "30" and seq.findtext("rate/ntsc") == "FALSE"

    video = seq.findall("media/video/track")
    assert len(video) == 1
    assert _items(video[0]) == [(0, 135, 0, 135), (135, 285, 210, 360)], "pieces back to back"
    audio = seq.findall("media/audio/track")
    assert _items(audio[0]) == _items(video[0]), "the video's own sound follows its pieces"
    assert _items(audio[1]) == [(0, 285, 0, 285)], "music"
    # Overlapping effects go to their own track
    assert [_items(t) for t in audio[2:]] == [[(30, 90, 0, 60), (120, 135, 0, 15)], [(60, 75, 0, 15)]]


@pytest.mark.parametrize("fps", [29.97, 30, 60])
def test_pieces_leave_no_gap_and_never_overlap(tmp_path, fps):
    # Whole hundredths of a second, as the cuts are stored: they rarely fall on a frame
    pieces = [[round(k * 1.37, 2), round(k * 1.37 + 0.61 + k * 0.01, 2)] for k in range(20)]
    data = _data(tmp_path, fps=fps, pieces=pieces, video_duration=pieces[-1][1])
    seq = premiere_export.timeline(data, [])[0]
    items = _items(seq.find("media/video/track"))
    assert [a[1] for a in items[:-1]] == [b[0] for b in items[1:]]
    assert all(end - start == out - first for start, end, first, out in items)
    assert items[-1][1] == int(seq.findtext("duration"))
    assert items[-1][3] <= round(pieces[-1][1] * fps), "nothing from after the file's end"


def test_every_file_is_described_once_then_referenced(tmp_path):
    root = premiere_export.timeline(_data(tmp_path, pieces=[[0.0, 4.5], [7.0, 12.0]]), [])
    files = root.findall(".//file")
    described = [f for f in files if f.find("pathurl") is not None]
    assert len({f.get("id") for f in files}) == len(described) == 5  # video, music, three effects
    video = next(f for f in described if f.findtext("name") == "video.mp4")
    assert video.findtext("pathurl") == premiere_export.path_url(tmp_path / "video.mp4")
    assert video.findtext("media/video/samplecharacteristics/width") == "1080"
    assert sum(f.get("id") == video.get("id") for f in files) == 4, "two pieces, picture and sound"


def test_ntsc_rates_and_file_urls(tmp_path):
    assert premiere_export._rate(29.97) == (30, True)
    assert premiere_export._rate(60) == (60, False)
    video = tmp_path / "My Clips" / "video.mp4"
    url = premiere_export.path_url(video)
    # /Users/... on macOS, /C:/Users/... on Windows: always one slash after the host
    posix = video.resolve().as_posix()
    assert url == "file://localhost/" + posix.lstrip("/").replace(" ", "%20")
    assert url.endswith("/My%20Clips/video.mp4") and "//" not in url.removeprefix("file://")


def test_subtitles_as_srt():
    srt = premiere_export.srt(
        [{"start": 0.0, "end": 1.25, "text": "A"}, {"start": 61.5, "end": 3725.04, "text": "B"}]
    )
    assert srt == "1\n00:00:00,000 --> 00:00:01,250\nA\n\n2\n00:01:01,500 --> 01:02:05,040\nB\n"


def test_hook_pictures_sit_where_the_overlay_does(cfg, tmp_paths, tmp_path, monkeypatch):
    def title(text, cfg, path):
        Image.new("RGBA", (300, 100), (255, 255, 255, 255)).save(path)
        return True

    monkeypatch.setattr(render, "make_title_png", title)
    cfg = {**cfg, "title_overlay": {"enabled": True, "position": "above", "gap": 14}}
    segments = [
        {"start": 0.0, "end": 4.0, "layout": "blur"},
        {"start": 4.0, "end": 9.5, "layout": "blur"},
        {"start": 9.5, "end": 12.0, "layout": "crop"},
    ]
    items = premiere_export.hook_pictures({"hook": "Nobody saw it"}, segments, cfg, tmp_path)
    assert [(i["start"], i["end"]) for i in items] == [(0.0, 4.0), (4.0, 9.5), (9.5, 12.0)]
    assert not (tmp_path / "hook_title.png").exists()
    for item, seg in zip(items, segments, strict=True):
        frame = Image.open(item["file"])
        assert frame.size == (render.W, render.H)
        top = render.seam_y(seg["layout"], cfg) - 14 - 100
        assert frame.getpixel((540, top))[3] == 255 and frame.getpixel((540, top - 1))[3] == 0
        assert frame.getpixel((389, top + 50))[3] == 0 and frame.getpixel((390, top + 50))[3] == 255
    assert len({i["file"] for i in items}) == len({render.seam_y(s["layout"], cfg) for s in segments})


def test_a_hook_moved_by_hand_has_one_picture_at_its_height(cfg, tmp_paths, tmp_path, monkeypatch):
    """#225: the same height in every layout, centred on ``hook_y``."""

    def title(text, cfg, path):
        Image.new("RGBA", (300, 100), (255, 255, 255, 255)).save(path)
        return True

    monkeypatch.setattr(render, "make_title_png", title)
    segments = [{"start": 0.0, "end": 4.0, "layout": "split"}, {"start": 4.0, "end": 8.0, "layout": "blur"}]
    items = premiere_export.hook_pictures({"hook": "X", "hook_y": 400}, segments, cfg, tmp_path)
    assert len(items) == 2 and items[0]["file"] == items[1]["file"]
    frame = Image.open(items[0]["file"])
    assert frame.getpixel((540, 350))[3] == 255 and frame.getpixel((540, 349))[3] == 0


def test_no_hook_pictures_without_a_hook_or_with_the_hook_off(cfg, tmp_path):
    segments = [{"start": 0.0, "end": 4.0, "layout": "blur"}]
    assert premiere_export.hook_pictures({"hook": ""}, segments, cfg, tmp_path) == []
    off = {**cfg, "title_overlay": {"enabled": False}}
    assert premiere_export.hook_pictures({"hook": "X"}, segments, off, tmp_path) == []


def test_write_puts_the_timeline_and_subtitles_into_the_package(cfg, tmp_path):
    hook = tmp_path / "hook_01.png"
    out = premiere_export.write(tmp_path, _data(tmp_path), {"hook": ""}, [], cfg)
    text = out.read_text(encoding="utf-8")
    assert text.startswith('<?xml version="1.0" encoding="UTF-8"?>\n<!DOCTYPE xmeml>\n<xmeml version="4">')
    ET.fromstring(text.split("\n", 2)[2])
    assert (tmp_path / "untertitel.srt").read_text(encoding="utf-8").startswith("1\n00:00:00,000 --> ")
    assert not hook.exists()
    still = premiere_export.timeline(_data(tmp_path), [{"start": 0.0, "end": 9.5, "file": hook}])
    track = still.findall("sequence/media/video/track")[1]
    assert track.findtext("clipitem/stillframe") == "TRUE"
    assert _items(track) == [(0, 285, 0, 285)]
