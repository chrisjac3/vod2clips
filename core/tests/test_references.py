import json
import shutil
import subprocess

import pytest

from vod2clips_core import __main__ as cli
from vod2clips_core import highlights, paths, references, transcribe

PROFILE = {
    "duration_s": 24.4,
    "cuts_per_minute": 12.5,
    "words_per_minute": 180,
    "hook": "Das glaubt mir keiner",
    "text": "Das glaubt mir keiner " + "wort " * 200,
}


@pytest.fixture
def default_prompt(tmp_paths):
    paths.use(paths.Paths(**{**tmp_paths.__dict__, "prompt": None}))


def test_without_references_the_prompt_is_unchanged(cfg, default_prompt):
    plain = highlights.build_input(cfg, [], [], [], full=True)
    assert highlights.build_input(dict(cfg, references=[]), [], [], [], full=True) == plain
    assert "Stil-Referenzen" not in plain


def test_references_in_the_prompt(cfg, default_prompt):
    refs = [{"name": "a.mp4", "note": " trockener\nHumor {x} ", "profile": PROFILE}]
    out = highlights.build_input(dict(cfg, language="de", references=refs), [], [], [], full=True)
    section = out.split("## Stil-Referenzen")[1].split("## Musik-Dateien")[0]
    assert "1. 24 s lang, 12.5 Schnitte pro Minute, 180 Woerter pro Minute" in section
    assert "Einstieg (erste 3 Sekunden): Das glaubt mir keiner\n" in section
    assert "Was daran gefaellt: trockener Humor {x}" in section
    assert "a.mp4" not in section
    assert len(section) < 1200, "long transcripts are shortened"
    en = highlights.build_input(dict(cfg, language="en", references=refs), [], [], [], full=True)
    assert "## Style references" in en and "What the user likes about it: trockener Humor" in en


def test_at_most_five_references_and_no_empty_lines(cfg):
    silent = {**PROFILE, "hook": "", "text": ""}
    lines = references.prompt_lines({"references": [{"profile": silent}] * 8}, "en")
    assert len(lines) == 1 + references.MAX_IN_PROMPT


needs_ffmpeg = pytest.mark.skipif(not shutil.which("ffmpeg"), reason="ffmpeg not installed")


def _video(file, sound=True):
    """Three seconds in two colours: one hard cut."""
    cmd = ["ffmpeg", "-y", "-v", "error"]
    cmd += ["-f", "lavfi", "-i", "color=red:s=180x320:r=25:d=1.5"]
    cmd += ["-f", "lavfi", "-i", "color=white:s=180x320:r=25:d=1.5"]
    cmd += ["-f", "lavfi", "-i", "sine=d=3"] if sound else []
    cmd += ["-filter_complex", "[0][1]concat=n=2[v]", "-map", "[v]"] + (["-map", "2:a"] if sound else [])
    subprocess.run([*cmd, str(file)], check=True)
    return file


@needs_ffmpeg
def test_profile_of_a_video(cfg, tmp_paths, tmp_path, monkeypatch):
    words = [
        {"start": s, "end": s + 0.3, "word": w} for s, w in ((0.2, " Warte"), (1.0, " mal"), (3.1, " was"))
    ]
    monkeypatch.setattr(transcribe, "load_model", lambda cfg: ("model", "cpu", "small"))
    monkeypatch.setattr(
        transcribe, "transcribe_spans", lambda *a: [{"start": 0, "end": 3, "text": "", "words": words}]
    )
    p = references.profile(_video(tmp_path / "a.mp4"), cfg)
    assert p["duration_s"] == pytest.approx(3, abs=0.1)
    assert p["cuts_per_minute"] == pytest.approx(20, abs=1)
    assert p["words_per_minute"] == pytest.approx(60, abs=2)
    assert (p["hook"], p["text"]) == ("Warte mal", "Warte mal was")


@needs_ffmpeg
def test_a_silent_video_needs_no_transcription(cfg, tmp_paths, tmp_path, monkeypatch):
    monkeypatch.setattr(transcribe, "load_model", lambda cfg: pytest.fail("no sound, no model"))
    p = references.profile(_video(tmp_path / "a.mp4", sound=False), cfg)
    assert (p["words_per_minute"], p["hook"], p["text"]) == (0, "", "")


@needs_ffmpeg
def test_command_prints_json_or_fails_with_a_reason(cfg, tmp_path, monkeypatch, capsys):
    config = tmp_path / "config.json"
    folders = {k: k for k in ("data", "output", "logs", "assets", "models")}
    config.write_text(json.dumps({**cfg, "paths": folders}), encoding="utf-8")
    video = _video(tmp_path / "a.mp4", sound=False)
    assert cli.main(["reference", "--config", str(config), "--video", str(video)]) == 0
    assert json.loads(capsys.readouterr().out)["duration_s"] == pytest.approx(3, abs=0.1)

    (tmp_path / "b.mp4").write_text("no video")
    assert cli.main(["reference", "--config", str(config), "--video", str(tmp_path / "b.mp4")]) == 2
    out = capsys.readouterr()
    assert out.out == "" and "could not analyse the video" in out.err

    monkeypatch.setattr(references, "MAX_SECONDS", 2)
    assert cli.main(["reference", "--config", str(config), "--video", str(video)]) == 2
