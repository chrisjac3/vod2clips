"""--json mode (#9): stdout carries only schema-valid events, cancel stops at a safe point."""

import io
import json
import math
import shutil
import sys
import threading
from pathlib import Path

import jsonschema
import numpy as np
import pytest

from vod2clips_core import (
    analyze,
    assets,
    events,
    highlights,
    main,
    proxy,
    render,
    resolve_export,
    transcribe,
    twitch,
    util,
)
from vod2clips_core.__main__ import main as cli

SCHEMA = json.loads(
    (Path(__file__).resolve().parents[2] / "protocol" / "v1" / "events.schema.json").read_text(
        encoding="utf-8"
    )
)
VALIDATOR = jsonschema.Draft202012Validator(
    SCHEMA, format_checker=jsonschema.Draft202012Validator.FORMAT_CHECKER
)
VOD = "1234567890"


def parse(out: str) -> list[dict]:
    lines = out.splitlines()
    evs = [json.loads(line) for line in lines]  # fails on any non-JSON line
    for e in evs:
        VALIDATOR.validate(e)
    return evs


def kinds(evs: list[dict]) -> list[str]:
    return [
        f"{e['type']}:{e['name']}:{e['state']}" if e["type"] == "stage" else e["type"]
        for e in evs
        if e["type"] not in ("log", "progress")
    ]


@pytest.fixture
def config(tmp_path, cfg):
    cfg = dict(
        cfg,
        clips_per_vod=2,
        clips_max_per_vod=2,
        resolve_export={"enabled": False},
        keep_vod=True,
        download_audio_only=False,
        parallel_renders=1,  # fixed event order; parallel rendering has its own test
    )
    cfg["paths"] = {
        "data": "data",
        "output": "output",
        "logs": "logs",
        "assets": "assets",
        "models": "models",
    }
    f = tmp_path / "config.json"
    f.write_text(json.dumps(cfg), encoding="utf-8")
    return f


@pytest.fixture
def fake_pipeline(monkeypatch, tmp_path):
    """Replaces network, ffmpeg, Whisper and claude; everything else runs for real."""
    monkeypatch.setattr(transcribe, "cuda_available", lambda: False)
    monkeypatch.setattr(twitch, "download_chat", lambda vid, out: out.write_text("[]", encoding="utf-8"))
    monkeypatch.setattr(twitch, "download_video", lambda vid, out, q, t: out.write_bytes(b"video"))
    monkeypatch.setattr(analyze, "extract_audio", lambda video, wav: None)
    monkeypatch.setattr(analyze, "load_wav", lambda wav: np.zeros(60 * analyze.SR, dtype=np.int16))
    monkeypatch.setattr(analyze, "load_chat", lambda f: [])
    words = [{"start": float(t), "end": t + 0.4, "word": f" w{t}"} for t in range(1, 59)]
    data = tmp_path / "data" / VOD
    data.mkdir(parents=True)
    (data / "transcript.json").write_text(
        json.dumps(
            {
                "full": True,
                "spans": [[0, 60]],
                "segments": [{"start": 1, "end": 59, "text": "x", "words": words}],
            }
        ),
        encoding="utf-8",
    )

    def ask_claude(cfg, prompt_input, vod_id=""):
        highlights.record_usage(
            {"usage": {"input_tokens": 5, "output_tokens": 9}, "total_cost_usd": 0.01, "duration_ms": 2000},
            vod_id,
            "sonnet",
        )
        return [
            {"start": "0:00:05", "end": "0:00:25", "title": "first", "overlay": "HOOK ONE", "caption": "c1"},
            {"start": "0:00:30", "end": "0:00:50", "title": "second", "overlay": "HOOK TWO", "caption": "c2"},
        ]

    rendered = []

    def render_clip(video, clip, words, out, work, cfg, segments=None, *, progress=None):
        for pct in (0, 50, 100):
            progress(pct)
        out.write_bytes(b"mp4")
        rendered.append(out.name)
        return [{"start": 0.0, "end": clip["end"] - clip["start"], "layout": "blur", "params": {}}]

    monkeypatch.setattr(highlights, "ask_claude", ask_claude)
    monkeypatch.setattr(render, "render_clip", render_clip)
    monkeypatch.setattr(render, "add_music", lambda clean, clip, out, cfg: False)
    return rendered


def test_full_run_emits_ordered_valid_events(config, fake_pipeline, capsys):
    assert cli(["run", "--config", str(config), "--vod", VOD, "--json"]) == 0
    evs = parse(capsys.readouterr().out)
    assert kinds(evs) == [
        "hello",
        "stage:download:start",
        "stage:download:end",
        "stage:audio:start",
        "stage:audio:end",
        "stage:transcribe:skip",
        "stage:select:start",
        "usage",
        "stage:select:end",
        "stage:render:start",
        "clip_done",
        "clip_done",
        "stage:render:end",
        "stage:cleanup:start",
        "stage:cleanup:end",
        "vod_done",
        "done",
    ]
    clips = [e for e in evs if e["type"] == "clip_done"]
    assert [c["hook"] for c in clips] == ["HOOK ONE", "HOOK TWO"]
    assert all(Path(f).is_absolute() and Path(f).exists() for c in clips for f in c["files"])
    render_pct = [e["pct"] for e in evs if e["type"] == "progress" and e["stage"] == "render"]
    assert render_pct[0] == 0 and render_pct[-1] == 100 and render_pct == sorted(render_pct)
    assert all(e["vod"] == VOD for e in evs if e["type"] in ("stage", "clip_done", "usage", "vod_done"))
    assert evs[-1] == {**evs[-1], "exit_code": 0, "summary": "1 VOD(s), 2 clip(s)"}
    assert any(e["type"] == "log" and "Done: 2 clips" in e["msg"] for e in evs)


