import copy
import re
import shutil
import subprocess
from pathlib import Path

import pytest

from vod2clips_core import render
from vod2clips_core.logo import Logo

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


def test_missing_overlay_and_endcard_are_logged(cfg, tmp_paths, caplog):
    cfg = {**cfg, "overlay": {"enabled": True, "file": "overlay/Overlay.png"}, "endcard": "end.mp4"}
    render.warn_missing_files(cfg)
    assert [r.getMessage().split(" not found")[0] for r in caplog.records] == ["Overlay", "Endcard"]

    caplog.clear()
    (tmp_paths.assets / "end.mp4").touch()
    render.warn_missing_files({**cfg, "overlay": {**cfg["overlay"], "enabled": False}})
    assert not caplog.records


def test_brand_overlay_only_in_split_segments(cfg):
    band = Logo(Path("o.png"), 1080, 1920, False, 0, None, 100, 80, 140, every_layout=False)
    vf = render.build_video_filter(SEGS, cfg, title_input=1, logo_input=2, logo=band)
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


@pytest.mark.skipif(render.platform.fallback_font() is None, reason="needs a system font")
def test_the_hook_leaves_out_what_the_font_cannot_draw(cfg, tmp_paths):
    def drawn(text):
        return render.title_text({"hook": text}, cfg)

    assert drawn("\U0001f384Was gabs???\U0001f385\U0001f3fdJeder\u2764\ufe0f") == "WAS GABS??? JEDER"
    assert drawn("Größe  50 % – „é“!") == "GRÖSSE  50 % – „É“!", "the rest stays as it is"
    assert drawn("\U0001f602") == ""


LONG_WORD = [{"start": 10.0, "end": 11.0, "word": " Donaudampfschifffahrtsgesellschaft"}]
SHORT_CHUNK = [
    {"start": 10.0 + i * 0.3, "end": 10.2 + i * 0.3, "word": f" {w}"}
    for i, w in enumerate(["das", "war", "wirklich", "so", "knapp", "gerade", "eben", "geschafft"])
]


def test_a_chunk_shrinks_only_when_one_word_is_wider_than_the_frame(cfg, tmp_paths):
    font = render._font_file("Anton")  # not in the temp fonts folder: Impact or Pillow's font
    size, outline = 140, 7
    assert render.fit_size(["DAS", "WAR"], font, size, outline) == size
    fitted = render.fit_size(["DONAUDAMPFSCHIFFFAHRTSGESELLSCHAFT"], font, size, outline)
    assert fitted < size
    room = render.W - 2 * render.SUB_MARGIN - 2 * outline
    assert render.text_width("DONAUDAMPFSCHIFFFAHRTSGESELLSCHAFT", font, fitted) <= room


def test_ass_sets_a_smaller_size_for_a_too_long_word_and_keeps_it_after_the_highlight(cfg, tmp_paths):
    cfg = copy.deepcopy(cfg)
    cfg["subtitles"].update(size=140, words_per_chunk=2)
    subs = [d for d in render.build_ass(LONG_WORD, CLIP, SEGS, cfg).splitlines() if ",Sub," in d]
    fs = int(re.search(r"\\fs(\d+)", subs[0]).group(1))
    assert fs < 140
    assert subs[0].endswith(f"{{\\fs{fs}}}{{\\c&HD84FFF&}}DONAUDAMPFSCHIFFFAHRTSGESELLSCHAFT{{\\r\\fs{fs}}}")

    cfg["subtitles"]["words_per_chunk"] = 8
    subs = [d for d in render.build_ass(SHORT_CHUNK, CLIP, SEGS, cfg).splitlines() if ",Sub," in d]
    assert not any("\\fs" in d for d in subs), "short words wrap instead of shrinking"


def _has_ass_filter() -> bool:
    ff = shutil.which("ffmpeg")
    if ff is None:
        return False
    out = subprocess.run([ff, "-hide_banner", "-h", "filter=ass"], capture_output=True, text=True)
    return "Render ASS subtitles" in out.stdout


@pytest.mark.skipif(not _has_ass_filter(), reason="ffmpeg with libass not on PATH")
def test_rendered_subtitles_stay_inside_the_frame(cfg, tmp_paths, tmp_path):
    cfg = copy.deepcopy(cfg)
    cfg["subtitles"].update(size=200, outline=4, words_per_chunk=1, y=960)
    clip = {"start": 9.5, "end": 12.0, "overlay": ""}
    (tmp_path / "subs.ass").write_text(
        render.build_ass(LONG_WORD, clip, [], cfg, ass_title=False), encoding="utf-8"
    )
    frame = tmp_path / "frame.gray"
    subprocess.run(
        [
            "ffmpeg", "-v", "error", "-y",
            "-f", "lavfi", "-i", f"color=c=black:s={render.W}x{render.H}:d=2",
            "-vf", "ass=subs.ass,format=gray", "-ss", "1", "-frames:v", "1",
            "-f", "rawvideo", str(frame),
        ],
        cwd=tmp_path,
        check=True,
    )  # fmt: skip
    pixels = frame.read_bytes()
    lit = [x for y in range(render.H) for x in range(render.W) if pixels[y * render.W + x] > 128]
    assert lit, "the word is drawn"
    assert min(lit) > 0 and max(lit) < render.W - 1, "nothing touches the edge of the frame"


def test_a_clip_may_have_its_own_music_loudness():
    cfg = {"audio": {"music_lufs": -30}}
    assert render.music_lufs({}, cfg) == -30
    assert render.music_lufs({"music_lufs": None}, cfg) == -30
    assert render.music_lufs({"music_lufs": -20}, cfg) == -20
    assert render.music_lufs({}, {}) == -30


