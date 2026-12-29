"""One clip by the AI from the user's own video (#473). Whisper and the AI are faked."""

import json
import shutil
import subprocess
from pathlib import Path

import numpy as np
import pytest

from vod2clips_core import ai_cut, analyze, facecam, highlights, own_cut, own_video, transcribe
from vod2clips_core.__main__ import main as cli

needs_ffmpeg = pytest.mark.skipif(shutil.which("ffmpeg") is None, reason="ffmpeg not on PATH")


@pytest.fixture
def run(tmp_path, cfg, monkeypatch, capsys):
    """Runs ``--cut-file`` on a test video; returns exit code, events and what the AI was asked."""
    cfg["paths"] = {k: str(tmp_path / k) for k in ("data", "output", "logs", "assets", "models")}
    cfg.update(encoder="libx264", clip_max_seconds=6, clip_min_seconds=3, camera={"source": "none"})
    config = tmp_path / "config.json"
    config.write_text(json.dumps(cfg), encoding="utf-8")
    words = [{"start": 1.0, "end": 1.4, "word": " Hallo"}, {"start": 2.0, "end": 2.4, "word": " Welt"}]
    asked = {}

    def ask(cfg, prompt, images, vod_id):
        asked.update(prompt=prompt, images=images)
        segments = [{"start": 0, "end": 3, "view": "game"}, {"start": 4, "end": 6}]
        return [{"hook": "PROFI", "caption": "Kurz #fail", "segments": segments}]

    monkeypatch.setattr(transcribe, "cuda_available", lambda: False)
    monkeypatch.setattr(transcribe, "load_model", lambda cfg, cpu_model=None: (object(), "cpu", "small"))
    monkeypatch.setattr(
        transcribe,
        "transcribe_spans",
        lambda *a, **k: [{"start": 1.0, "end": 2.4, "text": "Hallo Welt", "words": words}],
    )
    monkeypatch.setattr(ai_cut, "ask", ask)

    def call(size: str, seconds: int = 8, *options: str):
        src = tmp_path / "my raid.mp4"
        asked.clear()
        cmd = ["ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", f"testsrc2=s={size}:r=30:d={seconds}"]
        cmd += ["-f", "lavfi", "-i", f"sine=f=440:d={seconds}", "-c:v", "libx264", "-preset", "ultrafast"]
        subprocess.run([*cmd, "-pix_fmt", "yuv420p", "-c:a", "aac", str(src)], check=True)
        code = cli(
            ["run", "--config", str(config), "--cut-file", str(src), "--file-id", "c1", "--json", *options]
        )
        return code, [json.loads(line) for line in capsys.readouterr().out.splitlines()], asked

    return call


@needs_ffmpeg
@pytest.mark.parametrize("size", ["640x360", "360x640"])
def test_a_short_video_becomes_one_vertical_clip(run, size):
    code, evs, asked = run(size)
    assert code == 0, evs[-3:]
    done = next(e for e in evs if e["type"] == "clip_done")
    assert (done["title"], done["hook"], done["caption"]) == ("my raid", "PROFI", "Kurz #fail")
    out = Path(done["files"][0])
    assert (out.parent.name, out.name) == ("ohne_musik", "my_raid.mp4")
    probe = own_video.probe(out)
    assert (probe["width"], probe["height"]) == (1080, 1920)
    assert probe["duration"] == pytest.approx(5, abs=0.2) and done["end"] == pytest.approx(5)
    assert "at most 6 seconds" in asked["prompt"] or "hoechstens 6 Sekunden" in asked["prompt"]
    assert ("hochkant" in asked["prompt"] or "upright" in asked["prompt"]) == (size == "360x640")
    assert len(asked["images"]) == 1


@needs_ffmpeg
def test_the_users_prompts_reach_the_ai(run):
    code, _, asked = run("640x360", 8, "--ai-prompt=Nur der\nBosskampf {x}", "--ai-prompt=-kein Zoom")
    assert code == 0
    assert "- Nur der Bosskampf {x}\n- -kein Zoom\n" in asked["prompt"]


@pytest.mark.parametrize("options", [[], ["--cut-file", "a.mp4", "--file-id", "c1", "--ai-wish", "x"]])
def test_a_prompt_is_only_for_a_new_clip_from_a_video(options, capsys):
    with pytest.raises(SystemExit):
        cli(["run", "--config", "c.json", "--ai-prompt", "x", *options])
    assert "--ai-prompt needs --cut-file" in capsys.readouterr().err


