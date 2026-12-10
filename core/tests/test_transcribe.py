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
