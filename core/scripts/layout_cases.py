"""Writes ``protocol/v1/layout-cases.json``: what each layout draws, for the tests of
``geometry.py`` and of the editor's ``layout.ts`` (#307).

Run in ``core/`` after a change of the geometry, then format the file from the repo root:
``uv run python scripts/layout_cases.py`` and ``pnpm format``.
"""

import json
from pathlib import Path

from vod2clips_core import geometry

FILE = Path(__file__).resolve().parents[2] / "protocol" / "v1" / "layout-cases.json"

CONFIG = {
    "split_cam_height": 620,
    "blur_fg_zoom": 1.25,
    "crop_center_x": 0.5,
    "facecam": {"x": 1440, "y": 0, "w": 480, "h": 270},
}
HD = (1920, 1080)

# name, layout, params, changes to CONFIG, source size
CASES = [
    ("split with the facecam from the settings", "split", {}, {}, HD),
    ("split with a planned facecam", "split", {"x": 12, "y": 640, "w": 500, "h": 288}, {}, HD),
    ("split with a facecam taller than its box", "split", {"x": 0, "y": 100, "w": 300, "h": 400}, {}, HD),
    ("split with a high camera part", "split", {}, {"split_cam_height": 960}, HD),
    ("split of a 4:3 source", "split", {"x": 0, "y": 0, "w": 400, "h": 300}, {}, (1440, 1080)),
    ("blur", "blur", {}, {}, HD),
    ("blur without zoom", "blur", {}, {"blur_fg_zoom": 1.0}, HD),
    ("blur with a zoom that gives an odd width", "blur", {}, {"blur_fg_zoom": 1.33}, HD),
    ("blur of an upright source", "blur", {}, {}, (1080, 1920)),
    ("crop in the middle", "crop", {}, {}, HD),
    ("crop off the middle", "crop", {}, {"crop_center_x": 0.7}, HD),
    ("crop at the left edge", "crop", {}, {"crop_center_x": 0.0}, HD),
    ("crop at the right edge", "crop", {}, {"crop_center_x": 1.0}, HD),
    ("fullcam", "fullcam", {"x": 700, "w": 608}, {}, HD),
    ("fullcam with a chosen part", "fullcam", {"x": 700, "y": 40, "w": 600, "h": 800}, {}, HD),
    (
        "split with a chosen facecam and game part",
        "split",
        {"x": 0, "y": 0, "w": 480, "h": 270, "game": {"x": 600, "y": 200, "w": 700, "h": 800}},
        {},
        HD,
    ),
    ("split with only a chosen game part", "split", {"game": {"x": 0, "y": 0, "w": 960, "h": 540}}, {}, HD),
    ("crop with a chosen part", "crop", {"game": {"x": 100, "y": 60, "w": 900, "h": 900}}, {}, HD),
]


def build() -> list[dict]:
    out = []
    for name, layout, params, changes, (width, height) in CASES:
        config = {**CONFIG, **changes}
        found = geometry.draws(geometry.layout_ops(layout, params, config), width, height)
        out.append(
            {
                "name": name,
                "layout": layout,
                "params": params,
                "config": config,
                "source": [width, height],
                "draws": [
                    {
                        "src": [round(v, 4) for v in d.src],
                        "dst": [round(v, 4) for v in d.dst],
                        "blur": d.blur,
                        "brightness": d.brightness,
                    }
                    for d in found
                ],
            }
        )
    return out


if __name__ == "__main__":
    FILE.write_text(json.dumps(build(), indent=2) + "\n", encoding="utf-8", newline="\n")
