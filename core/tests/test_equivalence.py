"""The port must behave exactly like the original pipeline (#7).

Imports the original modules from ``.local-fixtures/original-pipeline`` and compares their
output with the ported modules on real cached data. Skipped when the local fixtures are absent
(e.g. in CI); they are never committed.
"""

import copy
import importlib
import json
import sys
from pathlib import Path

import numpy as np
import pytest

from vod2clips_core import analyze, highlights, paths, render, resolve_export
from vod2clips_core.logo import Logo

LOCAL = Path(__file__).resolve().parents[2] / ".local-fixtures"
ORIGINAL = LOCAL / "original-pipeline"
VOD = LOCAL / "data" / "2952135421"

pytestmark = pytest.mark.skipif(
    not (ORIGINAL / "pipeline" / "render.py").exists() or not (VOD / "selection.json").exists(),
    reason="local fixtures missing",
)


@pytest.fixture(scope="module")
def orig():
    sys.path.insert(0, str(ORIGINAL))
    try:
        return {
            m: importlib.import_module(f"pipeline.{m}")
            for m in ("analyze", "highlights", "render", "resolve_export")
        }
    finally:
        sys.path.remove(str(ORIGINAL))


@pytest.fixture
def data(tmp_paths):
    # Same prompt file as the original reads from its own folder.
    paths.use(paths.Paths(**{**tmp_paths.__dict__, "prompt": ORIGINAL / "prompts" / "highlights.md"}))
    tr = json.loads((VOD / "transcript.json").read_text(encoding="utf-8"))
    sel = json.loads((VOD / "selection.json").read_text(encoding="utf-8"))
    words = [w for s in tr["segments"] for w in s["words"]]
    return tr, sel, words


def segments_for(clip):
    dur = clip["end"] - clip["start"]
    return [
        {"start": 0.0, "end": dur / 2, "layout": "split", "params": {"x": 100, "y": 50, "w": 480, "h": 276}},
        {"start": dur / 2, "end": dur, "layout": "fullcam", "params": {"x": 400, "w": 606}},
    ]


def test_normalize_and_fallback(orig, cfg, data):
    tr, sel, words = data
    spans = [tuple(s) for s in tr["spans"]]
    duration = float(max(e for _, e in spans))
    raw = [
        {**c, "start": highlights.hms(c["start"]), "end": highlights.hms(c["end"]), "sfx": []} for c in sel
    ]
    assert highlights.normalize(copy.deepcopy(raw), cfg, words, duration, spans) == orig[
        "highlights"
    ].normalize(copy.deepcopy(raw), cfg, words, duration, spans)
    cands = [{"peak": int(c["start"]) + 20, "score": float(i)} for i, c in enumerate(sel)]
    assert highlights.fallback(cands, cfg, duration, count=5) == orig["highlights"].fallback(
        cands, cfg, duration, count=5
    )


def test_prompt_input(orig, cfg, data):
    tr, _, _ = data
    heat = ["00:10:00  chat=2.0x  laut=+1.0"]
    cands = [{"start": 0, "end": 600}]
    for full in (True, False):
        assert highlights.build_input(cfg, tr["segments"], heat, cands, full) == orig[
            "highlights"
        ].build_input(cfg, tr["segments"], heat, cands, full)


def test_subtitles_filters_and_resolve_data(orig, cfg, data, monkeypatch):
    _, sel, words = data
    # Deliberate change (#164): a word wider than the frame gets a smaller \fs. Everything else
    # must stay as in the original.
    monkeypatch.setattr(render, "fit_size", lambda words, font, size, outline: size)
    for clip in sel:
        segs = segments_for(clip)
        for ass_title in (True, False):
            assert render.build_ass(words, clip, segs, cfg, ass_title) == orig["render"].build_ass(
                words, clip, segs, cfg, ass_title
            )
        # The full-frame overlay as a logo (#221) with the same band as the original's tuple
        logo = Logo(Path("o.png"), render.W, render.H, False, 0, None, 100, 80, 140, every_layout=False)
        assert render.build_video_filter(segs, cfg, 1, 2, logo) == orig["render"].build_video_filter(
            segs, cfg, 1, 2, (100, 80, 140)
        )
        assert resolve_export._subtitle_chunks(words, clip, cfg) == orig["resolve_export"]._subtitle_chunks(
            words, clip, cfg
        )
        assert resolve_export._hook_items(clip, segs, cfg) == orig["resolve_export"]._hook_items(
            clip, segs, cfg
        )


def test_chat_signal_candidates_and_heat(orig, cfg):
    o = orig["analyze"]
    msgs = analyze.load_chat(VOD / "chat.json")
    assert msgs == o.load_chat(VOD / "chat.json")
    secs = int(max(t for t, _ in msgs)) + 60
    rng = np.random.default_rng(7)
    loud = rng.normal(-30, 5, secs).astype(np.float32)
    analyze.configure(cfg)
    o.configure(cfg)
    chat = analyze.chat_per_second(msgs, secs)
    assert np.array_equal(chat, o.chat_per_second(msgs, secs))
    score = analyze.score_timeline(loud, chat, len(msgs))
    assert np.array_equal(score, o.score_timeline(loud, chat, len(msgs)))
    assert analyze.pick_candidates(score, 30, 150) == o.pick_candidates(score, 30, 150)
    assert analyze.heat_lines(analyze.loud_score(loud), chat, msgs) == o.heat_lines(
        o.loud_score(loud), chat, msgs
    )