def test_cancel_stops_between_clips_and_keeps_the_vod_open(config, fake_pipeline, capsys, monkeypatch):
    original = render.render_clip

    def cancel_after_first(*a, **kw):
        result = original(*a, **kw)
        events.current().cancel_requested.set()
        return result

    monkeypatch.setattr(render, "render_clip", cancel_after_first)
    assert cli(["run", "--config", str(config), "--vod", VOD, "--json"]) == main.EXIT_CANCELLED
    evs = parse(capsys.readouterr().out)
    assert kinds(evs)[-3:] == ["stage:render:start", "clip_done", "done"]
    assert evs[-1]["exit_code"] == 130 and evs[-1]["summary"].startswith("cancelled")
    assert fake_pipeline == ["01_first.mp4"]
    assert not (config.parent / "data" / "state.json").exists()  # resumes next time
    assert (config.parent / "data" / VOD / "selection.json").exists()


def test_two_clips_render_at_once(config, fake_pipeline, capsys, monkeypatch):
    cfg = json.loads(config.read_text(encoding="utf-8"))
    config.write_text(json.dumps(dict(cfg, parallel_renders=2)), encoding="utf-8")
    both_running = threading.Barrier(2, timeout=5)  # times out unless both clips render together
    original = render.render_clip

    def together(*a, **kw):
        both_running.wait()
        return original(*a, **kw)

    monkeypatch.setattr(render, "render_clip", together)
    assert cli(["run", "--config", str(config), "--vod", VOD, "--json"]) == 0
    evs = parse(capsys.readouterr().out)
    assert sorted(e["index"] for e in evs if e["type"] == "clip_done") == [1, 2]
    assert sorted(fake_pipeline) == ["01_first.mp4", "02_second.mp4"]
    captions = (next((config.parent / "output").iterdir()) / "captions.md").read_text(encoding="utf-8")
    assert captions.index("01_first") < captions.index("02_second")  # notes keep the clip order


def test_select_only_stops_before_rendering_and_keeps_the_vod_open(config, fake_pipeline, capsys):
    assert cli(["run", "--config", str(config), "--vod", VOD, "--select-only", "--json"]) == 0
    evs = parse(capsys.readouterr().out)
    assert kinds(evs)[-4:] == ["usage", "stage:select:end", "selection_ready", "done"]
    ready = next(e for e in evs if e["type"] == "selection_ready")
    assert ready["clips"] == 2 and ready["vod"] == VOD
    assert fake_pipeline == []
    assert (config.parent / "data" / VOD / "selection.json").exists()
    assert not (config.parent / "data" / "state.json").exists()  # not done until rendered


def test_one_clip_is_rendered_again_with_edited_subtitles(config, fake_pipeline, capsys, monkeypatch):
    assert cli(["run", "--config", str(config), "--vod", VOD, "--json"]) == 0
    capsys.readouterr()
    out_dir = next((config.parent / "output").iterdir())
    sel_file = config.parent / "data" / VOD / "selection.json"
    clips = json.loads(sel_file.read_text(encoding="utf-8"))
    edited = [{"start": 31.0, "end": 31.5, "word": " EDITED"}]
    clips[1]["words"] = edited
    clips[1]["overlay"] = "NEW HOOK"
    sel_file.write_text(json.dumps(clips), encoding="utf-8")
    fake_pipeline.clear()
    seen = []
    original = render.render_clip

    def spy(video, clip, words, *a, **kw):
        seen.append(words)
        return original(video, clip, words, *a, **kw)

    monkeypatch.setattr(render, "render_clip", spy)
    # Another day: the existing output folder is reused.
    monkeypatch.setattr(main.time, "strftime", lambda fmt: "2099-01-01")

    assert cli(["run", "--config", str(config), "--vod", VOD, "--clips", "2", "--json"]) == 0
    evs = parse(capsys.readouterr().out)
    assert [e["index"] for e in evs if e["type"] == "clip_done"] == [2]
    assert next(e for e in evs if e["type"] == "clip_done")["hook"] == "NEW HOOK"
    assert fake_pipeline == ["02_second.mp4"]
    assert seen == [edited]
    assert next(e for e in evs if e["type"] == "vod_done")["out_dir"] == str(out_dir.resolve())
    assert sorted(p.name for p in (config.parent / "output").iterdir()) == [out_dir.name]
    notes = (out_dir / "captions.md").read_text(encoding="utf-8")
    assert "01_first.mp4" in notes and "02_second.mp4" in notes


def test_a_clip_rendered_again_leaves_the_others_in_the_resolve_index(config, fake_pipeline, monkeypatch):
    """#407: the index lists every clip of the VOD, "latest" only the one just rendered."""
    cfg = json.loads(config.read_text(encoding="utf-8"))
    config.write_text(json.dumps({**cfg, "resolve_export": {"enabled": True}}), encoding="utf-8")

    def export_clip(video, clip, words, segments, pkg, *a, **kw):
        pkg.mkdir(parents=True, exist_ok=True)
        (pkg / "clip.lua").write_text("return {}\n", encoding="utf-8")
        return pkg

    monkeypatch.setattr(resolve_export, "export_clip", export_clip)
    monkeypatch.setattr(resolve_export, "install_script", lambda: None)
    monkeypatch.setattr(resolve_export, "_script_file", lambda: None)
    assert cli(["run", "--config", str(config), "--vod", VOD, "--json"]) == 0
    sel_file = config.parent / "data" / VOD / "selection.json"
    clips = json.loads(sel_file.read_text(encoding="utf-8"))
    clips[1].update(title="renamed", overlay="NEW HOOK")
    sel_file.write_text(json.dumps(clips), encoding="utf-8")
    assert cli(["run", "--config", str(config), "--vod", VOD, "--clips", "2", "--json"]) == 0

    output = config.parent / "output"
    resolve_dir = next(output.glob(f"*_{VOD}")) / "resolve"

    def listed(name: str) -> list[str]:
        text = (resolve_dir / name).read_text(encoding="utf-8")
        return [n for n in ("01_first", "02_second", "02_renamed") if n in text]

    assert listed("index.lua") == ["01_first", "02_renamed"]
    assert listed("latest.lua") == ["02_renamed"]
    assert str((resolve_dir / "latest.lua").resolve()) in (output / "resolve_latest.lua").read_text(
        encoding="utf-8"
    )


