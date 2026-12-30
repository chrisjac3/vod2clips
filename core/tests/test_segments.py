"""Segments with a layout each from the editor (#306)."""

import json
import shutil
from pathlib import Path

import jsonschema
import pytest

from vod2clips_core import cuts, facecam, render
from vod2clips_core.main import _apply_cuts, _plan_cuts, shift

PROTOCOL = Path(__file__).resolve().parents[2] / "protocol" / "v1"
SCHEMA = json.loads((PROTOCOL / "selection.schema.json").read_text(encoding="utf-8"))
VALIDATOR = jsonschema.Draft202012Validator(SCHEMA)
CFG = {"clip_min_seconds": 15, "clip_max_seconds": 45}
CLIP = {
    "start": 100.0,
    "end": 140.0,
    "title": "t",
    "removed": [[120.0, 125.0]],
    "segments": [
        {"start": 100.0, "end": 110.0, "layout": "split"},
        {"start": 110.0, "end": 120.0, "layout": "blur"},
        {"start": 125.0, "end": 140.0, "layout": "crop"},
    ],
}


def examples(name):
    text = (PROTOCOL / "examples" / f"selection-{name}.ndjson").read_text(encoding="utf-8")
    return [json.loads(x) for x in text.splitlines() if x]


@pytest.fixture(autouse=True)
def hd(monkeypatch):
    monkeypatch.setattr(facecam, "probe_size", lambda video: (1920, 1080))


def looks(planned):
    return [(s["start"], s["end"], s["layout"]) for s in planned]


@pytest.mark.parametrize("clip", examples("valid"), ids=lambda c: c["title"])
def test_valid_examples(clip):
    jsonschema.Draft202012Validator.check_schema(SCHEMA)
    VALIDATOR.validate(clip)
    assert cuts.edited(clip) is clip


@pytest.mark.parametrize("clip", examples("invalid"), ids=lambda c: c["title"])
def test_invalid_examples(clip):
    assert not VALIDATOR.is_valid(clip)


def test_segments_that_do_not_match_the_times_are_ignored():
    assert cuts.edited(CLIP) is CLIP
    for change in (
        {"start": 101.0},
        {"end": 150.0},
        {"removed": []},
        {"removed": [[120.0, 126.0]]},
        {"segments": CLIP["segments"][::-1]},
        {"segments": []},
    ):
        got = cuts.edited({**CLIP, "cuts_decided": True, **change})
        assert "segments" not in got and "cuts_decided" not in got


def test_each_segment_keeps_its_layout_on_the_cut_timeline(cfg, tmp_path, monkeypatch):
    monkeypatch.setattr(cuts, "cut_source", lambda video, pieces, out: out)
    src, rc, _, pieces = _apply_cuts(Path("v.mp4"), CLIP, [], None, set(), tmp_path, CFG)
    assert pieces == [(100.0, 120.0), (125.0, 140.0)]
    planned = render.plan_layout(src, rc, cfg)
    assert looks(planned) == [(0.0, 10.0, "split"), (10.0, 20.0, "blur"), (20.0, 35.0, "crop")]
    graph = render.build_video_filter(planned, cfg)
    assert "concat=n=3" in graph
    # The uncut window of the Resolve package: the removed range belongs to the segment before it
    assert looks(render.plan_layout(src, CLIP, cfg)) == [
        (0.0, 10.0, "split"),
        (10.0, 25.0, "blur"),
        (25.0, 40.0, "crop"),
    ]


def test_segments_move_with_a_section():
    clip, _ = shift(CLIP, [], 98)
    assert [(s["start"], s["end"]) for s in clip["segments"]] == [(2.0, 12.0), (12.0, 22.0), (27.0, 42.0)]
    assert cuts.edited(clip) is clip


def test_segments_without_a_layout_are_planned_as_before(cfg, monkeypatch):
    asked = []

    def plan(video, start, end, *_):
        asked.append((start, end))
        return [{"start": 0.0, "end": end - start, "layout": "blur", "params": {}}]

    monkeypatch.setattr(facecam, "plan_segments", plan)
    cfg = {**cfg, "layout": "auto", "camera": {}}
    plain = {"start": 100.0, "end": 140.0}
    split = [{"start": 100.0, "end": 120.0}, {"start": 120.0, "end": 140.0}]
    want = render.plan_layout(Path("v"), plain, cfg)
    assert render.plan_layout(Path("v"), {**plain, "segments": split}, cfg) == want
    split[1]["layout"] = "crop"
    planned = render.plan_layout(Path("v"), {**plain, "segments": split}, cfg)
    assert looks(planned) == [(0.0, 20.0, "blur"), (20.0, 40.0, "crop")]
    assert asked == [(100.0, 140.0), (100.0, 140.0), (100.0, 120.0)]


