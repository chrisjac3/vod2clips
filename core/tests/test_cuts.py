import shutil
import subprocess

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


def test_remap_moves_words_and_sfx_onto_the_cut_timeline():
    pieces = [(10.0, 12.1), (14.9, 19.0)]
    clip = {"start": 10.0, "end": 19.0, "sfx_paths": [{"file": "a", "at": 1.0}, {"file": "b", "at": 3.5}]}
    words = [w(10.0, 11.0), w(11.8, 12.5), w(13.0, 13.5), w(15.0, 16.0)]
    rc, rw = cuts.remap(clip, words, pieces)
    assert (rc["start"], rc["end"]) == (0.0, 6.2)
    assert [s["file"] for s in rc["sfx_paths"]] == ["a"]  # 13.5 s lies in the cut
    assert [(x["start"], x["end"]) for x in rw] == [(0.0, 1.0), (1.8, 2.1), (2.2, pytest.approx(3.2))]
    assert clip["start"] == 10.0  # the original clip is not changed


@pytest.mark.skipif(shutil.which("ffmpeg") is None, reason="ffmpeg not on PATH")
def test_cut_source_joins_the_kept_pieces(tmp_path, tmp_paths):
    src = tmp_path / "vod.mp4"
    subprocess.run(
        [
            "ffmpeg",
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=160x90:rate=25:duration=12",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=12",
            "-shortest",
            "-c:v",
            "mpeg4",
            "-c:a",
            "aac",
            str(src),
        ],
        check=True,
    )
    out = cuts.cut_source(src, [(1.0, 3.0), (6.0, 9.0)], tmp_path / "cut.mkv")
    probe = subprocess.run(
        ["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", str(out)],
        capture_output=True,
        text=True,
        check=True,
    )
    assert float(probe.stdout) == pytest.approx(5.0, abs=0.15)


def test_raw_window_is_longer_only_with_cuts_on():
    assert cuts.raw_max_seconds({"clip_max_seconds": 45}) == 45
    assert cuts.raw_max_seconds({"clip_max_seconds": 45, **ON}) == 68


def test_fit_trims_to_the_maximum_after_a_whole_word():
    pieces = [(10.0, 30.0), (35.0, 60.0)]
    words = [w(36.0, 40.0), w(40.5, 44.6), w(44.8, 47.0)]
    # 20 s + 25 s = 45 s; a 30 s maximum ends in the second piece at 45.0, after the word ending 44.6
    assert cuts.fit(pieces, 30.0, words) == [(10.0, 30.0), (35.0, 44.75)]
    assert cuts.fit(pieces, 60.0, words) == pieces


def test_times_set_by_hand_keep_their_length_after_cuts():
    from vod2clips_core.main import _plan_cuts

    words = [w(float(t), t + 1.0) for t in range(70)]  # speech without pauses, 0-70 s
    cfg = {**ON, "clip_min_seconds": 15, "clip_max_seconds": 45}
    clip = {"start": 0.0, "end": 70.0}
    assert cuts.duration(_plan_cuts(clip, words, None, set(), cfg)) <= 45
    # Extended by hand in the editor (#227): only pauses would be cut, never the limit
    assert _plan_cuts({**clip, "times_by_user": True}, words, None, set(), cfg) == [(0.0, 70.0)]


def test_a_short_pause_is_cut_with_frame_loudness():
    # Speech 10-12.3 and 13.5-15; the 1.2 s pause shares its seconds with speech, so whole seconds
    # never look quiet (#259). Ten values per second do.
    words = [w(10.0, 12.3), w(13.5, 15.0)]
    rate = cuts.FRAME_RATE
    loud = np.full(20 * rate, 30.0, dtype=np.float32)
    loud[100:123] = loud[135:150] = 70.0
    # A second's loudness is its RMS, so the speech in it dominates
    per_second = 10 * np.log10((10 ** (loud / 10)).reshape(20, rate).mean(axis=1))
    assert cuts.keep_pieces(words, 10.0, 15.0, ON, loud=per_second) == [(10.0, 15.0)]
    assert cuts.keep_pieces(words, 10.0, 15.0, ON, loud=loud, rate=rate) == [(10.0, 12.4), (13.4, 15.0)]


def test_silence_inside_a_stretched_word_end_is_cut():
    # The transcript lets "x" run on to 14.0, but the audio is silent from 12.0 (#259)
    words = [w(10.0, 14.0), w(14.0, 16.0)]
    rate = cuts.FRAME_RATE
    loud = np.full(20 * rate, 70.0, dtype=np.float32)
    loud[120:140] = 30.0
    assert cuts.keep_pieces(words, 10.0, 16.0, ON) == [(10.0, 16.0)]
    assert cuts.keep_pieces(words, 10.0, 16.0, ON, loud=loud, rate=rate) == [(10.0, 12.1), (13.9, 16.0)]
    # A quiet stretch never takes the start of a word with it
    assert cuts.keep_pieces([w(10.0, 12.0), w(13.0, 16.0)], 10.0, 16.0, ON, loud=loud, rate=rate) == [
        (10.0, 12.1),
        (12.9, 16.0),
    ]


def test_speech_the_transcript_missed_is_not_cut():
    # The transcript has a 4 s gap, but someone speaks at 13.5-14.2 (e.g. a word Whisper's VAD
    # dropped). A gap used to be cut whole when its median was quiet.
    words = [w(10.0, 12.0), w(16.0, 18.0)]
    rate = cuts.FRAME_RATE
    loud = np.full(20 * rate, 30.0, dtype=np.float32)
    loud[100:120] = loud[135:142] = loud[160:180] = 70.0
    assert cuts.keep_pieces(words, 10.0, 18.0, ON, loud=loud, rate=rate) == [
        (10.0, 12.1),
        (13.4, 14.3),
        (15.9, 18.0),
    ]


