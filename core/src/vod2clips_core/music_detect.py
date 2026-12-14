"""Does a clip already have music in its own sound? (#238)

In-game music or music on stream should not get a second track on top. The check looks at the
gaps between the spoken words: music keeps sounding there with steady tones, which show as
spectral peaks that stay from one frame to the next. Noise, game effects and silence do not.

A heuristic with numpy only, so it runs locally without a model; it errs on the side of "no
music found", which keeps the behaviour from before.
"""

import numpy as np

from .analyze import SR

FRAME = 2048  # 128 ms at 16 kHz
HOP = 1024
LOW_HZ, HIGH_HZ = 150, 4000
QUIET_DB = -45.0  # dBFS; quieter frames are silence
PEAK_DB = 10.0  # a peak stands this far above the spectrum around it
MIN_PEAKS = 2
KEEP = 0.5  # share of a frame's peaks still there in the next frame
WORD_PAD = 0.15  # seconds around each word that count as speech
MIN_GAP_SECONDS = 3.0  # less time between words gives no verdict
MUSIC_SHARE = 0.5  # share of the gaps that must sound like music


def _peaks(power: np.ndarray, lo: int, hi: int) -> set[int]:
    """Bins that are local maxima standing ``PEAK_DB`` above the median around them."""
    db = 10 * np.log10(power[lo - 12 : hi + 12] + 1e-12)
    around = np.median(np.lib.stride_tricks.sliding_window_view(db, 25), axis=1)
    mid = db[12:-12]
    local = (mid >= db[11:-13]) & (mid >= db[13:-11])
    return set(np.flatnonzero(local & (mid - around >= PEAK_DB)).tolist())


def _speech_mask(n_frames: int, start: float, words: list[dict]) -> np.ndarray:
    mask = np.zeros(n_frames, dtype=bool)
    for w in words:
        a = int((w["start"] - start - WORD_PAD) * SR / HOP)
        b = int((w["end"] - start + WORD_PAD) * SR / HOP) + 1
        mask[max(0, a) : max(0, min(n_frames, b))] = True
    return mask


def music_share(samples: np.ndarray, start: float, end: float, words: list[dict]) -> float | None:
    """Share of the gaps between words that sound like music; ``None`` without enough gaps."""
    seg = samples[int(start * SR) : int(end * SR)].astype(np.float32) / 32768.0
    n = 1 + (len(seg) - FRAME) // HOP if len(seg) >= FRAME else 0
    if n < 2:
        return None
    speech = _speech_mask(n, start, words)
    window = np.hanning(FRAME).astype(np.float32)
    lo, hi = LOW_HZ * FRAME // SR, HIGH_HZ * FRAME // SR
    gaps = musical = 0
    prev: set[int] | None = None
    for i in range(n):
        if speech[i]:
            prev = None
            continue
        gaps += 1
        frame = seg[i * HOP : i * HOP + FRAME]
        if 20 * np.log10(np.sqrt(np.mean(frame**2)) + 1e-12) < QUIET_DB:
            prev = None
            continue
        peaks = _peaks(np.abs(np.fft.rfft(frame * window)) ** 2, lo, hi)
        if prev is not None and len(peaks) >= MIN_PEAKS:
            kept = sum(1 for p in peaks if {p - 1, p, p + 1} & prev)
            if kept / len(peaks) >= KEEP:
                musical += 1
        prev = peaks
    if gaps * HOP / SR < MIN_GAP_SECONDS:
        return None
    return musical / gaps


def has_music(samples: np.ndarray, start: float, end: float, words: list[dict]) -> bool:
    share = music_share(samples, start, end, words)
    return share is not None and share >= MUSIC_SHARE


def keep_own_music(clip: dict, samples, words: list[dict], cfg: dict) -> bool:
    """Set "No music" on a clip whose own sound has music (#238); True if it did.

    Only for a new selection: a choice made in the app is never changed afterwards.
    """
    acfg = cfg.get("audio", {})
    if samples is None or not acfg.get("music", True) or not acfg.get("skip_if_music", True):
        return False
    if clip.get("no_music") or not has_music(samples, clip["start"], clip["end"], words):
        return False
    clip.update(music="", music_path="", no_music=True)
    return True
