"""The optional AI edit (ADR 0013). The AI is always faked."""

import json
import shutil
import subprocess
import time

import pytest

from vod2clips_core import ai_cut, ai_cut_render, highlights, main, references, render
from vod2clips_core.util import ffmpeg, ffprobe

needs_ffmpeg = pytest.mark.skipif(shutil.which("ffmpeg") is None, reason="ffmpeg not on PATH")

WORDS = [
    {"start": 1.0, "end": 1.4, "word": "Hallo"},
    {"start": 2.0, "end": 2.5, "word": "Mist"},
    {"start": 5.0, "end": 5.5, "word": "Ende"},
]
SPLIT = [{"start": 0.0, "end": 8.0, "layout": "split", "params": {"x": 1440, "y": 0, "w": 480, "h": 270}}]
SIZE = (1920, 1080)


def parse(*segments, longest=60, length=8.0, sounds=("boom.mp3",), **plan):
    return ai_cut.parse([{"segments": list(segments), **plan}], length, WORDS, sounds, longest)


def test_a_plan_is_reduced_to_known_values():
    plan = parse(
        {"start": -3, "end": 4, "view": "rm -rf", "speed": 99, "hold": -1, "effect": "x", "sound": "../a"},
        {"start": 4, "end": 99, "view": "split", "zoom": {"factor": 9, "x": 5}, "text": "a\n b", "run": "x"},
        {"start": float("nan"), "end": 5},
        {"start": 3, "end": 3.1},
        "text",
        hook="  EIN \n HOOK ",
        bleep=[1, 1, 99, -1, True, "2"],
    )
    first, second = plan["segments"]
    assert (first["start"], first["view"], first["speed"], first["hold"]) == (0, "auto", 4, 0)
    assert (first["effect"], first["sound"], first["zoom"]) == ("none", "", None)
    assert (second["end"], second["text"], second["zoom"]["factor"], second["zoom"]["x"]) == (8, "a b", 3, 1)
    assert "run" not in second
    assert (plan["hook"], plan["bleep"]) == ("EIN HOOK", [1])


def test_the_camera_in_the_full_frame_is_not_enlarged_further():
    zoom = {"part": "cam", "factor": 1.4}
    cam, split = parse(
        {"start": 0, "end": 4, "view": "cam", "zoom": zoom},
        {"start": 4, "end": 8, "view": "split", "zoom": zoom},
    )["segments"]
    assert cam["zoom"] is None and split["zoom"]["factor"] == 1.4


def test_a_cut_never_splits_a_word():
    seg = parse({"start": 1.2, "end": 5.2})["segments"][0]
    assert (seg["start"], seg["end"]) == pytest.approx((0.95, 5.55))


def test_a_word_at_a_direct_cut_comes_once():
    segs = parse({"start": 0, "end": 5.2}, {"start": 5.2, "end": 8}, {"start": 5.2, "end": 8})["segments"]
    assert [(s["start"], s["end"]) for s in segs] == [(0, 5.55), (5.55, 8), (4.95, 8)]


def test_a_plan_is_not_longer_than_allowed():
    plan = parse({"start": 0, "end": 4}, {"start": 0, "end": 4, "speed": 0.25}, longest=10)
    assert len(plan["segments"]) == 1


@pytest.mark.parametrize("raw", [[], ["x"], [{"segments": []}], [{"segments": [{"start": 0, "end": 1}]}]])
def test_an_unusable_answer_is_an_error(raw):
    with pytest.raises(ValueError, match="AI"):
        ai_cut.parse(raw, 8.0, WORDS, (), 60)


def look(auto=SPLIT, cfg=None, **seg):
    zoom = seg.pop("zoom", None)
    return ai_cut_render.looks(
        {"start": 1.0, "end": 3.0, "view": "auto", "zoom": zoom, **seg}, auto, cfg, SIZE
    )


def test_views_and_zooms_stay_inside_the_source(cfg):
    zoom = {"part": "game", "x": 1.0, "y": 0.0, "factor": 3}
    for view in ai_cut.VIEWS:
        for part in ("cam", "game"):
            for shot in look(view=view, zoom={**zoom, "part": part}, cfg=cfg):
                for r in (shot["params"], shot["params"].get("game")):
                    if r and "w" in r:
                        assert r["x"] >= 0 and r["y"] >= 0
                        assert r["x"] + r["w"] <= 1920 and r["y"] + r["h"] <= 1080
    assert look(view="cam", cfg=cfg)[0]["layout"] == "fullcam"
    assert look(view="game", cfg=cfg)[0]["layout"] == "crop"


