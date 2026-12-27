"""Subtitles for a finished video (#230): transcribe, burn in, change nothing else."""

import json
import shutil
import subprocess
from pathlib import Path

import jsonschema
import pytest

from vod2clips_core import own_video, render, transcribe
from vod2clips_core.__main__ import main as cli

SCHEMA = json.loads(
    (Path(__file__).resolve().parents[2] / "protocol" / "v1" / "events.schema.json").read_text(
        encoding="utf-8"
    )
)
VALIDATOR = jsonschema.Draft202012Validator(SCHEMA)


def parse(out: str) -> list[dict]:
    evs = [json.loads(line) for line in out.splitlines()]
    for e in evs:
        VALIDATOR.validate(e)
    return evs


def kinds(evs: list[dict]) -> list[str]:
    return [
        f"{e['type']}:{e['name']}:{e['state']}" if e["type"] == "stage" else e["type"]
        for e in evs
        if e["type"] not in ("log", "progress")
    ]


def test_ass_height_keeps_the_shape_at_1080_wide():
    assert own_video.ass_height(1080, 1920) == 1920
    assert own_video.ass_height(720, 1280) == 1920
    assert own_video.ass_height(1920, 1080) == 608


def test_subtitles_keep_their_relative_height_in_another_frame(cfg, tmp_paths):
    words = [{"start": 0.5, "end": 1.0, "word": " hallo"}]
    clip = {"start": 0.0, "end": 2.0}
    tall = render.build_ass(words, clip, [], cfg, ass_title=False)
    wide = render.build_ass(words, clip, [], cfg, ass_title=False, height=608)
    assert "PlayResY: 1920" in tall and "PlayResY: 608" in wide
    y = cfg["subtitles"]["y"]
    assert f"\\pos(540,{y})" in tall
    assert f"\\pos(540,{round(y * 608 / 1920)})" in wide


@pytest.fixture
def config(tmp_path, cfg):
    cfg["paths"] = {k: str(tmp_path / k) for k in ("data", "output", "logs", "assets", "models")}
    f = tmp_path / "config.json"
    f.write_text(json.dumps(cfg), encoding="utf-8")
    return f


@pytest.fixture
def fake_whisper(monkeypatch):
    calls = {"transcribe": 0}

    def transcribe_spans(model, samples, spans, language, hotwords=None):
        calls["transcribe"] += 1
        assert spans == [(0, 3)]
        words = [{"start": 0.2, "end": 0.6, "word": " Hallo"}, {"start": 0.7, "end": 1.2, "word": " Welt"}]
        return [{"start": 0.2, "end": 1.2, "text": "Hallo Welt", "words": words}]

    monkeypatch.setattr(transcribe, "cuda_available", lambda: False)
    monkeypatch.setattr(transcribe, "load_model", lambda cfg, cpu_model=None: (object(), "cpu", "small"))
    monkeypatch.setattr(transcribe, "transcribe_spans", transcribe_spans)
    return calls


def make_video(path: Path, size: str = "360x640") -> None:
    cmd = ["ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", f"color=blue:s={size}:r=25:d=2"]
    cmd += ["-f", "lavfi", "-i", "sine=f=440:d=2", "-shortest", "-c:v", "libx264", "-c:a", "aac", str(path)]
    subprocess.run(cmd, check=True)


