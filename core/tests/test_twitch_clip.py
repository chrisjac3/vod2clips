"""A Twitch clip rendered as a vertical clip (#136): the clip is its own selection."""

import json
from pathlib import Path

import jsonschema
import numpy as np
import pytest

from vod2clips_core import ai_cut_render, analyze, highlights, render, transcribe, twitch, twitch_clip
from vod2clips_core.__main__ import main as cli

SCHEMA = json.loads(
    (Path(__file__).resolve().parents[2] / "protocol" / "v1" / "events.schema.json").read_text(
        encoding="utf-8"
    )
)
VALIDATOR = jsonschema.Draft202012Validator(
    SCHEMA, format_checker=jsonschema.Draft202012Validator.FORMAT_CHECKER
)
SLUG = "FunnyClipSlug-_Ab1"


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


@pytest.mark.parametrize(
    ("title", "hook", "name"),
    [
        ("Clip von someone ", "", f"clip_{SLUG}"),
        ("clip by someone", "", f"clip_{SLUG}"),
        ("", "", f"clip_{SLUG}"),
        (" Er trifft den Ball ", "Er trifft den Ball", "Er trifft den Ball"),
    ],
)
def test_selection_uses_a_real_title_as_hook(cfg, title, hook, name):
    c = twitch_clip.selection(SLUG, title, 31.0, cfg)
    assert (c["overlay"], c["caption"], c["title"]) == (hook, hook, name)
    assert (c["start"], c["end"]) == (0.0, 31.0)


def test_selection_is_capped_at_the_maximum_clip_length(cfg):
    c = twitch_clip.selection(SLUG, "", 59.5, dict(cfg, clip_max_seconds=45))
    assert c["end"] == 45
    assert c["source_seconds"] == 59.5


@pytest.fixture
def config(tmp_path, cfg):
    cfg = dict(cfg, resolve_export={"enabled": False}, cuts={"enabled": False})
    cfg["paths"] = {k: k for k in ("data", "output", "logs", "assets", "models")}
    f = tmp_path / "config.json"
    f.write_text(json.dumps(cfg), encoding="utf-8")
    return f


@pytest.fixture
def fake_clip(monkeypatch):
    """Replaces the download, ffmpeg, Whisper and the render; everything else runs for real."""
    calls = {"download": 0, "transcribe": 0, "render": []}

    def download_clip(slug, out):
        calls["download"] += 1
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_bytes(b"video")

    def transcribe_spans(model, samples, spans, language, hotwords=None):
        calls["transcribe"] += 1
        assert spans == [(0, 32)]
        words = [{"start": float(t), "end": t + 0.4, "word": f" w{t}"} for t in range(1, 30)]
        return [{"start": 1, "end": 30, "text": "x", "words": words}]

    def render_clip(video, clip, words, out, work, cfg, segments=None, *, progress=None):
        progress(50)
        out.write_bytes(b"mp4")
        calls["render"].append((out.parent.name, out.name, clip["start"], clip["end"], clip["overlay"]))
        return [{"start": 0.0, "end": clip["end"] - clip["start"], "layout": "blur", "params": {}}]

    monkeypatch.setattr(transcribe, "cuda_available", lambda: False)
    monkeypatch.setattr(twitch, "download_clip", download_clip)
    monkeypatch.setattr(analyze, "extract_audio", lambda video, wav: wav.write_bytes(b"wav"))
    monkeypatch.setattr(analyze, "load_wav", lambda wav: np.zeros(31 * analyze.SR, dtype=np.int16))
    monkeypatch.setattr(twitch_clip, "duration", lambda video: 31.0)
    monkeypatch.setattr(transcribe, "load_model", lambda cfg, cpu_model=None: (object(), "cpu", "small"))
    monkeypatch.setattr(transcribe, "transcribe_spans", transcribe_spans)
    monkeypatch.setattr(highlights, "ask_claude", lambda *a, **k: pytest.fail("no Claude selection"))
    monkeypatch.setattr(render, "render_clip", render_clip)
    monkeypatch.setattr(render, "add_music", lambda clean, clip, out, cfg: False)
    return calls


