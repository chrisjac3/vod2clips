"""Clips the streamer asks for out loud, e.g. "Clip das" (#234)."""

import pytest

from vod2clips_core import highlights, triggers


def w(t: float, word: str) -> dict:
    return {"start": t, "end": t + 0.3, "word": f" {word}"}


@pytest.mark.parametrize(
    "said", [["Clip", "das!"], ["Klipp", "das."], ["clipt", "das"], ["CLIP", "THAT"], ["clip", "it,"]]
)
def test_spellings_of_the_phrase_are_found(said):
    words = [w(1, "oh"), w(2, said[0]), w(2.4, said[1]), w(3, "jetzt")]
    assert triggers.find(words, triggers.DEFAULTS["phrases"])[0][:2] == pytest.approx((2, 2.7))


def test_other_words_and_repeats_of_one_moment():
    words = [w(1, "clip"), w(2, "mal"), w(10, "clip"), w(10.4, "das"), w(12, "clip"), w(12.4, "das")]
    words += [w(50, "Clip"), w(50.4, "das")]
    assert [h[0] for h in triggers.find(words, ["clip das"])] == [10, 50]


def test_a_moment_starts_at_a_nearby_sentence_and_ends_at_the_phrase(cfg):
    segments = [
        {"start": 20.0, "end": 40.0, "text": "x", "words": [w(20, "so")]},
        {"start": 63.0, "end": 66.0, "text": "y", "words": [w(64, "Clip"), w(64.4, "das")]},
    ]
    c = dict(cfg, clip_max_seconds=60, triggers={"lead_seconds": 40})
    assert triggers.moments(segments, c) == [{"start": 20.0, "end": 64, "phrase": "clip das"}]
    assert triggers.moments(segments, dict(c, triggers={"enabled": False})) == []


def test_only_moments_no_clip_covers_are_added_first():
    clips = [{"start": 10, "end": 30, "title": "ai"}]
    marks = [{"start": 0, "end": 31, "phrase": "clip das"}, {"start": 60, "end": 95, "phrase": "clip das"}]
    out = triggers.add_missing(clips, marks)
    assert [(c["start"], c["end"]) for c in out] == [(60, 95), (10, 30)]
    assert out[0]["reason"] == 'Streamer: "clip das"' and out[0]["overlay"] == ""


def test_the_ai_is_told_about_the_marked_moments(cfg, tmp_paths):
    segments = [{"start": 1, "end": 2, "text": "hi", "words": []}]
    plain = highlights.build_input(cfg, segments, [], [], True)
    marked = highlights.build_input(cfg, segments, [], [], True, ['[00:01:04] "clip das"'])
    assert plain == highlights.build_input(cfg, segments, [], [], True, [])
    assert '[00:01:04] "clip das"' in marked and '[00:01:04] "clip das"' not in plain
