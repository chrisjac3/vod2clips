import copy
import re

from vod2clips_core import render

WORDS = [
    {"start": 10.0, "end": 10.3, "word": " eins"},
    {"start": 10.4, "end": 10.8, "word": " zwei"},
    {"start": 10.9, "end": 11.2, "word": " drei"},
]
CLIP = {"start": 9.0, "end": 20.0, "overlay": "Mein Hook"}
SEGS = [
    {"start": 0.0, "end": 5.0, "layout": "split", "params": {"x": 0, "y": 0, "w": 480, "h": 270}},
    {"start": 5.0, "end": 11.0, "layout": "blur", "params": {}},
]


def test_ass_has_word_highlight_chunks_and_title(cfg, tmp_paths):
    ass = render.build_ass(WORDS, CLIP, SEGS, cfg)
    dialogues = [line for line in ass.splitlines() if line.startswith("Dialogue")]
    subs = [d for d in dialogues if ",Sub," in d]
    titles = [d for d in dialogues if ",Title," in d]
    assert len(subs) == 3  # one event per word, chunks of 2 words
    assert "{\\c&HD84FFF&}EINS{\\r} ZWEI" in subs[0]
    assert len(titles) == len(SEGS) and "MEIN HOOK" in titles[0]
    assert f"\\pos(540,{render.seam_y('split', cfg)})" in titles[0]
    assert "Impact" in ass  # Anton is not in the temp fonts folder


def test_ass_without_title_when_png_is_used(cfg, tmp_paths):
    ass = render.build_ass(WORDS, CLIP, SEGS, cfg, ass_title=False)
    assert ",Title," not in ass.split("[Events]")[1]


def test_brand_overlay_only_in_split_segments(cfg):
    vf = render.build_video_filter(SEGS, cfg, title_input=1, brand_input=2, brand_band_=(100, 80, 140))
    brand = [p for p in vf.split(";") if re.search(r"\[br\d+\]$", p)]
    assert len(brand) == 1 and "between(t,0.000,5.000)" in brand[0]
    titles = [p for p in vf.split(";") if re.search(r"\[tt\d+\]$", p)]
    assert len(titles) == 2  # the title stays on every segment
    assert vf.endswith("subtitles=subs.ass[v]")


def test_seam_positions(cfg):
    assert render.seam_y("split", cfg) == cfg["split_cam_height"]
    fg_h = int(render.W * cfg["blur_fg_zoom"] * 9 / 16)
    assert render.seam_y("blur", cfg) == (render.H - fg_h) // 2


def test_denoise_modes(cfg, tmp_paths, tmp_path):
    c = copy.deepcopy(cfg)
    c["denoise"]["mode"] = "off"
    assert render.denoise_filter(c, tmp_path) == ""
    c["denoise"]["mode"] = "light"
    assert render.denoise_filter(c, tmp_path) == ",afftdn=nr=12:nf=-40:tn=1"
    c["denoise"]["mode"] = "strong"  # no model present: falls back to light
    assert render.denoise_filter(c, tmp_path) == ",afftdn=nr=12:nf=-40:tn=1"
    tmp_paths.models.mkdir(parents=True)
    (tmp_paths.models / render.RNNOISE).write_bytes(b"m")
    assert render.denoise_filter(c, tmp_path).startswith(",arnndn=m=denoise.rnnn:mix=0.85,")
    assert (tmp_path / "denoise.rnnn").exists()


def test_title_png_falls_back_to_the_system_font(cfg, tmp_paths, tmp_path, monkeypatch):
    system_font = render.platform.fallback_font()
    monkeypatch.setattr(render.platform, "fallback_font", lambda: None)
    assert render.make_title_png("Titel", cfg, tmp_path / "none.png") is False
    if system_font is not None:  # Windows and macOS
        monkeypatch.setattr(render.platform, "fallback_font", lambda: system_font)
        assert render.make_title_png("Titel", cfg, tmp_path / "t.png") is True
        assert (tmp_path / "t.png").stat().st_size > 0