def test_the_ai_edits_only_the_asked_clip(config, fake_pipeline, capsys, monkeypatch):
    """ADR 0013: an extra version; the selection and the rendered clips stay as they are."""
    assert cli(["run", "--config", str(config), "--vod", VOD, "--json"]) == 0
    files = {e["index"]: e["files"] for e in parse(capsys.readouterr().out) if e["type"] == "clip_done"}
    sel_file = config.parent / "data" / VOD / "selection.json"
    selection = sel_file.read_bytes()
    fake_pipeline.clear()
    made = []

    def make(source, clip, words, chat, out, work, cfg, vod_id, progress):
        made.append((clip["start"], clip["end"], out.parent.name, out.name, vod_id))

    monkeypatch.setattr(main.ai_cut_render, "make", make)
    assert cli(["run", "--config", str(config), "--vod", VOD, "--clips", "2", "--ai-cut", "--json"]) == 0
    evs = parse(capsys.readouterr().out)
    clip = json.loads(selection)[1]
    assert made == [(clip["start"], clip["end"], "ki_schnitt", "02_second.mp4", VOD)]
    assert [(e["index"], e["files"]) for e in evs if e["type"] == "clip_done"] == [(2, files[2])]
    assert fake_pipeline == []
    assert sel_file.read_bytes() == selection


def test_unknown_clip_numbers_fail_the_vod(config, fake_pipeline, capsys):
    assert cli(["run", "--config", str(config), "--vod", VOD, "--clips", "3", "--json"]) == 1
    evs = parse(capsys.readouterr().out)
    err = next(e for e in evs if e["type"] == "error")
    assert err["code"] == "vod_failed" and "no clip [3]" in err["msg"]
    assert fake_pipeline == []


@pytest.mark.parametrize(
    "args",
    [["--clips", "1"], ["--select-only"], ["--vod", VOD, "--clips", "0"], ["--vod", VOD, "--clips", "x"]],
)
def test_review_arguments_are_checked(config, args):
    with pytest.raises(SystemExit) as exc:
        cli(["run", "--config", str(config), *args])
    assert exc.value.code == 2


def test_claude_failure_becomes_a_retryable_error(config, fake_pipeline, capsys, monkeypatch):
    def fail(*a, **kw):
        raise RuntimeError("usage limit reached")

    monkeypatch.setattr(highlights, "ask_claude", fail)
    assert cli(["run", "--config", str(config), "--vod", VOD, "--json"]) == 1
    evs = parse(capsys.readouterr().out)
    err = next(e for e in evs if e["type"] == "error")
    assert err["code"] == "claude_unavailable" and err["retryable"] and err["vod"] == VOD
    assert evs[-1]["type"] == "done" and evs[-1]["exit_code"] == 1


def test_unknown_channel(config, capsys, monkeypatch):
    monkeypatch.setattr(transcribe, "cuda_available", lambda: False)

    def no_channel(channel, limit):
        raise RuntimeError("404")

    monkeypatch.setattr(twitch, "list_vods", no_channel)
    assert cli(["run", "--config", str(config), "--json"]) == 2
    evs = parse(capsys.readouterr().out)
    assert kinds(evs) == ["hello", "stage:list:start", "error", "done"]
    err = next(e for e in evs if e["type"] == "error")
    assert err["code"] == "channel_not_found" and not err["retryable"]


def test_stray_prints_go_to_stderr(config, fake_pipeline, capsys, monkeypatch):
    monkeypatch.setattr(analyze, "extract_audio", lambda video, wav: print("library noise"))
    cli(["run", "--config", str(config), "--vod", VOD, "--json"])
    out, err = capsys.readouterr()
    parse(out)
    assert "library noise" in err


def test_without_json_logs_for_humans(config, fake_pipeline, capsys):
    assert cli(["run", "--config", str(config), "--vod", VOD]) == 0
    out = capsys.readouterr().out
    assert "Done: 2 clips" in out and not out.lstrip().startswith("{")
    assert '"type"' not in out


def test_cancel_listener_reads_commands():
    em = events.Emitter(io.StringIO())
    em.listen_for_cancel(io.StringIO("status\ncancel\n")).join(timeout=5)
    assert em.cancel_requested.is_set()
    with pytest.raises(events.Cancelled):
        em.check_cancel()


def test_download_progress_from_status_lines(tmp_path):
    out = io.StringIO()
    events.use(events.Emitter(out, clock=iter(range(0, 100, 1)).__next__))
    script = (
        "import sys\n"
        "lines = ('[STATUS] - Downloading 50% [2/4]\\r', '[STATUS] - Downloading 100% [2/4]\\n', 'ok\\n')\n"
        "for s in lines:\n"
        "    sys.stdout.write(s); sys.stdout.flush()\n"
    )
    try:
        twitch._download_with_progress(VOD, [sys.executable, "-c", script], tmp_path)
    finally:
        events.use(events.Emitter(enabled=False))
    evs = parse(out.getvalue())
    assert [round(e["pct"], 2) for e in evs] == [37.5, 50.0]
    assert all(e["stage"] == "download" for e in evs)