def test_without_a_camera_the_automatic_layout_stays(cfg):
    blur = [{"start": 0.0, "end": 8.0, "layout": "blur", "params": {}}]
    for view in ("auto", "split", "cam"):
        assert [s["layout"] for s in look(blur, cfg, view=view)] == ["blur"]


def test_the_automatic_view_follows_the_layout_changes(cfg):
    auto = [{**SPLIT[0], "end": 2.0}, {"start": 2.0, "end": 8.0, "layout": "blur", "params": {}}]
    assert [(s["start"], s["end"], s["layout"]) for s in look(auto, cfg)] == [
        (1.0, 2.0, "split"),
        (2.0, 3.0, "blur"),
    ]


def test_words_texts_and_sounds_follow_the_edit(cfg):
    plan = parse(
        {"start": 4.0, "end": 6.0, "subtitles": False},
        {"start": 0.0, "end": 4.0, "speed": 2, "hold": 1, "text": "Oh nein", "sound": "boom.mp3"},
        bleep=[1],
    )
    plan["words"] = WORDS
    shots = ai_cut_render.shots(plan, SPLIT, cfg, SIZE)
    assert [(s["at"], s["frames"]) for s in shots] == [(0, 120), (120, 180)]
    words, texts, sounds, hooks = ai_cut_render.timeline(plan, shots, {}, cfg)
    assert words == [
        {"start": 2.5, "end": 2.7, "word": "Hallo"},
        {"start": 3.0, "end": 3.25, "word": "M***"},
    ]
    assert texts == [{"start": 2.0, "end": 5.0, "text": "Oh nein", "y": render.TEXT_Y}]
    assert [(h["start"], h["y"]) for h in hooks] == [(0.0, None)]
    assert sounds == [{"file": "boom.mp3", "at": 2.0}]


def test_a_word_just_before_a_cut_keeps_its_subtitle(cfg):
    def shown(*segments):
        plan = {**parse(*segments), "words": WORDS}
        words, *_ = ai_cut_render.timeline(plan, ai_cut_render.shots(plan, SPLIT, cfg, SIZE), {}, cfg)
        return [(w["word"], w["start"], w["end"]) for w in words]

    # The cut is within the tolerance of `_snap`: 0.05 s after the start of "Ende" (#499)
    assert shown({"start": 0, "end": 4}, {"start": 5.05, "end": 8})[2:] == [("Ende", 4.0, 4.45)]
    both = shown({"start": 0, "end": 5.05}, {"start": 5.05, "end": 8})
    assert [w for w, *_ in both] == ["Hallo", "Mist", "Ende"], "at a direct cut it still comes once"
    assert both[-1][1:] == pytest.approx((5.05, 5.5), abs=0.01)


def test_the_ai_moves_and_hides_hook_and_subtitles(cfg, tmp_paths):
    plan = parse(
        {"start": 0, "end": 1.8, "hook_y": 0.2, "subtitles_y": 0.7},
        {"start": 1.8, "end": 4, "hook": False, "subtitles_y": 7},
        {"start": 4, "end": 8, "hook_y": "x"},
    )
    plan["words"] = WORDS
    shots = ai_cut_render.shots(plan, SPLIT, cfg, SIZE)
    words, _, _, hooks = ai_cut_render.timeline(plan, shots, {}, cfg)
    assert [w.get("y") for w in words] == [1344, 1536, None]
    assert [(round(h["start"], 2), round(h["end"], 2), h["y"]) for h in hooks] == [
        (0.0, 1.79, 384),
        (4.0, 7.99, None),
    ]
    whole = [{"start": 0.0, "end": 8.0, "layout": "split", "params": {"ready": True}}]
    clip = {"start": 0.0, "end": 8.0, "overlay": "Hi", "hook_spans": hooks}
    ass = render.build_ass(words, clip, whole, cfg)
    seam = render.seam_y("split", cfg)
    assert [y for y in (384, 1344, 1536, seam) if f"\\pos(540,{y})" not in ass] == []
    graph = render.build_video_filter(whole, cfg, 1, hook_segs=render.hook_segments(clip, whole))
    assert "y=384-h/2:enable='between(t,0.000,1.792)'" in graph and graph.count("overlay=") == 2