def test_a_twitch_clip_is_rendered_with_clip_events(config, fake_clip, tmp_path, capsys):
    args = ["run", "--config", str(config), "--twitch-clip", SLUG, "--title", "Big moment", "--json"]
    assert cli(args) == 0
    evs = parse(capsys.readouterr().out)
    assert kinds(evs) == [
        "hello",
        "stage:download:start",
        "stage:download:end",
        "stage:audio:start",
        "stage:audio:end",
        "stage:transcribe:start",
        "stage:transcribe:end",
        "stage:select:skip",
        "stage:render:start",
        "stage:render:end",
        "clip_done",
        "vod_done",
        "done",
    ]
    assert all("vod" not in e for e in evs)
    assert {e.get("clip") for e in evs if e["type"] not in ("hello", "log", "done")} == {SLUG}
    assert evs[0]["protocol_version"] == "1.2"
    done = next(e for e in evs if e["type"] == "clip_done")
    assert (done["index"], done["hook"], done["start"], done["end"]) == (1, "Big moment", 0.0, 31.0)
    assert [Path(f).name for f in done["files"]] == ["01_Big_moment.mp4"]
    out_dir = Path(next(e for e in evs if e["type"] == "vod_done")["out_dir"])
    assert out_dir.name.endswith(f"_clip_{SLUG}")
    assert fake_clip["render"] == [("ohne_musik", "01_Big_moment.mp4", 0.0, 31.0, "Big moment")]
    data = tmp_path / "data" / "clips" / SLUG
    assert json.loads((data / "selection.json").read_text(encoding="utf-8"))[0]["overlay"] == "Big moment"
    assert not (data / "audio.wav").exists() and not (data / "work").exists()

    # Again: the clip and its transcript are reused, the same output folder is replaced
    assert cli(args) == 0
    evs = parse(capsys.readouterr().out)
    assert "stage:transcribe:skip" in kinds(evs)
    assert fake_clip["transcribe"] == 1
    assert Path(next(e for e in evs if e["type"] == "vod_done")["out_dir"]) == out_dir


def test_a_title_may_look_like_an_option(config, fake_clip, capsys):
    # As the app passes it: one argument
    assert cli(["run", "--config", str(config), "--twitch-clip", SLUG, "--title=-_- wow", "--json"]) == 0
    done = next(e for e in parse(capsys.readouterr().out) if e["type"] == "clip_done")
    assert done["hook"] == "-_- wow"


def test_a_clip_without_a_title_gets_its_hook_from_the_ai(config, fake_clip, tmp_path, monkeypatch, capsys):
    asked = []

    def ask(cfg, prompt, vod_id=""):
        asked.append((cfg["clips_per_vod"], vod_id, "] x" in prompt))
        return [
            {
                "start": "00:00:03",
                "end": "00:00:09",
                "title": "Ball",
                "overlay": "ER TRIFFT",
                "caption": "Wow #fyp",
            }
        ]

    monkeypatch.setattr(highlights, "ask", ask)
    args = ["run", "--config", str(config), "--twitch-clip", SLUG, "--title", "Clip von someone", "--json"]
    assert cli(args) == 0
    evs = parse(capsys.readouterr().out)
    assert "stage:select:start" in kinds(evs) and "stage:select:end" in kinds(evs)
    assert asked == [(1, f"clip_{SLUG}", True)]
    done = next(e for e in evs if e["type"] == "clip_done")
    assert (done["hook"], done["caption"], done["start"], done["end"]) == ("ER TRIFFT", "Wow #fyp", 0.0, 31.0)
    assert fake_clip["render"][-1] == ("ohne_musik", "01_Ball.mp4", 0.0, 31.0, "ER TRIFFT")
    stored = json.loads((tmp_path / "data" / "clips" / SLUG / "selection.json").read_text(encoding="utf-8"))
    assert stored[0]["overlay"] == "ER TRIFFT"

    # Again: the stored selection is used, the AI is not asked a second time
    assert cli(args) == 0
    assert "stage:select:skip" in kinds(parse(capsys.readouterr().out))
    assert len(asked) == 1


def test_a_title_of_emojis_is_no_hook(config, fake_clip, monkeypatch, capsys):
    monkeypatch.setattr(highlights, "ask", lambda *a, **k: [{"overlay": "ER LACHT"}])
    title = "\U0001f602\U0001f602"
    assert cli(["run", "--config", str(config), "--twitch-clip", SLUG, "--title", title, "--json"]) == 0
    done = next(e for e in parse(capsys.readouterr().out) if e["type"] == "clip_done")
    assert done["hook"] == "ER LACHT"


def test_a_failed_hook_still_renders_the_clip(config, fake_clip, monkeypatch, capsys):
    def ask(cfg, prompt, vod_id=""):
        raise RuntimeError("not logged in")

    monkeypatch.setattr(highlights, "ask", ask)
    assert cli(["run", "--config", str(config), "--twitch-clip", SLUG, "--json"]) == 0
    evs = parse(capsys.readouterr().out)
    assert next(e for e in evs if e["type"] == "clip_done")["hook"] == ""
    assert fake_clip["render"][-1][-1] == ""