@needs_ffmpeg
def test_the_clip_can_be_changed_by_hand(run, tmp_path):
    _, evs, _ = run("640x360")
    clean = Path(next(e for e in evs if e["type"] == "clip_done")["files"][0])
    kept = clean.parent.parent / "ki_schnitt" / "my_raid.json"
    stored = json.loads(kept.read_text(encoding="utf-8"))
    plan = stored["plan"]
    # Edited in the gallery meanwhile (#496); the app puts it into the kept plan
    kept.write_text(json.dumps({**stored, "plan": {**plan, "caption": "Meine\nCaption"}}), encoding="utf-8")
    plan["hook"], plan["segments"] = "NEU", plan["segments"][:1]
    changed = tmp_path / "plan.json"
    changed.write_text(json.dumps(plan), encoding="utf-8")
    code, evs, asked = run("640x360", 8, "--ai-plan", str(changed))
    done = next(e for e in evs if e["type"] == "clip_done")
    assert (code, done["hook"], done["caption"], asked) == (0, "NEU", "Meine\nCaption", {})
    assert done["files"] == [str(clean)] and done["end"] == pytest.approx(3)
    assert json.loads(kept.read_text(encoding="utf-8"))["plan"]["hook"] == "NEU"


def test_a_long_video_first_gets_a_passage(cfg, monkeypatch):
    seen = []

    def ask(cfg, prompt, name, instruction):
        seen.append(prompt)
        assert cfg["claude_model"] == "opus"
        return [{"start": "0:05:00", "end": "0:05:50"}]

    monkeypatch.setattr(highlights, "ask", ask)
    loud = np.zeros(1800, dtype=np.float32)
    segments = [{"start": 301.0, "end": 303.0, "text": "Oh nein"}]
    own = {**cfg, "ai": {"cut_model": "opus"}}
    assert own_cut.choose(segments, loud, 1800.0, own, "x") == (300.0, 350.0)
    assert "[00:05:01] Oh nein" in seen[0] or "[0:05:01] Oh nein" in seen[0]
    # The user's prompt already counts for the choice of the passage (#513), cut to its limit
    assert "\n- " not in seen[0].split("[")[0]
    own_cut.choose(segments, loud, 1800.0, {**own, "ai_prompts": ["Der Bosskampf", " ", "y" * 2000]}, "x")
    assert "\n- Der Bosskampf\n- " + "y" * ai_cut.MAX_WISH + "\n" in seen[1]
    monkeypatch.setattr(highlights, "ask", lambda *a, **k: ["nothing"])
    loud[900:910] = 30
    start, end = own_cut.choose(segments, loud, 1800.0, cfg, "x")
    assert start <= 900 < end and end - start == 60


@pytest.mark.parametrize(
    ("raw", "found"),
    [
        ([{"start": 10, "end": 12}], (10.0, 25.0)),
        ([{"start": 295, "end": 299}], (284.0 + 1, 300.0)),
        ([{"start": 10, "end": 290}], (10.0, 130.0)),
        ([{"start": 400, "end": 420}, {"start": 50, "end": 80}], (50.0, 80.0)),
        ([{"start": 9, "end": 3}, {}, "x"], None),
    ],
)
def test_a_passage_stays_inside_the_video(raw, found):
    assert own_cut.passage(raw, 300.0) == found


def test_without_a_graphics_card_a_long_video_is_transcribed_in_parts(cfg, tmp_path, monkeypatch):
    video = tmp_path / "a.mp4"
    video.touch()
    spans = []
    monkeypatch.setattr(transcribe, "transcribe_spans", lambda m, s, sp, *a: spans.append(sp) or [])
    loud = np.random.default_rng(1).normal(size=9000).astype(np.float32)
    for device in ("cpu", "cuda"):
        monkeypatch.setattr(transcribe, "load_model", lambda cfg, d=device: (object(), d, "m"))
        own_cut._transcript(video, None, loud, 9000.0, tmp_path / f"{device}.json", cfg)
    assert len(spans[0]) > 1 and spans[1] == [(0, 9001)]
    assert analyze.SR == 16000


@needs_ffmpeg
def test_the_size_of_a_turned_phone_video(tmp_path):
    lying, phone = tmp_path / "lying.mp4", tmp_path / "phone.mp4"
    cmd = ["ffmpeg", "-v", "error", "-f", "lavfi", "-i", "color=blue:s=640x360:d=1", str(lying)]
    subprocess.run(cmd, check=True)
    cmd = ["ffmpeg", "-v", "error", "-display_rotation", "90", "-i", str(lying), "-c", "copy", str(phone)]
    subprocess.run(cmd, check=True)
    assert facecam.probe_size(str(lying)) == (640, 360)
    assert facecam.probe_size(str(phone)) == (360, 640)
