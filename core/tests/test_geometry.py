"""The geometry shared with the editor's monitor (#307)."""

import importlib.util
import json
from pathlib import Path

import pytest

from vod2clips_core import geometry, render

SCRIPT = Path(__file__).resolve().parents[1] / "scripts" / "layout_cases.py"

# The filter graphs as they were before the shared geometry: unedited clips render the same.
GRAPHS = [
    (
        "split",
        {"x": 12, "y": 640, "w": 500, "h": 288},
        "[0:v]split=2[a0][b0];"
        "[a0]crop=500:288:12:640,scale=1080:620:force_original_aspect_ratio=increase,crop=1080:620[cam0];"
        "[b0]scale=-2:1300,crop=1080:1300[game0];"
        "[cam0][game0]vstack,setsar=1[base]",
    ),
    (
        "split",
        {},
        "[0:v]split=2[a0][b0];"
        "[a0]crop=480:270:1440:0,scale=1080:620:force_original_aspect_ratio=increase,crop=1080:620[cam0];"
        "[b0]scale=-2:1300,crop=1080:1300[game0];"
        "[cam0][game0]vstack,setsar=1[base]",
    ),
    (
        "blur",
        {},
        "[0:v]split=2[bg0][fg0];"
        "[bg0]scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920,gblur=sigma=30,eq=brightness=-0.1[bgb0];"
        "[fg0]scale=1350:-2,crop='min(iw,1080)':ih[fgs0];"
        "[bgb0][fgs0]overlay=(W-w)/2:(H-h)/2,setsar=1[base]",
    ),
    ("crop", {}, "[0:v]scale=-2:1920,crop=1080:1920:'min(max(iw*0.5-1080/2,0),iw-1080)':0,setsar=1[base]"),
    ("fullcam", {"x": 700, "w": 608}, "[0:v]crop=608:ih:700:0,scale=1080:1920,setsar=1[base]"),
]


@pytest.mark.parametrize(("layout", "params", "graph"), GRAPHS)
def test_filter_graphs_stay_the_same(cfg, layout, params, graph):
    assert render._chain(layout, params, cfg, "0:v", "base", 0) == graph


def test_shared_cases_are_up_to_date():
    spec = importlib.util.spec_from_file_location("layout_cases", SCRIPT)
    script = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(script)
    cases = script.build()
    assert json.loads(script.FILE.read_text(encoding="utf-8")) == cases
    assert {c["layout"] for c in cases} == {"split", "blur", "crop", "fullcam"}


def test_defaults_match_the_app():
    assert geometry.split_cam_height({}) == render.seam_y("split", {}) == 620
    assert geometry.layout_ops("blur", {}, {})[1].zoomed == 1350