def test_download_time_left_comes_from_the_recent_rate(tmp_path):
    # 10 % after a 60 s start, then 10 % every 10 s: 40 s left at 60 %, not the 80 s an
    # estimate from the step start would give (#170).
    out = io.StringIO()
    events.use(events.Emitter(out, clock=iter(range(0, 100, 1)).__next__))
    times = iter([0, 60, 70, 80, 90, 100, 110, 120])
    pcts = [0, 10, 20, 30, 40, 50, 60, 70]
    script = (
        "import sys\n"
        f"for p in {pcts}:\n"
        "    sys.stdout.write(f'[STATUS] - Downloading {p}%\\r'); sys.stdout.flush()\n"
    )
    try:
        twitch._download_with_progress(VOD, [sys.executable, "-c", script], tmp_path, clock=times.__next__)
    finally:
        events.use(events.Emitter(enabled=False))
    evs = parse(out.getvalue())
    eta = {round(e["pct"]): e.get("eta_s") for e in evs}
    assert eta[0] is None, "no estimate before there is a rate"
    assert eta[60] == pytest.approx(40)
    assert eta[70] == pytest.approx(30)


@pytest.mark.skipif(shutil.which("ffmpeg") is None, reason="ffmpeg not on PATH")
def test_ffmpeg_progress(tmp_path):
    seen = []
    util.run_ffmpeg(
        [
            "ffmpeg",
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x240:rate=10:duration=3",
            "-c:v",
            "mpeg4",
            str(tmp_path / "x.mp4"),
        ],
        3.2,  # ffmpeg stops a little before the expected end
        seen.append,
    )
    assert seen and seen[-1] == 100 and seen == sorted(seen)
    with pytest.raises(RuntimeError, match="ffmpeg"):
        util.run_ffmpeg(
            ["ffmpeg", "-v", "error", "-i", str(tmp_path / "missing.mp4"), "-f", "null", "-"], 1, seen.append
        )


def test_children_do_not_inherit_stdin(monkeypatch):
    """In --json mode stdin is the app's command pipe; ffmpeg blocked on it (found by the E2E test)."""
    seen = {}

    def fake_run(cmd, **kw):
        seen.update(kw)
        return __import__("subprocess").CompletedProcess(cmd, 0, "", "")

    monkeypatch.setattr(util.subprocess, "run", fake_run)
    util.run(["tool"])
    assert seen["stdin"] is util.subprocess.DEVNULL
    seen.clear()
    util.run(["tool"], input="data")
    assert "stdin" not in seen


def test_replacements_fix_the_cached_transcript(tmp_path, cfg, fake_pipeline):
    cfg = dict(
        cfg,
        clips_per_vod=2,
        clips_max_per_vod=2,
        resolve_export={"enabled": False},
        keep_vod=True,
        download_audio_only=False,
    )
    cfg["transcribe"] = {"replacements": ["w5 = five"]}
    cfg["paths"] = {
        "data": "data",
        "output": "output",
        "logs": "logs",
        "assets": "assets",
        "models": "models",
    }
    f = tmp_path / "config.json"
    f.write_text(json.dumps(cfg), encoding="utf-8")
    assert cli(["run", "--config", str(f), "--vod", VOD, "--json"]) == 0
    tr = json.loads((tmp_path / "data" / VOD / "transcript.json").read_text(encoding="utf-8"))
    words = [w["word"] for w in tr["segments"][0]["words"]]
    assert " five" in words and " w5" not in words and " w50" in words


def _stored(tmp_path):
    return json.loads((tmp_path / "data" / VOD / "transcript.json").read_text(encoding="utf-8"))


def _shown(tmp_path):
    return [w["word"] for s in _stored(tmp_path)["segments"] for w in s["words"]]


def test_a_rule_that_contains_its_wrong_word_is_applied_once(tmp_path, config, fake_pipeline):
    def run(*rules):
        cfg = json.loads(config.read_text(encoding="utf-8"))
        cfg["transcribe"] = {"replacements": list(rules)}
        config.write_text(json.dumps(cfg), encoding="utf-8")
        assert cli(["run", "--config", str(config), "--vod", VOD, "--json"]) == 0
        return _shown(tmp_path)

    assert " w5 Meier" in run("w5 = w5 Meier")
    assert " w5 Meier" in run("w5 = w5 Meier"), "run 2 must not add another word (#497)"
    # A rule changed or removed later starts from what was heard
    words = run("w5 = five")
    assert " five" in words and " w5 Meier" not in words
    assert " w5" in run()