def test_moved_texts_do_not_land_on_each_other(cfg):
    def place(**seg):
        return ai_cut_render.places(parse({"start": 0, "end": 8, **seg})["segments"][0], ["split"], {}, cfg)

    assert place() == (None, None, render.TEXT_Y)
    for seg in ({"hook_y": 0.6}, {"hook_y": 0.8, "subtitles_y": 0.78}, {"subtitles_y": 0.45}):
        hook, subs, text = place(**seg)
        hook = hook or render.seam_y("split", cfg)
        subs = subs or cfg["subtitles"]["y"]
        spots = sorted([hook, subs, text])
        assert min(b - a for a, b in zip(spots, spots[1:], strict=False)) >= ai_cut_render.APART, seg
        assert 0.1 * 1920 <= subs <= 0.8 * 1920


def test_subtitles_keep_off_a_hook_below_the_seam(cfg):
    cfg = {**cfg, "title_overlay": {**cfg["title_overlay"], "position": "below", "size": 80, "gap": 14}}
    seg = parse({"start": 0, "end": 8, "subtitles_y": 0.43})["segments"][0]
    _, subs, _ = ai_cut_render.places(seg, ["split"], {}, cfg)
    assert subs >= render.seam_y("split", cfg) + 14 + 170 + 70  # under two lines of hook


def test_a_hook_hidden_everywhere_is_not_drawn(cfg):
    whole = [{"start": 0.0, "end": 8.0, "layout": "split", "params": {"ready": True}}]
    hidden = render.hook_segments({"hook_spans": []}, whole)
    assert "overlay=" not in render.build_video_filter(whole, cfg, 1, hook_segs=hidden)


def test_extra_texts_cannot_hold_subtitle_commands(cfg, tmp_paths):
    clip = {"start": 0, "end": 5, "texts": [{"start": 1, "end": 2, "text": "{\\pos(0,0)}hi"}]}
    line = render.build_ass([], clip, [], cfg).splitlines()[-1]
    assert line.endswith("}POS(0,0)HI")


def test_the_edit_can_have_a_model_of_its_own(cfg, monkeypatch):
    used = []
    monkeypatch.setattr(highlights, "ask_claude", lambda cfg, *a: used.append(cfg["claude_model"]) or [])
    monkeypatch.setattr(
        highlights, "ask_claude_pictures", lambda cfg, *a: used.append(cfg["claude_model"]) or []
    )
    cfg = {**cfg, "claude_model": "sonnet"}
    for ai in ({}, {"cut_model": "same"}, {"cut_model": "opus"}):
        ai_cut.ask({**cfg, "ai": ai}, "p", [], "1")
        ai_cut.ask({**cfg, "ai": ai}, "p", [("a", None)], "1")
    assert used == ["sonnet"] * 4 + ["opus"] * 2
    highlights.ask({**cfg, "ai": {"cut_model": "opus"}}, "p")  # the selection keeps its model
    assert used[-1] == "sonnet"


def test_pictures_go_to_claude_without_tools(cfg, tmp_path, monkeypatch):
    picture = tmp_path / "a.jpg"
    picture.write_bytes(b"jpeg")
    seen = {}

    def run(cmd, **kwargs):
        seen.update(cmd=cmd, input=kwargs["input"])
        lines = [{"type": "system"}, {"type": "result", "result": '[{"segments": []}]', "usage": {}}]
        return subprocess.CompletedProcess(cmd, 0, "\n".join(json.dumps(x) for x in lines), "")

    monkeypatch.setattr(highlights, "claude_cli", lambda: "claude")
    monkeypatch.setattr(subprocess, "run", run)
    monkeypatch.setattr(highlights, "record_usage", lambda *a: None)
    monkeypatch.setattr(highlights.paths, "current", lambda: type("P", (), {"data": tmp_path}))
    assert highlights.ask_claude_pictures(cfg, "do", "prompt", [("one", picture)]) == [{"segments": []}]
    cmd = seen["cmd"]
    assert cmd[cmd.index("--tools") + 1] == ""
    assert cmd[cmd.index("--input-format") + 1] == "stream-json"
    assert {"--strict-mcp-config", "--disable-slash-commands", "--verbose"} <= set(cmd)
    content = json.loads(seen["input"])["message"]["content"]
    assert [c["type"] for c in content] == ["text", "text", "image", "text"]


def _video(file, seconds=8):
    cmd = [ffmpeg(), "-y", "-v", "error", "-f", "lavfi", "-i", f"testsrc2=s=1280x720:r=30:d={seconds}"]
    cmd += ["-f", "lavfi", "-i", f"sine=frequency=300:duration={seconds}", "-c:v", "libx264"]
    subprocess.run([*cmd, "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", file], check=True)


