"""What the render did, stored for the editor (#308)."""

import json
from pathlib import Path

import jsonschema

from vod2clips_core import cuts, editor_plan, facecam
from vod2clips_core.main import _video_key
from vod2clips_core.util import read_json, write_json

SCHEMA = json.loads(
    (Path(__file__).resolve().parents[2] / "protocol" / "v1" / "selection.schema.json").read_text("utf-8")
)
CLIP = {"start": 100.0, "end": 140.0, "title": "t", "removed": [[120.0, 125.0]]}
PIECES = [(100.0, 110.0), (112.0, 120.0), (125.0, 135.0)]
CAM = {"x": 1440, "y": 0, "w": 480, "h": 270}
SEGMENTS = [
    {"start": 0.0, "end": 14.0, "layout": "split", "params": CAM},
    {"start": 14.0, "end": 28.0, "layout": "blur", "params": {}},
]


def test_pause_cuts_leave_out_the_cuts_by_hand():
    assert editor_plan.pause_cuts(CLIP, PIECES) == [(110.0, 112.0), (135.0, 140.0)]
    assert editor_plan.pause_cuts(CLIP, [(100.0, 120.0), (125.0, 140.0)]) == []


def test_the_plan_is_what_the_render_used_in_vod_time():
    plan = editor_plan.layout_plan(SEGMENTS, PIECES, (1920, 1080))
    cam = {"x": 0.75, "y": 0.0, "w": 0.25, "h": 0.25}
    assert plan == [
        {"start": 100.0, "end": 110.0, "layout": "split", "params": cam},
        {"start": 112.0, "end": 116.0, "layout": "split", "params": cam},
        {"start": 116.0, "end": 120.0, "layout": "blur", "params": {}},
        {"start": 125.0, "end": 135.0, "layout": "blur", "params": {}},
    ]
    # Back on the clip's timeline it is the same as the rendered segments
    back = [(cuts.to_clip_time(p["start"], PIECES), p["layout"]) for p in plan]
    assert [layout for t, layout in back] == ["split" if t < 14 else "blur" for t, _ in back]


def test_parameters_without_a_height_and_with_a_game_part():
    segment = {"start": 0.0, "end": 5.0, "layout": "fullcam", "params": {"x": 960, "w": 480, "game": CAM}}
    [p] = editor_plan.layout_plan([segment], [(10.0, 15.0)], (1920, 1080))
    assert p["params"] == {"x": 0.5, "w": 0.25, "game": {"x": 0.75, "w": 0.25, "y": 0.0, "h": 0.25}}


def test_store_keeps_edits_made_during_the_render(tmp_path, monkeypatch):
    monkeypatch.setattr(facecam, "probe_size", lambda v: (1920, 1080))
    sel = tmp_path / "selection.json"
    other = {"start": 1.0, "end": 2.0, "title": "other"}
    sel.write_text(json.dumps([other, {**CLIP, "title": "edited meanwhile"}]), encoding="utf-8")
    # A section that starts at second 98 of the VOD
    pieces = [(s - 98, e - 98) for s, e in PIECES]
    editor_plan.store(sel, 2, CLIP, {"start": 0.0, "end": 28.0}, SEGMENTS, pieces, Path("v"), 98)
    first, clip = json.loads(sel.read_text(encoding="utf-8"))
    assert first == other
    assert clip["title"] == "edited meanwhile"
    assert clip["pause_cuts"] == [[110.0, 112.0], [135.0, 140.0]]
    assert [p["start"] for p in clip["layout_plan"]] == [100.0, 112.0, 116.0, 125.0]
    jsonschema.validate(clip, SCHEMA)
    # Rendered without cuts: the old ones go
    uncut = [{"start": 0.0, "end": 40.0, "layout": "blur", "params": {}}]
    whole = {"start": 2.0, "end": 42.0}
    editor_plan.store(sel, 2, {**CLIP, "removed": []}, whole, uncut, None, Path("v"), 98)
    clip = json.loads(sel.read_text(encoding="utf-8"))[1]
    assert "pause_cuts" not in clip
    assert clip["layout_plan"] == [{"start": 100.0, "end": 140.0, "layout": "blur", "params": {}}]


def test_the_plan_does_not_change_the_render():
    planned = {**CLIP, "pause_cuts": [[110.0, 112.0]], "layout_plan": [{"start": 100.0}]}
    assert _video_key(planned, {}) == _video_key(CLIP, {})


def test_planned_cuts_do_not_undo_edits_saved_meanwhile(tmp_path):
    f = tmp_path / "selection.json"
    read = [{"start": 0.0, "end": 9.0, "title": t} for t in ("a", "b", "c")]
    planned = [{**c, "cut_seconds": 7.0, "pause_cuts": [(1.0, 3.0)]} for c in read]
    # The app: a new title for the first clip, another end for the second
    saved = [{**read[0], "title": "new"}, {**read[1], "end": 8.0, "cut_seconds": None}, read[2]]
    write_json(f, saved)
    editor_plan.store_cuts(f, planned)
    first, second, third = read_json(f)
    assert (first["title"], first["cut_seconds"], first["pause_cuts"]) == ("new", 7.0, [[1.0, 3.0]])
    assert second == saved[1]
    assert (third["cut_seconds"], third["pause_cuts"]) == (7.0, [[1.0, 3.0]])
