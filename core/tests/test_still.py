"""One frame through the real filter graph (#316), against the geometry the monitor draws with."""

import io
import json
import shutil
import subprocess
import sys
from pathlib import Path
from types import SimpleNamespace

import pytest
from PIL import Image, ImageChops

from vod2clips_core import __main__, still
from vod2clips_core.render import H, W

CASES = json.loads(
    (Path(__file__).resolve().parents[2] / "protocol" / "v1" / "layout-cases.json").read_text(
        encoding="utf-8"
    )
)
HD = [c for c in CASES if c["source"] == [1920, 1080]]
RAMP = 200
"""The test video's brightness counts the pixels up to this, then starts again."""

pytestmark = pytest.mark.skipif(not shutil.which("ffmpeg"), reason="needs ffmpeg")


def video(path: Path, picture: str) -> Path:
    subprocess.run(
        ["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", picture, "-c:v", "ffv1", str(path)], check=True
    )  # fmt: skip
    return path


@pytest.fixture(scope="module")
def ramps(tmp_path_factory) -> dict:
    """A video that tells the column of each pixel, and one that tells its row."""
    d = tmp_path_factory.mktemp("ramps")
    size = "color=c=black:s=1920x1080:r=5:d=0.4,format=yuv420p"
    return {
        axis: video(d / f"{axis}.mkv", f"{size},geq=lum='16+mod({axis},{RAMP})':cb=128:cr=128")
        for axis in ("X", "Y")
    }


def request(layout: str, **change) -> dict:
    base = {"at": 0.1, "out": 3.0, "duration": 10.0, "layout": layout, "params": {}, "clip": {}, "words": []}
    return {**base, **change}


def shares(params: dict) -> dict:
    size = {"x": 1920, "w": 1920, "y": 1080, "h": 1080}
    out = {k: params[k] / n for k, n in size.items() if k in params}
    return {**out, "game": shares(params["game"])} if params.get("game") else out


@pytest.mark.parametrize("case", HD, ids=lambda c: c["name"])
def test_the_frame_shows_what_the_monitor_draws(case, ramps, cfg, tmp_paths, tmp_path):
    cfg = {**cfg, **case["config"], "overlay": {"enabled": False}}
    levels = {}
    for axis, source in ramps.items():
        out = tmp_path / f"{axis}.png"
        still.make(source, request(case["layout"], params=shares(case["params"])), out, cfg)
        image = Image.open(out)
        assert image.size == (W, H)
        levels[axis] = image.convert("L")
    checked = 0
    top = case["draws"][-1]["dst"]
    for d in case["draws"]:
        if d["blur"]:
            continue
        (sx, sy, sw, sh), (dx, dy, dw, dh) = d["src"], d["dst"]
        for fx in (0.1, 0.3, 0.5, 0.7, 0.9):
            for fy in (0.1, 0.3, 0.5, 0.7, 0.9):
                x, y = int(dx + fx * dw), int(dy + fy * dh)
                if not (0 <= x < W and 0 <= y < H):
                    continue
                at = {"X": sx + (x + 0.5 - dx) / dw * sw, "Y": sy + (y + 0.5 - dy) / dh * sh}
                for axis, want in at.items():
                    if not 12 < want % RAMP < RAMP - 12:
                        continue  # next to where the ramp starts again
                    got = levels[axis].getpixel((x, y)) * 219 / 255
                    assert got == pytest.approx(want % RAMP, abs=4), f"{axis} at {x},{y} in {top}"
                    checked += 1
    assert checked > 10


def test_hook_and_subtitles_are_those_of_the_moment(cfg, tmp_paths, tmp_path):
    source = video(tmp_path / "v.mkv", "color=c=gray:s=640x360:r=5:d=1")
    cfg = {**cfg, "overlay": {"enabled": False}}
    words = [{"start": 2.8, "end": 3.4, "word": " now"}]
    clip = {"overlay": "HOOK", "hook_end": 4.0}

    def frame(**change) -> Image.Image:
        still.make(source, request("blur", **change), tmp_path / "o.png", cfg)
        return Image.open(tmp_path / "o.png").convert("RGB")

    def differ(a, b) -> tuple | None:
        return ImageChops.difference(a, b).point(lambda v: 255 if v > 40 else 0).getbbox()

    plain = frame()
    assert differ(plain, frame(clip=clip))
    assert differ(plain, frame(words=words))
    assert not differ(plain, frame(clip=clip, words=words, out=6.0))  # both are over by then


def test_past_the_last_frame_it_is_the_last_one(cfg, tmp_paths, tmp_path):
    """The playhead ends there after a playback, when the clip goes to the end of its source."""
    picture = "color=c=black:s=640x360:r=5:d=1,format=yuv420p,geq=lum='16+40*N':cb=128:cr=128"
    source = video(tmp_path / "v.mkv", picture)
    cfg = {**cfg, "overlay": {"enabled": False}}

    def level(at: float) -> int:
        still.make(source, request("crop", at=at), tmp_path / "o.png", cfg)
        return Image.open(tmp_path / "o.png").convert("L").getpixel((W // 2, H // 2))

    assert level(1.0) == level(0.8) != level(0.0)


def test_the_command_reads_the_request_from_stdin(monkeypatch, capsys):
    calls = []
    monkeypatch.setattr(still, "make", lambda *a: calls.append(a))
    monkeypatch.setattr("vod2clips_core.util.load_config", lambda file: {"file": file.name})
    monkeypatch.setattr(sys, "stdin", SimpleNamespace(buffer=io.BytesIO(b'{"at": 1}')))
    args = ["still", "--config", "c.json", "--video", "v.mp4", "--out", "o.png"]
    assert __main__.main(args) == 0
    assert calls == [(Path("v.mp4"), {"at": 1}, Path("o.png"), {"file": "c.json"})]
    monkeypatch.setattr(sys, "stdin", SimpleNamespace(buffer=io.BytesIO(b"no json")))
    assert __main__.main(args) == 2
    assert "could not render the frame" in capsys.readouterr().err