def test_second_pass_transcribes_the_chosen_clips_once(tmp_path, cfg, fake_pipeline, monkeypatch):
    cfg = dict(
        cfg,
        clips_per_vod=2,
        clips_max_per_vod=2,
        resolve_export={"enabled": False},
        keep_vod=True,
        download_audio_only=False,
    )
    cfg["transcribe"] = {"second_pass": True, "replacements": ["better = best"]}
    cfg["paths"] = {
        "data": "data",
        "output": "output",
        "logs": "logs",
        "assets": "assets",
        "models": "models",
    }
    f = tmp_path / "config.json"
    f.write_text(json.dumps(cfg), encoding="utf-8")
    loaded = []

    class Model:
        def transcribe(self, audio, **kwargs):
            n = len(audio) // analyze.SR
            Seg = type("Seg", (), {})
            seg = Seg()
            seg.start, seg.end, seg.text = 0.0, float(n), "better"
            W = type("W", (), {})
            w = W()
            w.start, w.end, w.word = 1.0, 1.5, " better"
            seg.words = [w]
            return [seg], None

    def load_model(c, cpu_model=None):
        loaded.append(cpu_model)
        return Model(), "cpu", cpu_model

    monkeypatch.setattr(transcribe, "load_model", load_model)
    assert cli(["run", "--config", str(f), "--vod", VOD, "--select-only", "--json"]) == 0
    tr_file = tmp_path / "data" / VOD / "transcript.json"
    tr = json.loads(tr_file.read_text(encoding="utf-8"))
    assert loaded == [cfg["whisper_model"]]
    assert tr["refined"] == [[3, 27], [28, 52]]
    words = [w["word"] for s in tr["segments"] for w in s["words"]]
    assert words.count(" best") == 2
    assert " w10" not in words and " w2" in words and " w27" in words and " w55" in words
    # The full render afterwards does not transcribe again
    assert cli(["run", "--config", str(f), "--vod", VOD, "--json"]) == 0
    assert loaded == [cfg["whisper_model"]]
    # What was heard stays with the corrected words
    assert [w["heard"] for s in _stored(tmp_path)["segments"] for w in s["words"] if "heard" in w] == [
        " better",
        " better",
    ]


def test_a_deleted_vod_is_rendered_again_from_a_section(config, fake_pipeline, capsys, monkeypatch):
    assert cli(["run", "--config", str(config), "--vod", VOD, "--json"]) == 0
    capsys.readouterr()
    data = config.parent / "data" / VOD
    (data / "vod.mp4").unlink()  # as after a run with keep_vod = false
    clips = json.loads((data / "selection.json").read_text(encoding="utf-8"))
    clips[1]["start"], clips[1]["end"] = 30.0, 52.0  # extended in the app
    (data / "selection.json").write_text(json.dumps(clips), encoding="utf-8")

    def full_download(*a):
        raise AssertionError("the whole VOD must not be downloaded")

    sections = []

    def download_section(vid, out, start, end, q, t):
        sections.append((start, end))
        out.write_bytes(b"section")

    seen = []

    def spy(video, clip, words, out, *a, **kw):
        seen.append((video.parent.name, clip["start"], clip["end"], words[0]["start"]))
        out.write_bytes(b"mp4")
        return [{"start": 0.0, "end": clip["end"] - clip["start"], "layout": "blur", "params": {}}]

    monkeypatch.setattr(twitch, "download_video", full_download)
    monkeypatch.setattr(twitch, "download_section", download_section)
    monkeypatch.setattr(render, "render_clip", spy)

    assert cli(["run", "--config", str(config), "--vod", VOD, "--clips", "2", "--json"]) == 0
    evs = parse(capsys.readouterr().out)
    assert sections == [(28, 54)]
    # Section timeline: the clip starts 2 s in, words move along
    assert seen == [("sections", 2.0, 24.0, 1.0)]
    done = next(e for e in evs if e["type"] == "clip_done")
    assert (done["index"], done["start"], done["end"]) == (2, 30.0, 52.0)
    assert not (data / "sections").exists()


def test_audio_only_downloads_the_sound_and_renders_from_sections(config, fake_pipeline, capsys, monkeypatch):
    """#160: no full video; analysis on the audio rendition, every clip from its own section."""
    cfg = json.loads(config.read_text(encoding="utf-8"))
    config.write_text(json.dumps(dict(cfg, download_audio_only=True, keep_vod=False)), encoding="utf-8")
    data = config.parent / "data" / VOD
    downloads, extracted, sections, seen = [], [], [], []

    def download_video(vid, out, quality, threads):
        downloads.append((out.name, quality))
        out.write_bytes(b"audio")

    def download_section(vid, out, start, end, quality, threads):
        sections.append((start, end, quality))
        out.write_bytes(b"section")

    def spy(video, clip, words, out, *a, **kw):
        seen.append((video.parent.name, clip["start"]))
        out.write_bytes(b"mp4")
        return [{"start": 0.0, "end": clip["end"] - clip["start"], "layout": "blur", "params": {}}]

    monkeypatch.setattr(twitch, "download_video", download_video)
    monkeypatch.setattr(twitch, "download_section", download_section)
    monkeypatch.setattr(analyze, "extract_audio", lambda src, wav: extracted.append(src.name))
    monkeypatch.setattr(render, "render_clip", spy)

    assert cli(["run", "--config", str(config), "--vod", VOD, "--json"]) == 0
    evs = parse(capsys.readouterr().out)
    assert downloads == [("audio.m4a", twitch.AUDIO_QUALITY)]
    assert extracted == ["audio.m4a"]
    clips = json.loads((data / "selection.json").read_text(encoding="utf-8"))
    margin = main.SECTION_MARGIN
    assert sections == [
        (int(c["start"]) - margin, math.ceil(c["end"]) + margin, cfg["quality"]) for c in clips
    ]
    assert [name for name, _ in seen] == ["sections", "sections"]
    assert [start for _, start in seen] == [pytest.approx(c["start"] % 1 + margin) for c in clips]
    assert [e["index"] for e in evs if e["type"] == "clip_done"] == [1, 2]
    assert not (data / "vod.mp4").exists()
    assert not (data / "audio.m4a").exists(), "deleted with keep_vod = false"
    assert (data / "selection.json").exists() and (data / "transcript.json").exists()


