import numpy as np

from vod2clips_core import analyze, transcribe


def seg(*words):
    return {
        "start": 0.0,
        "end": float(len(words)),
        "text": "".join(words).strip(),
        "words": [{"start": float(i), "end": i + 0.5, "word": w} for i, w in enumerate(words)],
    }


def test_no_settings_mean_no_hotwords_and_no_rules():
    assert transcribe.hotwords({}) is None
    assert transcribe.hotwords({"transcribe": {"hotwords": [" ", ""]}}) is None
    assert transcribe.replacements({}) == []
    segments = [seg(" Hallo", " Dosi")]
    assert transcribe.apply_replacements(segments, []) is segments


def test_hotwords_are_joined():
    cfg = {"transcribe": {"hotwords": ["dozytv", " Bimo ", ""]}}
    assert transcribe.hotwords(cfg) == "dozytv Bimo"


def test_replacements_fix_whole_words_case_insensitively_and_keep_punctuation():
    rules = transcribe.replacements(
        {"transcribe": {"replacements": ["dosie = Dosi", "no separator", " = empty", "post it=Posted"]}}
    )
    assert len(rules) == 2
    fixed = transcribe.apply_replacements([seg(" DOSIE,", " dosiert", " post", " it!")], rules)
    assert [w["word"] for w in fixed[0]["words"]] == [" Dosi,", " dosiert", " post", " it!"]
    # Multi-word rules only reach the text Claude reads, not single subtitle words
    assert fixed[0]["text"] == "Dosi, dosiert Posted!"
    assert fixed[0]["words"][0]["start"] == 0.0


def test_hotwords_reach_faster_whisper_only_when_set():
    calls = []

    class Model:
        def transcribe(self, audio, **kwargs):
            calls.append(kwargs)
            return [], None

    samples = np.zeros(2 * analyze.SR, dtype=np.int16)
    transcribe.transcribe_spans(Model(), samples, [(0, 2)], "de")
    transcribe.transcribe_spans(Model(), samples, [(0, 2)], "de", "dozytv Bimo")
    assert "hotwords" not in calls[0]
    assert calls[1]["hotwords"] == "dozytv Bimo"


def word(t, w):
    return {"start": t, "end": t + 0.5, "word": w}


def test_merge_windows_replaces_only_the_words_inside():
    segments = [
        {
            "start": 0.0,
            "end": 4.5,
            "text": "a b c d e",
            "words": [word(float(i), f" {c}") for i, c in enumerate("abcde")],
        },
        {"start": 10.0, "end": 10.5, "text": "z", "words": [word(10.0, " z")]},
    ]
    new = [{"start": 2.0, "end": 3.5, "text": "C D", "words": [word(2.0, " C"), word(3.0, " D")]}]
    merged = transcribe.merge_windows(segments, new, [(2, 4)])
    assert [w["word"] for s in merged for w in s["words"]] == [" a", " b", " C", " D", " e", " z"]
    assert [s["text"] for s in merged] == ["a b", "C D", "e", "z"]
    assert merged[2]["end"] == 4.5
    assert merged[-1] is segments[1]


def test_corrections_can_be_repeated():
    cfg = {"transcribe": {"replacements": ["Sven = Sven Meier"]}}
    once = transcribe.correct([seg(" Sven", " lacht")], cfg)
    assert once[0]["words"][0]["word"] == " Sven Meier"
    assert once[0]["text"] == "Sven Meier lacht"
    assert transcribe.correct(once, cfg) == once
    assert transcribe.correct(once, {}) == [seg(" Sven", " lacht")]


def test_words_added_by_earlier_runs_are_taken_out():
    cfg = {"transcribe": {"replacements": ["Sven = Sven Meier", "dosie = Dosi"]}}
    damaged = [seg(" Sven Meier Meier Meier,", " Dosi")]
    fixed = transcribe.correct(transcribe.undo_repeated(damaged, cfg), cfg)
    assert [w["word"] for w in fixed[0]["words"]] == [" Sven Meier,", " Dosi"]
    assert fixed[0]["text"] == "Sven Meier, Dosi"
    assert transcribe.undo_repeated(damaged, {}) is damaged
