"""Hooks for clips that have none (#502). The AI is always faked."""

import pytest

from vod2clips_core import highlights, hooks, render, triggers

pytestmark = pytest.mark.usefixtures("tmp_paths")  # the hook's font

WORDS = [{"start": float(t), "end": t + 0.4, "word": f" w{t}"} for t in range(40)]


def clip(start, **over):
    texts = {"title": "t", "overlay": "HOOK", "caption": "c"}
    return {"start": start, "end": start + 5.0, **texts, **over}


@pytest.fixture
def ask(monkeypatch):
    """Records the prompts; the answer is in ``ask.answer``."""

    def fake(cfg, prompt, vod_id="", *, instruction=""):
        fake.prompts.append(prompt)
        if isinstance(fake.answer, Exception):
            raise fake.answer
        return fake.answer

    fake.prompts, fake.answer = [], []
    monkeypatch.setattr(highlights, "ask", fake)
    return fake


def test_all_clips_without_a_hook_are_asked_for_at_once(cfg, ask):
    marked = triggers.add_missing([], [{"start": 0.0, "end": 5.0, "phrase": "clip das"}])
    clips = [*marked, clip(10.0), clip(20.0, overlay="\U0001f602", caption="mine"), clip(100.0, overlay="")]
    ask.answer = [
        {"clip": 1, "overlay": "ER\nTRIFFT", "title": "Treffer", "caption": "Wow #fyp"},
        {"clip": 2, "overlay": "NOT ASKED"},
        {"clip": 3, "overlay": "LACHT", "title": "x", "caption": "x"},
        {"clip": True, "overlay": "X"},
        "text",
    ]
    hooks.add_missing(clips, WORDS, cfg, "1")
    assert len(ask.prompts) == 1
    assert "## Clip 1\nw0 w1 w2 w3 w4\n" in ask.prompts[0] and "## Clip 3\nw20" in ask.prompts[0]
    assert "Clip 2" not in ask.prompts[0] and "Clip 4" not in ask.prompts[0], "has a hook, or no speech"
    texts = [(c["overlay"], c["title"], c["caption"]) for c in clips]
    assert texts == [
        ("ER TRIFFT", "Treffer", "Wow #fyp"),
        ("HOOK", "t", "c"),
        ("LACHT", "t", "mine"),
        ("", "t", "c"),
    ]


def test_only_emojis_are_no_hook_even_when_the_font_has_them(cfg, monkeypatch):
    monkeypatch.setattr(render, "_has_glyph", lambda font, char: True)
    assert not render.has_hook({"overlay": "\U0001f602 \u2764\ufe0f\U0001f44d\U0001f3fd"}, cfg)
    assert not render.has_hook({"overlay": ""}, cfg)
    assert render.has_hook({"overlay": "NEIN \U0001f602"}, cfg) and render.has_hook({"overlay": "?!"}, cfg)


def test_nothing_is_asked_when_every_clip_has_a_hook(cfg, ask):
    hooks.add_missing([clip(1.0)], WORDS, cfg, "1")
    assert ask.prompts == []


@pytest.mark.parametrize("answer", [RuntimeError("usage limit"), [], [{"clip": 1, "overlay": " "}]])
def test_a_clip_stays_when_the_ai_writes_no_hook(cfg, ask, answer):
    ask.answer = answer
    clips = [clip(1.0, overlay="")]
    hooks.add_missing(clips, WORDS, cfg, "1")
    assert clips == [clip(1.0, overlay="")]