def test_the_next_section_downloads_while_a_clip_renders(config, fake_pipeline, capsys, monkeypatch):
    """#369: and the editor previews come after the last finished clip."""
    cfg = json.loads(config.read_text(encoding="utf-8"))
    config.write_text(json.dumps(dict(cfg, download_audio_only=True, parallel_renders=1)), encoding="utf-8")
    order, second = [], threading.Event()

    def download_section(vid, out, start, end, quality, threads):
        order.append(f"section {out.name[:2]}")
        out.write_bytes(b"section")
        if out.name.startswith("02"):
            second.set()

    def spy(video, clip, words, out, *a, **kw):
        assert second.wait(5), "the second section must not wait for the first clip"
        order.append(f"render {video.name[:2]}")
        out.write_bytes(b"mp4")
        return [{"start": 0.0, "end": clip["end"] - clip["start"], "layout": "blur", "params": {}}]

    monkeypatch.setattr(twitch, "download_video", lambda vid, out, q, t: out.write_bytes(b"audio"))
    monkeypatch.setattr(twitch, "download_section", download_section)
    monkeypatch.setattr(render, "render_clip", spy)
    monkeypatch.setattr(proxy, "make", lambda vid, d, number, *a: order.append(f"preview {number}"))
    assert cli(["run", "--config", str(config), "--vod", VOD, "--json"]) == 0
    assert order == ["section 01", "section 02", "render 01", "render 02", "preview 1", "preview 2"]
    evs = parse(capsys.readouterr().out)
    pct = [e["pct"] for e in evs if e["type"] == "progress" and e["stage"] == "render"]
    assert pct == sorted(pct)


def test_a_full_video_from_an_earlier_run_is_used_with_audio_only(config, fake_pipeline, capsys, monkeypatch):
    cfg = json.loads(config.read_text(encoding="utf-8"))
    config.write_text(json.dumps(dict(cfg, download_audio_only=True)), encoding="utf-8")
    (config.parent / "data" / VOD / "vod.mp4").write_bytes(b"video")

    def no_download(*a):
        raise AssertionError("nothing to download")

    monkeypatch.setattr(twitch, "download_video", lambda vid, out, q, t: out.exists() or no_download())
    monkeypatch.setattr(twitch, "download_section", no_download)
    assert cli(["run", "--config", str(config), "--vod", VOD, "--json"]) == 0
    assert len(fake_pipeline) >= 2, "rendered from the full video, no section downloads"


def test_discarded_clips_are_kept_but_not_rendered(config, fake_pipeline, capsys):
    """#169: a clip discarded in the review stays in the selection, is skipped and not missed."""
    assert cli(["run", "--config", str(config), "--vod", VOD, "--select-only", "--json"]) == 0
    sel = config.parent / "data" / VOD / "selection.json"
    clips = json.loads(sel.read_text(encoding="utf-8"))
    clips[0]["discarded"] = True
    sel.write_text(json.dumps(clips), encoding="utf-8")
    capsys.readouterr()

    assert cli(["run", "--config", str(config), "--vod", VOD, "--json"]) == 0
    evs = parse(capsys.readouterr().out)
    assert fake_pipeline == ["02_second.mp4"]
    assert [e["index"] for e in evs if e["type"] == "clip_done"] == [2]
    assert any(e["type"] == "vod_done" for e in evs)
    done = next(e for e in evs if e["type"] == "vod_done")
    notes = (Path(done["out_dir"]) / "captions.md").read_text(encoding="utf-8")
    assert "second" in notes and "first" not in notes
    assert json.loads(sel.read_text(encoding="utf-8"))[0]["discarded"] is True

    # Asked for by number, a discarded clip is rendered after all
    assert cli(["run", "--config", str(config), "--vod", VOD, "--clips", "1", "--json"]) == 0
    assert fake_pipeline == ["02_second.mp4", "01_first.mp4"]


def test_review_previews_are_removed_after_the_render(config, fake_pipeline, capsys):
    preview = config.parent / "data" / VOD / "preview" / "01_2_28.mp4"
    preview.parent.mkdir(parents=True)
    preview.write_bytes(b"mp4")
    assert cli(["run", "--config", str(config), "--vod", VOD, "--json"]) == 0
    assert not preview.parent.exists()


def test_shift_moves_clip_and_nearby_words():
    words = [{"start": 1.0, "end": 1.4, "word": " a"}, {"start": 30.2, "end": 30.6, "word": " b"}]
    clip, moved = main.shift({"start": 30.0, "end": 40.0, "title": "t"}, words, 28)
    assert (clip["start"], clip["end"], clip["title"]) == (2.0, 12.0, "t")
    assert [(w["start"], w["word"]) for w in moved] == [(pytest.approx(2.2), " b")]


def test_a_deleted_vod_is_reviewed_again_without_a_download(config, fake_pipeline, capsys, monkeypatch):
    assert cli(["run", "--config", str(config), "--vod", VOD, "--json"]) == 0
    capsys.readouterr()
    (config.parent / "data" / VOD / "vod.mp4").unlink()  # as after a run with keep_vod = false

    def full_download(*a):
        raise AssertionError("the whole VOD must not be downloaded")

    monkeypatch.setattr(twitch, "download_video", full_download)
    assert cli(["run", "--config", str(config), "--vod", VOD, "--select-only", "--json"]) == 0
    evs = parse(capsys.readouterr().out)
    assert kinds(evs)[1:] == [
        "stage:download:start",
        "stage:download:end",
        "stage:audio:skip",
        "stage:transcribe:skip",
        "stage:select:skip",
        "selection_ready",
        "done",
    ]
    assert next(e for e in evs if e["type"] == "selection_ready")["clips"] == 2