@pytest.mark.skipif(shutil.which("ffmpeg") is None, reason="ffmpeg not on PATH")
def test_a_video_gets_subtitles_and_nothing_else(config, fake_whisper, tmp_path, capsys):
    src = tmp_path / "my clip.mp4"
    make_video(src)
    before = src.read_bytes()
    args = ["run", "--config", str(config), "--subtitle-file", str(src), "--file-id", "abc123", "--json"]
    assert cli(args) == 0
    evs = parse(capsys.readouterr().out)
    assert kinds(evs) == [
        "hello",
        "stage:audio:start",
        "stage:audio:end",
        "stage:transcribe:start",
        "stage:transcribe:end",
        "stage:render:start",
        "stage:render:end",
        "clip_done",
        "vod_done",
        "done",
    ]
    assert {e.get("vod") for e in evs if e["type"] not in ("hello", "log", "done")} == {"file:abc123"}
    done = next(e for e in evs if e["type"] == "clip_done")
    assert (done["index"], done["title"], done["hook"], done["start"]) == (1, "my clip", "", 0.0)
    out = Path(done["files"][0])
    assert out.parent.name == "ohne_musik" and out.name == "my_clip.mp4"
    assert out.parent.parent.name.endswith("_file_my_clip")
    assert src.read_bytes() == before
    probe = own_video.probe(out)
    assert (probe["width"], probe["height"], probe["audio"]) == (360, 640, "aac")
    assert abs(probe["duration"] - 2.0) < 0.2
    data = tmp_path / "data" / "files" / "abc123"
    assert json.loads((data / "transcript.json").read_text(encoding="utf-8"))["source"]["path"] == str(src)
    assert not (data / "audio.wav").exists() and not (data / "work").exists()

    # Again: the transcript is reused and the same folder is replaced
    assert cli(args) == 0
    evs = parse(capsys.readouterr().out)
    assert "stage:transcribe:skip" in kinds(evs)
    assert fake_whisper["transcribe"] == 1
    assert Path(next(e for e in evs if e["type"] == "clip_done")["files"][0]) == out

    # Exported again under the same name: transcribed again
    make_video(src, "360x480")
    assert cli(args) == 0
    assert "stage:transcribe:end" in kinds(parse(capsys.readouterr().out))
    assert fake_whisper["transcribe"] == 2
    assert own_video.probe(out)["height"] == 480


@pytest.mark.skipif(shutil.which("ffmpeg") is None, reason="ffmpeg not on PATH")
@pytest.mark.parametrize(("turn", "size"), [(90, (360, 640)), (-90, (360, 640)), (180, (640, 360))])
def test_a_phone_video_has_the_size_it_is_shown_in(tmp_path, turn, size):
    lying, phone = tmp_path / "lying.mp4", tmp_path / "phone.mp4"
    make_video(lying, "640x360")
    cmd = ["ffmpeg", "-v", "error", "-display_rotation", str(turn), "-i", str(lying)]
    cmd += ["-c", "copy", str(phone)]
    subprocess.run(cmd, check=True)
    probe = own_video.probe(phone)
    assert (probe["width"], probe["height"]) == size


def test_videos_of_the_same_name_do_not_share_a_folder(tmp_paths):
    out = own_video.paths.current().output
    out.mkdir(parents=True, exist_ok=True)

    def folder(file_id: str, seen: bool = False) -> Path:
        own_video.data_dir(file_id).mkdir(parents=True, exist_ok=True)
        path = own_video.output_dir("export", file_id, seen)
        path.mkdir(exist_ok=True)
        return path

    old = out / "2026-12-01_file_export"  # from before the folder was remembered
    old.mkdir()
    assert folder("a", seen=True) == old
    b = folder("b")
    c = folder("c", seen=True)
    assert b.name.endswith("_file_export") and c.name == f"{b.name}_2"
    assert [folder(i, seen=True) for i in "abc"] == [old, b, c], "again: each its own"
    b.rmdir()  # deleted by the user
    assert folder("b", seen=True) == b


def test_a_missing_video_reports_an_error(config, fake_whisper, tmp_path, capsys):
    args = ["run", "--config", str(config), "--subtitle-file", str(tmp_path / "gone.mp4"), "--file-id", "x1"]
    assert cli([*args, "--json"]) == 1
    evs = parse(capsys.readouterr().out)
    error = next(e for e in evs if e["type"] == "error")
    assert (error["code"], error["vod"]) == ("clip_failed", "file:x1")
    assert "video not found" in error["msg"]
    assert evs[-1]["type"] == "done" and "vod" not in evs[-1]


@pytest.mark.parametrize(
    ("extra", "message"),
    [
        (["--vod", "1"], "--subtitle-file excludes"),
        ([], "go together"),
        (["--file-id", "a b"], "not a file id"),
    ],
)
def test_subtitle_file_options_are_checked(config, capsys, extra, message):
    args = ["run", "--config", str(config), "--subtitle-file", "x.mp4"]
    if "--vod" in extra:
        args += ["--file-id", "a1"]
    with pytest.raises(SystemExit):
        cli(args + extra)
    assert message in capsys.readouterr().err