def test_a_quietly_spoken_word_is_not_cut():
    # "x" at 12.0-12.9 is spoken 10 dB below the clip's speech, right after a loud word
    words = [w(10.0, 12.0), w(12.0, 12.9), w(14.0, 16.0)]
    rate = cuts.FRAME_RATE
    loud = np.full(20 * rate, 30.0, dtype=np.float32)
    loud[100:120] = loud[140:160] = 70.0
    loud[120:129] = 60.0
    assert cuts.keep_pieces(words, 10.0, 16.0, ON, loud=loud, rate=rate) == [(10.0, 13.0), (13.9, 16.0)]


@pytest.mark.skipif(shutil.which("ffmpeg") is None, reason="ffmpeg not on PATH")
def test_frame_loudness_of_a_lavfi_clip_finds_the_pause(tmp_path, tmp_paths):
    from vod2clips_core import analyze

    # Tone 0-2 s, silence 2-3.5 s, tone 3.5-5 s; the first word runs on into the silence
    wav = tmp_path / "a.wav"
    subprocess.run(
        [
            "ffmpeg",
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=300:duration=5,volume='if(between(t,2,3.5),0,1)':eval=frame",
            "-ac",
            "1",
            "-ar",
            str(analyze.SR),
            "-c:a",
            "pcm_s16le",
            str(wav),
        ],
        check=True,
    )
    fine = analyze.loudness_per_second(analyze.load_wav(wav), cuts.FRAME_RATE)
    assert len(fine) == 5 * cuts.FRAME_RATE
    words = [w(0.0, 3.0), w(3.5, 5.0)]
    pieces = cuts.keep_pieces(words, 0.0, 5.0, ON, loud=fine, rate=cuts.FRAME_RATE)
    assert len(pieces) == 2
    assert pieces[0][1] == pytest.approx(2.1, abs=0.15) and pieces[1][0] == pytest.approx(3.4, abs=0.15)


def test_ranges_cut_by_hand_are_taken_out_of_the_pieces():
    assert cuts.subtract([(10.0, 30.0)], [[12.0, 15.0], [20.0, 21.0]]) == [
        (10.0, 12.0),
        (15.0, 20.0),
        (21.0, 30.0),
    ]
    assert cuts.subtract([(10.0, 12.0), (14.0, 20.0)], [[11.0, 15.0]]) == [(10.0, 11.0), (15.0, 20.0)]
    assert cuts.subtract([(10.0, 20.0)], [[5.0, 12.0], [19.98, 25.0]]) == [(12.0, 19.98)]
    assert cuts.subtract([(10.0, 20.0)], []) == [(10.0, 20.0)]


def test_ranges_cut_by_hand_apply_with_pause_cutting_off(tmp_path):
    from vod2clips_core.main import _apply_cuts, _plan_cuts

    cfg = {"clip_min_seconds": 15, "clip_max_seconds": 45}
    words = [w(float(t), t + 1.0) for t in range(100)]
    clip = {"start": 10.0, "end": 70.0, "removed": [[20.0, 30.0]], "sfx_paths": []}
    # Off and not trimmed to the maximum: only the range goes, even below clip_min_seconds
    assert _plan_cuts(clip, words, None, set(), cfg) == [(10.0, 20.0), (30.0, 70.0)]
    assert _plan_cuts({**clip, "removed": [[12.0, 68.0]]}, words, None, set(), cfg) == [
        (10.0, 12.0),
        (68.0, 70.0),
    ]
    # A range at the start moves the clip and its effects
    fx = [{"file": "a", "at": 1.0}, {"file": "b", "at": 8.0}]
    src, rc, _, pieces = _apply_cuts(
        tmp_path / "v.mp4",
        {**clip, "removed": [[10.0, 15.0]], "sfx_paths": fx},
        words,
        None,
        set(),
        tmp_path,
        cfg,
    )
    assert pieces is None and (rc["start"], rc["end"]) == (15.0, 70.0)
    assert rc["sfx_paths"] == [{"file": "b", "at": 3.0}]
    # Without ranges nothing changes
    assert (
        _apply_cuts(tmp_path / "v.mp4", {**clip, "removed": []}, words, None, set(), tmp_path, cfg)[1][
            "start"
        ]
        == 10.0
    )


def test_ranges_cut_by_hand_move_with_a_section():
    from vod2clips_core.main import shift

    clip, _ = shift({"start": 100.0, "end": 140.0, "removed": [[110.0, 115.0]]}, [], 98)
    assert (clip["start"], clip["end"], clip["removed"]) == (2.0, 42.0, [[12.0, 17.0]])
    assert "removed" not in shift({"start": 100.0, "end": 140.0}, [], 98)[0]


def test_a_word_cut_exactly_at_its_edges_leaves_the_subtitles():
    words = [
        {"start": 10.0, "end": 10.5, "word": " a"},
        {"start": 10.5, "end": 11.0, "word": " cut"},
        {"start": 11.0, "end": 11.5, "word": " b"},
    ]
    _, kept = cuts.remap({"start": 10.0, "end": 12.0}, words, [(10.0, 10.5), (11.0, 12.0)])
    assert [(w["start"], w["end"], w["word"]) for w in kept] == [(0.0, 0.5, " a"), (0.5, 1.0, " b")]