def test_a_deleted_vod_is_rendered_from_sections_in_full(config, fake_pipeline, capsys, monkeypatch):
    assert cli(["run", "--config", str(config), "--vod", VOD, "--json"]) == 0
    capsys.readouterr()
    (config.parent / "data" / VOD / "vod.mp4").unlink()  # as after a run with keep_vod = false

    def full_download(*a):
        raise AssertionError("the whole VOD must not be downloaded")

    sections = []

    def download_section(vid, out, start, end, q, t):
        sections.append((start, end))
        out.write_bytes(b"section")

    monkeypatch.setattr(twitch, "download_video", full_download)
    monkeypatch.setattr(twitch, "download_section", download_section)
    assert cli(["run", "--config", str(config), "--vod", VOD, "--json"]) == 0
    evs = parse(capsys.readouterr().out)
    assert len(sections) == 2
    assert [e["index"] for e in evs if e["type"] == "clip_done"] == [1, 2]


def test_a_clip_das_said_in_the_vod_becomes_a_clip(config, fake_pipeline, capsys, monkeypatch):
    data = config.parent / "data" / VOD
    tr = json.loads((data / "transcript.json").read_text(encoding="utf-8"))
    tr["segments"][0]["words"][-3:] = [
        {"start": 56.0, "end": 56.3, "word": " Clip"},
        {"start": 56.4, "end": 56.7, "word": " das"},
        {"start": 57.0, "end": 57.3, "word": " haha"},
    ]
    (data / "transcript.json").write_text(json.dumps(tr), encoding="utf-8")
    prompts = []
    ask = highlights.ask_claude

    def spy(cfg, prompt_input, vod_id="", instruction=""):
        prompts.append(prompt_input)
        if instruction:  # it has no hook yet (#502)
            return [{"clip": 1, "overlay": "DAS WAR WAS", "title": "Lacher", "caption": "c"}]
        return ask(cfg, prompt_input, vod_id)

    monkeypatch.setattr(highlights, "ask_claude", spy)
    assert cli(["run", "--config", str(config), "--vod", VOD, "--select-only", "--json"]) == 0
    capsys.readouterr()
    assert '"clip das"' in prompts[0]
    assert len(prompts) == 2
    sel = json.loads((data / "selection.json").read_text(encoding="utf-8"))
    assert [c["title"] for c in sel] == ["Lacher", "first", "second"]
    assert [c["overlay"] for c in sel] == ["DAS WAR WAS", "HOOK ONE", "HOOK TWO"]
    assert (sel[0]["end"], sel[0]["reason"]) == (56.0, 'Streamer: "clip das"')


def test_what_only_the_ai_reads_does_not_render_the_video_again(cfg):
    c = {"start": 10.0, "end": 30.0, "overlay": "HOOK"}
    first = {**cfg, "learned": [], "viewer_clips": [{"offset": 5, "views": 3}], "references": []}
    later = {**cfg, "learned": [{"title": "a", "kept": True}], "viewer_clips": [], "references": [{"x": 1}]}
    assert main._video_key(c, first) == main._video_key(c, later)
    # The logo shows the channel's name
    named = {**cfg, "prompt": {**cfg.get("prompt", {}), "channel_name": "Someone"}}
    assert main._video_key(c, named) != main._video_key(c, cfg)


def test_clips_with_music_of_their_own_get_no_track(config, fake_pipeline, capsys, monkeypatch):
    """#238: in-game or stream music in the VOD means "No music" in the selection."""
    t = np.arange(60 * analyze.SR) / analyze.SR
    tone = sum(np.sin(2 * np.pi * f * t) for f in (220, 277, 330))
    monkeypatch.setattr(analyze, "load_wav", lambda wav: (tone / 3 * 0.3 * 32767).astype(np.int16))
    data = config.parent / "data" / VOD
    tr = json.loads((data / "transcript.json").read_text(encoding="utf-8"))
    tr["segments"][0]["words"] = tr["segments"][0]["words"][::6]  # room between the words
    (data / "transcript.json").write_text(json.dumps(tr), encoding="utf-8")
    assert cli(["run", "--config", str(config), "--vod", VOD, "--select-only", "--json"]) == 0
    capsys.readouterr()
    sel = json.loads((data / "selection.json").read_text(encoding="utf-8"))
    assert [(c["music"], c.get("no_music")) for c in sel] == [("", True), ("", True)]