def test_decided_cuts_are_taken_as_they_are():
    cfg = {**CFG, "cuts": {"enabled": True}}
    words = [{"start": 100.0, "end": 101.0, "word": "x"}, {"start": 118.0, "end": 119.0, "word": "y"}]
    assert _plan_cuts(CLIP, words, None, set(), {**cfg, "clip_min_seconds": 1}) != [
        (100.0, 120.0),
        (125.0, 140.0),
    ]
    decided = {**CLIP, "cuts_decided": True}
    assert _plan_cuts(decided, words, None, set(), cfg) == [(100.0, 120.0), (125.0, 140.0)]


@pytest.mark.parametrize("enabled", [False, True])
def test_a_combined_clip_is_its_parts_without_the_time_between(enabled, tmp_path, monkeypatch):
    """Several clips as one (#555): longer than clip_max_seconds, and mostly left out."""
    monkeypatch.setattr(cuts, "cut_source", lambda video, pieces, out: out)
    cfg = {**CFG, "cuts": {"enabled": enabled}}
    clip = next(c for c in examples("valid") if c["title"] == "combined")
    clip = {**clip, "sfx_paths": [{"file": "a", "at": 5.0}, {"file": "b", "at": 300.0}]}
    words = [{"start": float(t), "end": t + 0.9, "word": str(t)} for t in range(90, 430)]
    moved, near = shift(clip, words, 98)  # from a downloaded section, as without a local VOD
    _, rc, rwords, pieces = _apply_cuts(Path("v.mp4"), moved, near, None, set(), tmp_path, cfg)
    assert pieces == [(2.0, 32.0), (292.0, 322.0)]
    assert (rc["start"], rc["end"]) == (0.0, 60.0)
    assert [w["word"] for w in rwords] == [str(t) for t in (*range(100, 130), *range(390, 420))]
    assert [(x["file"], x["at"]) for x in rc["sfx_paths"]] == [("a", 5.0), ("b", 40.0)]
    assert [(s["start"], s["end"]) for s in rc["segments"]] == [(0.0, 30.0), (30.0, 60.0)]


def test_crops_become_even_pixels_of_the_source(cfg):
    crop = {
        "facecam": {"x": 0.75, "y": 0, "w": 0.25, "h": 0.25},
        "game": {"x": 0.9, "y": 0.1, "w": 0.3333, "h": 0.5},
    }
    seg = {"start": 0.0, "end": 9.0, "layout": "split", "crop": crop}
    [planned] = render.plan_layout(Path("v"), {"start": 0.0, "end": 9.0, "segments": [seg]}, cfg)
    assert planned["params"] == {
        **{"x": 1440, "y": 0, "w": 480, "h": 270},
        "game": {"x": 1280, "y": 108, "w": 640, "h": 540},
    }
    graph = render._chain("split", planned["params"], cfg, "0:v", "base", 0)
    assert "crop=480:270:1440:0,scale=1080:620" in graph
    assert "crop=640:540:1280:108,scale=1080:1300:force_original_aspect_ratio=increase" in graph
    [full] = render.plan_layout(
        Path("v"), {"start": 0.0, "end": 9.0, "segments": [{**seg, "layout": "fullcam", "crop": None}]}, cfg
    )
    assert full["params"] == {"x": 656, "w": 608}


@pytest.mark.skipif(shutil.which("ffmpeg") is None, reason="ffmpeg not on PATH")
def test_three_layouts_render_through_ffmpeg(cfg, tmp_path, tmp_paths, monkeypatch):
    from vod2clips_core.util import ffmpeg, run

    video, out = tmp_path / "v.mp4", tmp_path / "out.mp4"
    lavfi = ["-f", "lavfi", "-i"]
    run(
        [ffmpeg(), "-v", "error", *lavfi, "testsrc2=s=640x360:r=10:d=4", *lavfi, "sine=d=4"]
        + ["-shortest", "-c:v", "libx264", "-c:a", "aac", video]
    )
    monkeypatch.setattr(facecam, "probe_size", lambda _: (640, 360))
    whole = {"x": 0, "y": 0, "w": 0.5, "h": 0.5}
    clip = {
        "start": 0.0,
        "end": 4.0,
        "segments": [
            {"start": 0.0, "end": 1.0, "layout": "split", "crop": {"facecam": whole, "game": whole}},
            {"start": 1.0, "end": 2.0, "layout": "blur"},
            {"start": 2.0, "end": 3.0, "layout": "fullcam", "crop": {"facecam": whole}},
            {"start": 3.0, "end": 4.0, "layout": "crop", "crop": {"game": whole}},
        ],
    }
    cfg = {**cfg, "encoder": "libx264", "endcard": "", "overlay": {"enabled": False}}
    planned = render.render_clip(video, clip, [], out, tmp_path / "work", cfg)
    assert [s["layout"] for s in planned] == ["split", "blur", "fullcam", "crop"]
    assert out.stat().st_size > 0