@needs_ffmpeg
@pytest.mark.parametrize("provider", ["claude", "local"])
def test_the_edit_is_rendered(cfg, tmp_paths, tmp_path, monkeypatch, provider):
    video, out = tmp_path / "in.mp4", tmp_path / "ki_schnitt" / "01_a.mp4"
    _video(video)
    reference = tmp_path / "ref.jpg"
    ai_cut.sheets(video, 0, 8, 1.0, reference, size=(180, 320), cols=7)
    profile = {"duration_s": 20, "cuts_per_minute": 3, "words_per_minute": 90, "hook": "Hi", "text": "Hi"}
    cfg = {
        **cfg,
        "ai": {"provider": provider},
        "encoder": "libx264",
        "layout": "split",
        "facecam": {"x": 960, "y": 0, "w": 320, "h": 180},
        "references": [{"note": "trocken", "profile": profile, "sheet": str(reference)}],
    }
    seen = {}

    def ask(cfg, prompt, images, vod_id):
        seen.update(prompt=prompt, images=images)
        segments = [
            {"start": 0, "end": 3, "view": "split", "zoom": {"part": "game", "factor": 2}},
            {"start": 1.5, "end": 2.6, "view": "cam", "speed": 0.4, "effect": "shake"},
            {"start": 4, "end": 6, "view": "game", "hold": 0.5, "effect": "bw", "text": "Aha"},
        ]
        return [{"hook": "PROFI", "bleep": [1], "segments": segments}]

    monkeypatch.setattr(ai_cut, "ask", ask)
    words = [{**w, "start": w["start"] + 0.5, "end": w["end"] + 0.5} for w in WORDS]
    clip = {"start": 0.5, "end": 8.0, "title": "a", "overlay": "Alt", "sfx_paths": []}
    done = []
    main._ai_cut(video, clip, words, [(3.0, "LUL")], out, tmp_path / "w", cfg, "1", done.append)
    probe = [ffprobe(), "-v", "error", "-show_entries", "stream=width,height,duration", "-of", "json", out]
    streams = json.loads(subprocess.run(probe, check=True, capture_output=True, text=True).stdout)["streams"]
    assert (streams[0]["width"], streams[0]["height"]) == (1080, 1920)
    # 3 + 1.1 / 0.4 (from the start of "Mist", 1.95) + 2 + 0.5; both tracks have the same length
    plan = parse({"start": 0, "end": 3}, {"start": 1.5, "end": 2.6, "speed": 0.4}, {"start": 4, "end": 6.5})
    expected = sum((s["end"] - s["start"]) / s["speed"] for s in plan["segments"])
    for s in streams:
        assert float(s["duration"]) == pytest.approx(expected, abs=0.15)
    assert done == sorted(done) and done[-1] == pytest.approx(100, abs=2)
    assert "trocken" in seen["prompt"] and "2 LUL" in seen["prompt"] and "0 1.00 1.40 Hallo" in seen["prompt"]
    assert len(seen["images"]) == (2 if provider == "claude" else 0)


@needs_ffmpeg
def test_a_reference_keeps_small_pictures(cfg, tmp_path, monkeypatch):
    video, sheet = tmp_path / "in.mp4", tmp_path / "refs" / "a.jpg"
    _video(video, 3)
    monkeypatch.setattr(references, "_words", lambda *a: [])
    references.profile(video, cfg, sheet)
    from PIL import Image

    assert Image.open(sheet).size == (7 * 180, 320)


def test_the_ai_edit_needs_a_rendered_clip(tmp_path):
    clean, music = tmp_path / "ohne_musik", tmp_path / "mit_musik"
    clean.mkdir(), music.mkdir()
    with pytest.raises(ValueError, match="render the clip"):
        main.rendered_files(clean, music, "02_neu.mp4")
    (clean / "02_alt.mp4").touch()
    (music / "03_x.mp4").touch()
    time.sleep(0.05)
    (clean / "02_mitte.part.mp4").touch()  # newer, but not finished
    assert main.rendered_files(clean, music, "02_neu.mp4") == [clean / "02_alt.mp4"]


def test_the_option_needs_clips(tmp_path, capsys):
    with pytest.raises(SystemExit):
        main.main(["--config", str(tmp_path / "c.json"), "--vod", "1", "--ai-cut"])
    assert "--ai-cut needs" in capsys.readouterr().err


def test_a_checked_plan_stays_the_same_when_checked_again():
    words = [{"start": 1.0, "end": 1.4, "word": "a"}, {"start": 1.42, "end": 2.0, "word": "b"}]
    raw = {"hook": "H", "segments": [{"start": 0, "end": 1.2, "hook_y": 0.3}, {"start": 1.5, "end": 8}]}
    first = ai_cut.parse([raw], 8.0, words, (), 60)
    assert ai_cut.parse([first], 8.0, words, (), 60) == first
    assert first["segments"][0]["end"] == pytest.approx(1.45)