def test_only_the_sound_is_mixed_again_when_only_music_or_effects_changed(
    config, fake_pipeline, capsys, monkeypatch
):
    """#223: no section download and no video render for a new track or effect."""
    mixed = []

    def add_music(clean, clip, out, cfg):
        mixed.append(
            (clip.get("music"), [x["at"] for x in clip.get("sfx_paths") or []], clip["end"] - clip["start"])
        )
        if not clip.get("music_path") and not clip.get("sfx_paths"):
            return False
        out.write_bytes(b"mixed")
        return True

    monkeypatch.setattr(render, "add_music", add_music)
    monkeypatch.setattr(highlights, "ensure_music", lambda clip, cfg: None)
    music = config.parent / "assets" / "music"
    music.mkdir(parents=True)
    (music / "calm.mp3").write_bytes(b"x")
    (config.parent / "assets" / "sfx").mkdir()
    (config.parent / "assets" / "sfx" / "boom.wav").write_bytes(b"x")
    monkeypatch.setattr(assets, "playable", lambda file: True)
    assert cli(["run", "--config", str(config), "--vod", VOD, "--json"]) == 0
    capsys.readouterr()
    out_dir = next((config.parent / "output").iterdir())
    sel_file = config.parent / "data" / VOD / "selection.json"

    def edit(**changes):
        clips = json.loads(sel_file.read_text(encoding="utf-8"))
        clips[0].update(changes)
        sel_file.write_text(json.dumps(clips), encoding="utf-8")
        fake_pipeline.clear()
        mixed.clear()
        assert cli(["run", "--config", str(config), "--vod", VOD, "--clips", "1", "--json"]) == 0
        return [e for e in parse(capsys.readouterr().out) if e["type"] == "clip_done"]

    rendered_length = mixed[0][2]
    done = edit(music="calm.mp3", sfx_paths=[{"file": "boom.wav", "at": 2.0}])
    assert fake_pipeline == []  # the video was not rendered again
    assert mixed == [("calm.mp3", [2.0], rendered_length)]
    assert (out_dir / "mit_musik" / "01_first.mp4").read_bytes() == b"mixed"
    assert len(done) == 1 and len(done[0]["files"]) == 2

    # The clip's own music loudness (#260) only mixes the sound again, too
    edit(music_lufs=-20)
    assert fake_pipeline == []
    assert len(mixed) == 1

    # So does where the track starts (#314)
    edit(music_offset=20)
    assert fake_pipeline == []
    assert len(mixed) == 1

    # "No music" and no effects: the version with music is removed, not left stale
    edit(music="", no_music=True, sfx_paths=[])
    assert fake_pipeline == [] and not (out_dir / "mit_musik" / "01_first.mp4").exists()

    # A new hook changes the picture: rendered again
    edit(overlay="NEW HOOK")
    assert fake_pipeline == ["01_first.mp4"]


def test_a_remix_keeps_the_effects_on_their_moment_after_a_cut_at_the_start(tmp_path, cfg, monkeypatch):
    seen = []
    monkeypatch.setattr(render, "add_music", lambda clean, clip, out, cfg: seen.append(clip) or True)
    cfg = dict(cfg, resolve_export={"enabled": False})
    clean, info = tmp_path / "clean.mp4", tmp_path / "info.json"
    clean.write_bytes(b"mp4")
    effects = [{"file": "cut.wav", "at": 1.0}, {"file": "boom.wav", "at": 5.0}, {"file": "x", "at": 19.0}]
    c = {"start": 10.0, "end": 30.0, "removed": [[10.0, 13.0], [28.0, 30.0]], "sfx_paths": effects}
    # What the full render does with the same clip
    _, rendered, _, pieces = main._apply_cuts(clean, c, [], None, set(), tmp_path, cfg)
    assert pieces is None
    key = main._video_key(c, cfg)
    util.write_json(info, {"key": key, "base_start": 10.0, "start": 13.0, "end": 28.0, "pieces": None})
    assert main._remix(c, key, info, clean, tmp_path / "out.mp4", cfg)
    assert seen[0]["sfx_paths"] == rendered["sfx_paths"] == [{"file": "boom.wav", "at": 2.0}]


def test_a_remix_puts_the_effects_on_the_cut_timeline(tmp_path, cfg, monkeypatch):
    seen = []
    monkeypatch.setattr(render, "add_music", lambda clean, clip, out, cfg: seen.append(clip) or True)
    cfg = dict(cfg, resolve_export={"enabled": False})
    clean, info = tmp_path / "clean.mp4", tmp_path / "info.json"
    clean.write_bytes(b"mp4")
    c = {
        "start": 10.0,
        "end": 30.0,
        "sfx_paths": [{"file": "boom.wav", "at": 12.0}, {"file": "x", "at": 7.0}],
    }
    key = main._video_key(c, cfg)
    util.write_json(
        info, {"key": key, "base_start": 10.0, "start": 0.0, "end": 15.0, "pieces": [[10, 15], [20, 30]]}
    )
    assert main._remix(c, key, info, clean, tmp_path / "out.mp4", cfg)
    # 22 s is 2 s into the second piece, after the 5 s first piece; 17 s lies in the cut
    assert seen[0]["sfx_paths"] == [{"file": "boom.wav", "at": 7.0}]
    assert (seen[0]["start"], seen[0]["end"]) == (0.0, 15)
    assert not main._remix(c, "other", info, clean, tmp_path / "out.mp4", cfg)
    assert not main._remix(c, key, info, tmp_path / "missing.mp4", tmp_path / "out.mp4", cfg)
    assert not main._remix(
        c, key, info, clean, tmp_path / "out.mp4", dict(cfg, resolve_export={"enabled": True})
    )


def test_rendered_clips_get_an_editor_proxy_that_the_cleanup_keeps(config, fake_pipeline, proxies, capsys):
    """#299: one proxy per rendered clip from the local video; ``proxy/`` survives the cleanup."""
    data = config.parent / "data" / VOD
    (data / "proxy").mkdir(parents=True, exist_ok=True)
    (data / "proxy" / "01_0_55.mp4").write_bytes(b"proxy")
    assert cli(["run", "--config", str(config), "--vod", VOD, "--json"]) == 0
    capsys.readouterr()
    assert proxies == [(1, data / "vod.mp4"), (2, data / "vod.mp4")]
    assert (data / "proxy" / "01_0_55.mp4").exists()


def test_no_editor_proxy_when_switched_off(config, fake_pipeline, proxies, capsys):
    cfg = json.loads(config.read_text(encoding="utf-8"))
    config.write_text(json.dumps(dict(cfg, keep_editor_previews=False)), encoding="utf-8")
    assert cli(["run", "--config", str(config), "--vod", VOD, "--json"]) == 0
    capsys.readouterr()
    assert proxies == []