def test_hook_and_subtitles_moved_by_hand_keep_their_height(cfg, tmp_paths):
    """#225: a clip's own heights win over the seam and ``subtitles.y`` in every layout."""
    clip = {**CLIP, "hook_y": 300, "subtitle_y": 1500}
    dialogues = render.build_ass(WORDS, clip, SEGS, cfg).splitlines()
    titles = [d for d in dialogues if ",Title," in d]
    assert len(titles) == 2 and all("\\pos(540,300)" in d for d in titles)
    assert all("\\pos(540,1500)" in d for d in dialogues if ",Sub," in d)
    # Scaled like subtitles.y for a video that is not 9:16
    wide = render.build_ass(WORDS, clip, [], cfg, ass_title=False, height=960)
    assert all("\\pos(540,750)" in d for d in wide.splitlines() if ",Sub," in d)

    vf = render.build_video_filter(
        SEGS,
        cfg,
        title_input=1,
        logo_input=2,
        logo=Logo(Path("o.png"), 1080, 1920, False, 0, None, 100, 80, 140, every_layout=False),
        hook_center=300,
    )
    titles = [p for p in vf.split(";") if re.search(r"\[tt\d+\]$", p)]
    assert len(titles) == 2 and all("y=300-h/2" in p for p in titles)
    # Without own heights nothing changes
    assert render.subtitle_y(CLIP, cfg) == cfg["subtitles"]["y"] and render.hook_y(CLIP) is None


@pytest.mark.parametrize(
    ("pref", "working", "expected"),
    [
        ("auto", {"h264_qsv", "h264_amf"}, "h264_qsv"),  # first working one in probe order
        ("auto", set(), "libx264"),
        ("libx264", {"h264_nvenc"}, "libx264"),
        ("videotoolbox", {"h264_videotoolbox"}, "h264_videotoolbox"),
    ],
)
def test_video_codec_probes_in_order(monkeypatch, pref, working, expected):
    probed = []

    def fake_run(cmd, *a, **k):
        enc = cmd[cmd.index("-c:v") + 1]
        probed.append(enc)
        if enc not in working:
            raise RuntimeError("no encoder")

    monkeypatch.setattr(render, "run", fake_run)
    monkeypatch.setattr(render, "ffmpeg", lambda: "ffmpeg")
    render.video_codec.cache_clear()
    try:
        assert render.video_codec(pref)[1] == expected
    finally:
        render.video_codec.cache_clear()
    if pref == "auto" and expected == "h264_qsv":
        assert probed == ["h264_nvenc", "h264_videotoolbox", "h264_qsv"]


def test_forced_encoder_that_fails_raises(monkeypatch):
    def fake_run(cmd, *a, **k):
        raise RuntimeError("no encoder")

    monkeypatch.setattr(render, "run", fake_run)
    monkeypatch.setattr(render, "ffmpeg", lambda: "ffmpeg")
    render.video_codec.cache_clear()
    try:
        with pytest.raises(RuntimeError, match="h264_amf"):
            render.video_codec("amf")
    finally:
        render.video_codec.cache_clear()


def test_the_hook_shows_only_in_its_times(cfg, tmp_paths):
    """#313: ``hook_start`` and ``hook_end`` cut the hook, not the layout; without them nothing changes."""
    segments = [
        {"start": 0.0, "end": 2.0, "layout": "blur", "params": {}},
        {"start": 2.0, "end": 9.0, "layout": "split", "params": {"x": 0, "y": 0, "w": 400, "h": 300}},
    ]
    assert render.hook_segments(CLIP, segments) is segments
    shown = render.hook_segments({**CLIP, "hook_end": 3}, segments)
    assert [(s["start"], s["end"], s["layout"]) for s in shown] == [(0.0, 2.0, "blur"), (2.0, 3.0, "split")]
    assert [s["layout"] for s in render.hook_segments({"hook_start": 2}, segments)] == ["split"]
    assert render.hook_segments({"hook_start": 20}, segments) == []

    whole = render.build_video_filter(segments, cfg, 1)
    assert whole == render.build_video_filter(segments, cfg, 1, hook_segs=segments)
    graph = render.build_video_filter(segments, cfg, 1, hook_segs=shown)
    assert "between(t,2.000,3.000)" in graph and "between(t,2.000,9.000)" not in graph
    assert "[1:v]" not in render.build_video_filter(segments, cfg, 1, hook_segs=[])

    ass = render.build_ass([], {**CLIP, "hook": "Hi", "hook_start": 1, "hook_end": 3}, segments, cfg)
    titles = [line for line in ass.splitlines() if ",Title," in line and line.startswith("Dialogue")]
    assert [line.split(",")[1:3] for line in titles] == [
        ["0:00:01.00", "0:00:02.00"],
        ["0:00:02.00", "0:00:03.00"],
    ]


def test_the_music_starts_in_the_track_only_when_chosen(tmp_path, monkeypatch):
    """#314: ``music_offset`` cuts the track from there; without it the command stays as it was."""
    commands = []

    def run(cmd):
        commands.append([str(c) for c in cmd])
        Path(cmd[-1]).write_bytes(b"x")

    monkeypatch.setattr(render, "run", run)
    monkeypatch.setattr(render, "ffmpeg", lambda: "ffmpeg")
    clip = {"start": 0, "end": 10, "music_path": str(tmp_path / "m.mp3")}
    for offset in ({}, {"music_offset": 0}, {"music_offset": 20}):
        assert render.add_music(tmp_path / "clean.mp4", {**clip, **offset}, tmp_path / "out.mp4", {})
    plain, zero, later = commands
    assert plain == zero
    assert "atrim=0:10.00,loudnorm" in " ".join(plain)
    assert "atrim=20.00:30.00,asetpts=PTS-STARTPTS,loudnorm" in " ".join(later)
