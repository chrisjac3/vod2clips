import numpy as np
import pytest

from vod2clips_core import cuts

ON = {"cuts": {"enabled": True, "min_pause_seconds": 0.8, "padding_seconds": 0.1}}


def w(start, end, word="x"):
    return {"start": start, "end": end, "word": word}


# Speech 10-12, a 3 s pause, speech 15-17, a short 0.4 s pause, speech 17.4-19.
WORDS = [w(10.0, 11.0), w(11.0, 12.0), w(15.0, 16.0), w(16.0, 17.0), w(17.4, 19.0)]


def test_off_by_default_keeps_the_whole_clip():
    assert cuts.keep_pieces(WORDS, 10.0, 19.0, {}) == [(10.0, 19.0)]
    assert cuts.keep_pieces(WORDS, 10.0, 19.0, {"cuts": {"enabled": False}}) == [(10.0, 19.0)]


def test_long_pauses_are_cut_with_padding_short_ones_stay():
    assert cuts.keep_pieces(WORDS, 10.0, 19.0, ON) == [(10.0, 12.1), (14.9, 19.0)]


def test_silence_at_the_clip_edges_is_cut_up_to_the_padding():
    assert cuts.keep_pieces(WORDS, 8.0, 21.0, ON) == [(9.9, 12.1), (14.9, 19.1)]


def test_loud_pauses_and_protected_seconds_stay():
    loud = np.full(30, 40.0, dtype=np.float32)
    loud[10:12] = loud[15:19] = 70.0  # speech
    loud[12:15] = 68.0  # loud game audio without speech
    assert cuts.keep_pieces(WORDS, 10.0, 19.0, ON, loud=loud) == [(10.0, 19.0)]
    loud[12:15] = 45.0
    assert cuts.keep_pieces(WORDS, 10.0, 19.0, ON, loud=loud) == [(10.0, 12.1), (14.9, 19.0)]
    assert cuts.keep_pieces(WORDS, 10.0, 19.0, ON, loud=loud, protect=[13]) == [(10.0, 19.0)]


def test_tiny_pieces_are_joined_to_their_neighbour():
    words = [w(10.0, 12.0), w(14.0, 14.2), w(16.0, 18.0)]
    pieces = cuts.keep_pieces(words, 10.0, 18.0, ON)
    assert all(e - s >= cuts.MIN_PIECE_SECONDS for s, e in pieces)
    assert pieces[0][0] == 10.0 and pieces[-1][1] == 18.0


def test_a_clip_without_words_is_kept():
    assert cuts.keep_pieces([], 10.0, 20.0, ON) == [(10.0, 20.0)]


def test_time_mapping_duration_and_trim():
    pieces = [(10.0, 12.0), (15.0, 19.0)]
    assert cuts.duration(pieces) == 6.0
    assert cuts.to_clip_time(11.0, pieces) == 1.0
    assert cuts.to_clip_time(15.5, pieces) == pytest.approx(2.5)
    assert cuts.to_clip_time(13.0, pieces) is None
    assert cuts.trim(pieces, 3.0) == [(10.0, 12.0), (15.0, 16.0)]
    assert cuts.trim(pieces, 10.0) == pieces


def test_pauses_cover_leading_and_trailing_silence():
    assert cuts.pauses(WORDS, 9.0, 20.0) == [(9.0, 10.0), (12.0, 15.0), (17.0, 17.4), (19.0, 20.0)]
