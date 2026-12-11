import numpy as np

from vod2clips_core import facecam


def test_fit_rect_stays_inside_inset_overlay_and_is_even():
    overlay = (600.0, 300.0, 900.0, 520.0)  # analysis coords, not touching the frame edge
    face = (720.0, 360.0, 40.0, 50.0)
    r = facecam.fit_rect(overlay, face, 1920, 1080, aspect=1080 / 620, inset=0.03)
    sx, sy = 1920 / facecam.DW, 1080 / facecam.DH
    x0, y0, x1, y1 = (overlay[0] * sx, overlay[1] * sy, overlay[2] * sx, overlay[3] * sy)
    ow, oh = x1 - x0, y1 - y0
    assert r["x"] >= x0 + ow * 0.03 and r["x"] + r["w"] <= x1 - ow * 0.03
    assert r["y"] >= y0 + oh * 0.03 and r["y"] + r["h"] <= y1 - oh * 0.03
    assert all(v % 2 == 0 for v in r.values())


def test_find_overlay_detects_quiet_tile_in_busy_game():
    act = np.full((facecam.DH // 2, facecam.DW // 2), 12.0, dtype=np.float32)
    act[20:120, 300:460] = 0.5  # camera tile (half resolution): rows 20-120, cols 300-460
    face = (700.0, 90.0, 40.0, 50.0)  # analysis coords inside the tile
    found = facecam.find_overlay(act, face)
    assert found is not None
    x0, y0, x1, y1 = found
    assert abs(x0 - 600) <= 6 and abs(x1 - 920) <= 6
    assert abs(y0 - 40) <= 6 and abs(y1 - 240) <= 6


def test_find_overlay_gives_up_on_static_game():
    act = np.full((facecam.DH // 2, facecam.DW // 2), 0.5, dtype=np.float32)
    assert facecam.find_overlay(act, (700.0, 90.0, 40.0, 50.0)) is None


def test_short_gaps_merge_into_neighbours():
    runs = facecam._runs(["split"] * 10 + ["none"] * 2 + ["split"] * 10 + ["fullcam"] * 3)
    merged = facecam._merge(facecam._join(runs), lambda r: r[0] == "none" and r[2] - r[1] < 4)
    assert [r[0] for r in merged] == ["split", "fullcam"]
    assert merged[0][1:] == [0, 22]


def test_cam_rect_and_fullcam_are_even_and_in_frame():
    face = (400.0, 200.0, 60.0, 70.0)
    r = facecam.cam_rect(face, 1920, 1080, zoom=5.0, aspect=1080 / 620)
    assert r["x"] >= 0 and r["y"] >= 0 and r["x"] + r["w"] <= 1920 and r["y"] + r["h"] <= 1080
    f = facecam.fullcam_x(face, 1920, 1080, 1080 / 1920)
    assert f["w"] % 2 == 0 and 0 <= f["x"] <= 1920 - f["w"]


def test_a_face_in_the_chosen_corner_beats_a_bigger_one_elsewhere():
    from vod2clips_core.facecam import DH, DW, pick_face

    corner_cam = (DW - 150, 20, 80, 80, 0.9)  # top right, small
    game_face = (DW / 2 - 100, DH / 2 - 100, 200, 200, 0.95)  # centre, big
    other_corner = (20, DH - 120, 90, 90, 0.9)  # bottom left
    assert pick_face([game_face, corner_cam], "top_right") == corner_cam
    assert pick_face([game_face, other_corner], "top_right") == other_corner
    assert pick_face([game_face], "top_right") == game_face
    assert pick_face([game_face, corner_cam], "") == game_face  # no corner: as before
    assert pick_face([], "top_right") is None


def test_no_camera_skips_detection(cfg):
    from vod2clips_core import render

    plan = render.plan_layout(
        None, {"start": 0, "end": 12}, {**cfg, "layout": "auto", "camera": {"source": "none"}}
    )
    assert [(s["layout"], s["end"]) for s in plan] == [("blur", 12)]
