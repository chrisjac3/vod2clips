"""Music in a clip's own sound means no added track (#238). Synthetic sound only."""

import numpy as np
import pytest

from vod2clips_core import music_detect
from vod2clips_core.analyze import SR

SECONDS = 12
T = np.arange(SECONDS * SR) / SR
RNG = np.random.default_rng(7)


def pcm(x: np.ndarray) -> np.ndarray:
    peak = np.abs(x).max()
    return (x / peak * 0.3 * 32767).astype(np.int16) if peak else x.astype(np.int16)


def chords() -> np.ndarray:
    out = np.zeros_like(T)
    for k, notes in enumerate([(220, 277, 330), (247, 311, 370), (196, 247, 294)] * 2):
        part = (T // 2).astype(int) == k
        for f in notes:
            out[part] += np.sin(2 * np.pi * f * T[part]) + 0.3 * np.sin(4 * np.pi * f * T[part])
    return out


SOUNDS = {
    "music": (chords(), True),
    "music under noise": (chords() + RNG.standard_normal(len(T)) * 0.5, True),
    "white noise": (RNG.standard_normal(len(T)), False),
    "rumble": (np.cumsum(RNG.standard_normal(len(T))), False),
    "clicks": ((RNG.random(len(T)) > 0.999) * 1.0, False),
    "silence": (np.zeros_like(T), False),
}


@pytest.mark.parametrize("name", SOUNDS)
def test_music_is_told_from_noise_and_silence(name):
    sound, music = SOUNDS[name]
    assert music_detect.has_music(pcm(sound), 0, SECONDS, []) is music


def test_only_the_gaps_between_words_count():
    """Music only under the words: the gaps are silent, so no verdict of music."""
    sound = chords() * (T % 1 < 0.6)
    words = [{"start": k + 0.05, "end": k + 0.5, "word": " x"} for k in range(SECONDS)]
    assert music_detect.music_share(pcm(sound), 0, SECONDS, []) > 0.3
    assert not music_detect.has_music(pcm(sound), 0, SECONDS, words)


def test_a_clip_that_is_all_speech_gives_no_verdict():
    words = [{"start": 0.0, "end": float(SECONDS), "word": " talk"}]
    assert music_detect.music_share(pcm(chords()), 0, SECONDS, words) is None


def test_the_clip_range_in_the_vod_is_used():
    vod = np.concatenate([pcm(RNG.standard_normal(len(T))), pcm(chords())])
    assert not music_detect.has_music(vod, 0, SECONDS, [])
    assert music_detect.has_music(vod, SECONDS, 2 * SECONDS, [])


def test_a_clip_with_music_gets_no_music_unless_switched_off(cfg):
    clip = {"start": 0, "end": SECONDS, "music": "calm.mp3", "music_path": "x"}
    off = dict(cfg, audio={**cfg.get("audio", {}), "skip_if_music": False})
    assert not music_detect.keep_own_music(dict(clip), pcm(chords()), [], off)
    assert not music_detect.keep_own_music(dict(clip), None, [], cfg)  # deleted VOD: no sound
    assert music_detect.keep_own_music(clip, pcm(chords()), [], cfg)
    assert (clip["music"], clip["music_path"], clip["no_music"]) == ("", "", True)
    quiet = {"start": 0, "end": SECONDS, "music": "calm.mp3"}
    assert not music_detect.keep_own_music(quiet, pcm(np.zeros_like(T)), [], cfg)
    assert quiet["music"] == "calm.mp3"
