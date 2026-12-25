"""The logo (#221): the original full-frame overlay unchanged, any image placed freely."""

import re
import time
from concurrent.futures import ThreadPoolExecutor

from PIL import Image

from vod2clips_core import logo as logo_mod
from vod2clips_core import render

SEGS = [
    {"start": 0.0, "end": 5.0, "layout": "split", "params": {"x": 0, "y": 0, "w": 480, "h": 270}},
    {"start": 5.0, "end": 11.0, "layout": "blur", "params": {}},
]


def _png(path, size, box):
    """A transparent image with an opaque rectangle ``box`` (left, top, right, bottom)."""
    img = Image.new("RGBA", size, (0, 0, 0, 0))
    img.paste((255, 255, 255, 255), box)
    path.parent.mkdir(parents=True, exist_ok=True)
    img.save(path)


def _with(cfg, **overlay):
    return {**cfg, "overlay": {"enabled": True, "file": "overlay/Logo.png", **overlay}}


def _parts(vf, label):
    return [p for p in vf.split(";") if re.search(rf"\[{label}\d+\]$", p)]


def test_a_full_frame_overlay_is_placed_as_before(cfg, tmp_paths):
    # Lettering in rows 900-1000, its stroke (filled in the left third) on row 950
    _png(tmp_paths.assets / "overlay/Logo.png", (1080, 1920), (300, 900, 800, 1001))
    img = Image.open(tmp_paths.assets / "overlay/Logo.png")
    img.paste((255, 255, 255, 255), (0, 950, 1080, 951))
    img.save(tmp_paths.assets / "overlay/Logo.png")
    logo_mod.image_info.cache_clear()

    cfg = {**_with(cfg), "title_overlay": {"enabled": True, "position": "above", "gap": 14}}
    logo = logo_mod.load(cfg)
    assert logo and not logo.scaled and (logo.x, logo.w, logo.h) == (0, 1080, 1920)
    vf = render.build_video_filter(SEGS, cfg, title_input=1, logo_input=2, logo=logo)
    seam = render.seam_y("split", cfg)
    assert "[lgs]" not in vf
    (brand,) = _parts(vf, "br")
    assert f"overlay=x=(W-w)/2:y={seam - 950}:" in brand and "between(t,0.000,5.000)" in brand
    titles = _parts(vf, "tt")
    # Above the lettering in the split layout (900 - 950 = 50 above the seam), at the seam otherwise
    assert f"y={seam - 50 - 14}-h:" in titles[0]
    assert f"y={render.seam_y('blur', cfg) - 14}-h:" in titles[1]


def test_a_small_logo_without_a_position_is_centred_on_the_seam(cfg, tmp_paths):
    _png(tmp_paths.assets / "overlay/Logo.png", (400, 120), (0, 20, 400, 100))
    logo_mod.image_info.cache_clear()
    logo = logo_mod.load(_with(cfg))
    seam = render.seam_y("split", cfg)
    assert (logo.x, logo.w, logo.h, logo.scaled) == (340, 400, 120, False)
    assert logo.y(seam) + (20 + 99) // 2 == seam  # the middle of the visible rows
    assert logo.hook_edge("split", seam, 14, below=False) == logo.y(seam) + 20
    assert logo.hook_edge("split", seam, 14, below=True) == logo.y(seam) + 99
    assert logo.hook_edge("blur", 500, 14, below=False) == 500  # not drawn there


def test_a_placed_logo_is_scaled_and_stays_put_in_every_layout(cfg, tmp_paths):
    _png(tmp_paths.assets / "overlay/Logo.png", (400, 200), (0, 0, 400, 200))
    logo_mod.image_info.cache_clear()
    cfg = _with(cfg, x=900, y=200, width=200, layouts="all")
    logo = logo_mod.load(cfg)
    assert (logo.x, logo.w, logo.h, logo.scaled) == (800, 200, 100, True)
    vf = render.build_video_filter(SEGS, cfg, title_input=1, logo_input=2, logo=logo)
    assert "[2:v]scale=200:100[lgs]" in vf and "[lgs]split=2" in vf
    brand = _parts(vf, "br")
    assert len(brand) == 2 and all("overlay=x=800:y=150:" in p for p in brand)
    # Far from the seam: the hook stays where it would be without a logo
    seam = render.seam_y("split", cfg)
    gap = cfg["title_overlay"].get("gap", 18)
    assert f"y={seam - gap}-h:" in _parts(vf, "tt")[0]


def test_no_logo_when_off_missing_or_empty(cfg, tmp_paths):
    assert logo_mod.load(_with(cfg)) is None  # no file
    _png(tmp_paths.assets / "overlay/Logo.png", (100, 100), (0, 0, 0, 0))
    logo_mod.image_info.cache_clear()
    assert logo_mod.load(_with(cfg)) is None  # fully transparent
    _png(tmp_paths.assets / "overlay/Logo.png", (100, 100), (0, 0, 50, 50))
    logo_mod.image_info.cache_clear()
    assert logo_mod.load(_with(cfg, enabled=False)) is None
    assert logo_mod.load(_with(cfg)) is not None


def test_the_channel_name_is_drawn_in_every_style(cfg, tmp_paths):
    cfg = {**cfg, "channel": "examplechannel", "prompt": {"channel_name": "ExampleChannel"}}
    sizes = {}
    for style in logo_mod.NAME_STYLES:
        c = {**cfg, "overlay": {"enabled": True, "source": "name", "name_style": style}}
        logo = logo_mod.load(c)
        assert logo is not None and logo.path.parent == tmp_paths.data / "logo"
        img = Image.open(logo.path)
        sizes[style] = img.size
        assert img.mode == "RGBA"
        if style == "box":  # a half-transparent black box behind the name
            assert img.getpixel((img.width // 2, 0)) == (0, 0, 0, 180)
        assert logo_mod.load(c).path == logo.path  # drawn once
        # Centred on the seam like a small image
        seam = render.seam_y("split", cfg)
        assert logo.y(seam) + (logo.top + logo.bottom) // 2 == seam
    assert sizes["handle"][0] > sizes["outline"][0]  # "@" in front
    assert sizes["box"][1] > sizes["outline"][1]  # padding


def test_no_name_logo_without_a_name_or_with_an_unknown_style(cfg, tmp_paths):
    base = {"enabled": True, "source": "name"}
    assert logo_mod.load({**cfg, "channel": "", "prompt": {}, "overlay": base}) is None
    odd = {**cfg, "channel": "x", "overlay": {**base, "name_style": "neon"}}
    assert logo_mod.load(odd) is None
    assert logo_mod.channel_name({"channel": " login ", "prompt": {"channel_name": ""}}) == "login"


def test_clips_rendering_at_once_never_read_a_half_written_name(cfg, tmp_paths, monkeypatch):
    class Slow:
        def save(self, path):
            path.write_bytes(b"half")
            time.sleep(0.2)
            Image.new("RGBA", (40, 20), (255, 255, 255, 255)).save(path)

    monkeypatch.setattr(logo_mod, "draw_name", lambda *_: Slow())
    named = _with(cfg, source="name")

    def read(late):
        time.sleep(late)
        return Image.open(logo_mod.name_png(named)).size

    with ThreadPoolExecutor(3) as pool:
        assert list(pool.map(read, (0, 0.05, 0.1))) == [(40, 20)] * 3
