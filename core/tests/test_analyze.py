import numpy as np

from vod2clips_core import analyze


def test_pick_candidates_are_sorted_numbered_and_apart():
    score = np.zeros(3000, dtype=np.float32)
    for peak, height in ((500, 5.0), (1500, 4.0), (520, 3.0), (2600, 2.0)):
        score[peak] = height
    cands = analyze.pick_candidates(score, count=3, window=150)
    assert [c["id"] for c in cands] == [1, 2, 3]
    assert [c["start"] for c in cands] == sorted(c["start"] for c in cands)
    # The peak at 520 lies inside the exclusion zone of the stronger peak at 500.
    assert {c["peak"] for c in cands} == {500, 1500, 2600}
    for c in cands:
        assert c["start"] == max(0, c["peak"] - int(150 * 0.7))
        assert c["end"] - c["start"] <= 150


def test_chat_reactions_weigh_more_and_are_shifted_by_delay(cfg):
    analyze.configure(cfg)
    msgs = [(20.0, "KEKW"), (20.5, "hallo"), (3.0, "omE")]
    arr = analyze.chat_per_second(msgs, 60)
    assert arr[20 - analyze.CHAT_DELAY] == 2.5 + 1.0
    assert arr.sum() == 3.5  # the message at 3 s falls before 0 after the delay shift


def test_custom_reactions_replace_defaults():
    analyze.configure({"chat_reactions": ["banana"]})
    assert analyze.HYPE.search("BANANA!")
    assert not analyze.HYPE.search("KEKW")
    assert analyze.HYPE.search("????")  # always counted
    analyze.configure({})
    assert analyze.HYPE.search("KEKW")


def test_heat_lines_mark_the_loud_minute():
    loud = np.zeros(600, dtype=np.float32)
    loud[300:360] = 10.0
    lines = analyze.heat_lines(loud, np.zeros(600, dtype=np.float32), [], top_frac=0.1)
    assert lines == ["00:05:00  chat=0.0x  laut=+10.0"]


def test_peak_seconds_from_loudness_and_busy_chat():
    loud = np.full(1200, 40.0, dtype=np.float32)
    loud[600:606] = 75.0
    chat = np.zeros(1200, dtype=np.float32)
    chat[300:304] = 30.0
    quiet_chat = analyze.peak_seconds(loud, chat, n_msgs=50)
    assert quiet_chat and all(590 <= s <= 615 for s in quiet_chat)
    busy_chat = analyze.peak_seconds(loud, chat, n_msgs=500)
    assert any(295 <= s <= 310 for s in busy_chat)