def test_a_clip_without_speech_does_not_ask_the_ai(config, fake_clip, monkeypatch, capsys):
    monkeypatch.setattr(highlights, "ask", lambda *a, **k: pytest.fail("nothing to write a hook from"))
    monkeypatch.setattr(
        transcribe, "transcribe_spans", lambda model, samples, spans, language, hotwords=None: []
    )
    assert cli(["run", "--config", str(config), "--twitch-clip", SLUG, "--json"]) == 0
    assert "stage:select:skip" in kinds(parse(capsys.readouterr().out))


def test_a_clip_shortened_in_the_app_is_rendered_with_its_edits(
    config, fake_clip, tmp_path, monkeypatch, capsys
):
    data = tmp_path / "data" / "clips" / SLUG
    data.mkdir(parents=True)
    words = [{"start": 6.0, "end": 6.5, "word": " edited"}]
    clip = twitch_clip.selection(SLUG, "Big moment", 31.0, {"clip_max_seconds": 60})
    (data / "selection.json").write_text(
        json.dumps([{**clip, "start": 5.0, "end": 40.0, "words": words}]), encoding="utf-8"
    )
    seen = []
    render_clip = render.render_clip

    def spy(video, clip, words, *a, **k):
        seen.append(words)
        return render_clip(video, clip, words, *a, **k)

    monkeypatch.setattr(render, "render_clip", spy)
    assert cli(["run", "--config", str(config), "--twitch-clip", SLUG, "--json"]) == 0
    evs = parse(capsys.readouterr().out)
    done = next(e for e in evs if e["type"] == "clip_done")
    # The end is kept inside the Twitch clip; the edited words are used
    assert (done["start"], done["end"]) == (5.0, 31.0)
    assert fake_clip["render"][-1][2:4] == (5.0, 31.0)
    assert seen == [words]
    stored = json.loads((data / "selection.json").read_text(encoding="utf-8"))[0]
    assert (stored["end"], stored["source_seconds"]) == (31.0, 31.0)


def test_a_failed_twitch_clip_reports_an_error(config, fake_clip, monkeypatch, capsys):
    def broken(slug, out):
        raise RuntimeError("clip not found")

    monkeypatch.setattr(twitch, "download_clip", broken)
    assert cli(["run", "--config", str(config), "--twitch-clip", SLUG, "--json"]) == 1
    evs = parse(capsys.readouterr().out)
    error = next(e for e in evs if e["type"] == "error")
    assert (error["code"], error["clip"]) == ("clip_failed", SLUG)
    assert "clip not found" in error["msg"]
    assert evs[-1]["type"] == "done" and "clip" not in evs[-1]


def test_twitch_clip_excludes_vod_options(config, capsys):
    with pytest.raises(SystemExit):
        cli(["run", "--config", str(config), "--twitch-clip", SLUG, "--vod", "1"])
    assert "--twitch-clip excludes" in capsys.readouterr().err


def test_the_ai_edit_is_an_extra_version(config, fake_clip, monkeypatch, capsys):
    """ADR 0013: only the new file is written; the gallery keeps both rendered versions."""
    base = ["run", "--config", str(config), "--twitch-clip", SLUG, "--title", "Big moment", "--json"]
    assert cli([*base, "--ai-cut"]) == 1
    assert "render the clip before" in capsys.readouterr().out
    assert cli(base) == 0
    before = next(e for e in parse(capsys.readouterr().out) if e["type"] == "clip_done")
    renders = list(fake_clip["render"])

    def make(source, clip, words, chat, out, work, cfg, vod_id, progress):
        assert (clip["start"], clip["end"], words[0]["word"]) == (0.0, 31.0, " w1")
        out.parent.mkdir()
        out.write_bytes(b"ai")

    monkeypatch.setattr(ai_cut_render, "make", make)
    assert cli([*base, "--ai-cut"]) == 0
    evs = parse(capsys.readouterr().out)
    done = next(e for e in evs if e["type"] == "clip_done")
    assert done["files"] == before["files"]
    edit = Path(done["files"][0]).parents[1] / "ki_schnitt" / "01_Big_moment.mp4"
    assert edit.read_bytes() == b"ai"
    assert fake_clip["render"] == renders
    assert kinds(evs)[-3:] == ["clip_done", "vod_done", "done"]