def test_the_last_plan_can_be_changed_by_a_wish_or_by_hand(cfg, tmp_path, monkeypatch):
    prompts = []

    def ask(cfg, prompt, images, vod_id):
        prompts.append(prompt)
        return [{"hook": "NEU", "segments": [{"start": 0, "end": 5}]}]

    monkeypatch.setattr(ai_cut, "ask", ask)
    monkeypatch.setattr(ai_cut, "_loudness", lambda *a: "")
    cfg = {**cfg, "ai": {**cfg.get("ai", {}), "provider": "codex"}}
    clip, video, kept = {"start": 100.0, "end": 108.0}, tmp_path / "v.mp4", tmp_path / "ki_schnitt/a.json"
    words = [{**w, "start": w["start"] + 100, "end": w["end"] + 100} for w in WORDS]

    def make(change=None, clip=clip):
        run = {**cfg, "ai_change": change} if change else cfg
        return ai_cut.make_plan(video, clip, words, [], tmp_path / "w", run, "1", kept=kept)

    with pytest.raises(ValueError, match="no plan"):
        make({"wish": "kein Zoom"})
    old = parse({"start": 0, "end": 4, "view": "cam", "hook_y": 0.25}, hook="ALT {x}")
    shifted = [{**w, "start": w["start"] - 100, "end": w["end"] - 100} for w in words]
    ai_cut.save_plan(kept, {**old, "words": shifted}, video, clip)

    assert make({"wish": "kein\nZoom {bitte}"})["hook"] == "NEU"
    assert "kein Zoom {bitte}" in prompts[0] and '"hook_y": 0.25' in prompts[0] and "ALT {x}" in prompts[0]
    assert "subtitles_y" not in prompts[0].split("ALT {x}")[1]

    by_hand = {**old, "segments": [{**old["segments"][0], "view": "game", "speed": 0.25}]}
    plan = make({"wish": "", "plan": by_hand})
    assert plan["segments"][0]["view"] == "game" and len(prompts) == 1  # no AI
    with pytest.raises(ValueError, match="was changed"):
        make({"plan": by_hand}, clip={"start": 100.0, "end": 107.0})


def test_a_hook_emptied_by_hand_stays_empty(cfg, tmp_path, monkeypatch):
    answer = {"segments": [{"start": 0, "end": 5}]}
    monkeypatch.setattr(ai_cut, "ask", lambda *a: [answer])
    monkeypatch.setattr(ai_cut, "_loudness", lambda *a: "")
    cfg = {**cfg, "ai": {**cfg.get("ai", {}), "provider": "codex"}}
    clip, kept = {"start": 0.0, "end": 8.0, "overlay": "CLIP"}, tmp_path / "ki_schnitt/a.json"

    def make(change=None):
        run = {**cfg, "ai_change": change} if change else cfg
        plan = ai_cut.make_plan(tmp_path / "v.mp4", clip, WORDS, [], tmp_path / "w", run, "1", kept=kept)
        ai_cut.save_plan(kept, plan, tmp_path / "v.mp4", clip)
        return plan

    first = make()
    assert first["hook"] == "CLIP", "the AI left it out"
    emptied = make({"plan": {**first, "hook": ""}})
    assert emptied["hook"] == ""
    assert make({"plan": emptied})["hook"] == "", "also after the next change"
    assert make({"wish": "kein Zoom"})["hook"] == "", "the AI did not add one"

    # The caption is the user's (#496): the AI only changes it when it writes another one
    stored = json.loads(kept.read_text(encoding="utf-8"))
    stored["plan"]["caption"] = "Eigene\nCaption"
    kept.write_text(json.dumps(stored), encoding="utf-8")
    assert make({"plan": emptied})["caption"] == "Eigene\nCaption"
    answer["caption"] = "Eigene Caption"
    assert make({"wish": "kein Zoom"})["caption"] == "Eigene\nCaption"
    answer["caption"] = "Neu"
    assert make({"wish": "andere Caption"})["caption"] == "Neu"

    # Kept before the hook was decided: empty meant the clip's hook
    old = json.loads(kept.read_text(encoding="utf-8"))
    del old["hook_decided"]
    kept.write_text(json.dumps(old), encoding="utf-8")
    assert make({"plan": emptied})["hook"] == "CLIP"
