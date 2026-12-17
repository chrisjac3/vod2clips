"""Signals for highlight candidates: chat activity and loudness per second."""

import json
import re
import wave
from collections import Counter
from pathlib import Path

import numpy as np

from .util import ffmpeg, log, run

SR = 16000

# Chat reactions that almost always point to a moment (Twitch and 7TV emotes, slang).
# Overridable with "chat_reactions" in config.json (list of regular expressions).
DEFAULT_REACTIONS = [
    r"ome\w*",
    r"omega\w*",
    r"kek\w*",
    r"lul\w*",
    r"xd+",
    r"pog\w*",
    r"pag\w*",
    r"icant",
    r"aware",
    r"stare",
    r"hypers",
    r"pepelaugh",
    r"wtf",
    r"huh",
    r"alta+",
    r"digga",
    r"cringe",
    r"woah",
    r"bruh",
    r"lmao",
    r"lol",
    r"haha\w*",
    r"clip\w*",
    r"gg",
    r"w+",
    r"ez",
    r"sheesh",
    r"ehre",
]


def _build(words: list[str]) -> re.Pattern:
    return re.compile(r"(?<![\w@])(?:" + "|".join(words) + r")(?!\w)|\?{3,}|😂|🤣|💀", re.IGNORECASE)


HYPE = _build(DEFAULT_REACTIONS)


def configure(cfg: dict) -> None:
    global HYPE
    HYPE = _build(cfg.get("chat_reactions") or DEFAULT_REACTIONS)


CHAT_DELAY = 6  # Chat typically reacts a few seconds after the event


def extract_audio(video: Path, wav: Path) -> None:
    if wav.exists() and wav.stat().st_size > 0:
        return
    log.info("Extracting audio ...")
    tmp = wav.with_name(wav.stem + ".part.wav")
    run(
        [
            ffmpeg(),
            "-y",
            "-v",
            "error",
            "-i",
            video,
            "-vn",
            "-ac",
            "1",
            "-ar",
            str(SR),
            "-c:a",
            "pcm_s16le",
            tmp,
        ]
    )
    tmp.replace(wav)


def load_wav(wav: Path) -> np.ndarray:
    """int16 samples as a memory map so long VODs do not end up in RAM completely."""
    with wave.open(str(wav), "rb") as w:
        n = w.getnframes()
    with open(wav, "rb") as f:
        head = f.read(4096)
    off = head.find(b"data") + 8
    return np.memmap(wav, dtype=np.int16, mode="r", offset=off, shape=(n,))


def loudness_per_second(samples: np.ndarray, rate: int = 1) -> np.ndarray:
    """Loudness in dB, ``rate`` values per second (jump cuts use 10, see ``cuts.FRAME_RATE``)."""
    size = SR // rate
    frames = len(samples) // size
    out = np.empty(frames, dtype=np.float32)
    step = 600 * rate
    for s in range(0, frames, step):
        e = min(frames, s + step)
        block = np.asarray(samples[s * size : e * size], dtype=np.float32).reshape(e - s, size)
        rms = np.sqrt(np.mean(block**2, axis=1)) + 1.0
        out[s:e] = 20 * np.log10(rms)
    return out


def load_chat(chat_json: Path) -> list[tuple[float, str]]:
    if not chat_json.exists():
        return []
    with open(chat_json, encoding="utf-8") as f:
        data = json.load(f)
    msgs = []
    for c in data.get("comments", []):
        t = c.get("content_offset_seconds")
        body = (c.get("message") or {}).get("body") or ""
        if t is not None:
            msgs.append((float(t), body))
    return msgs


def chat_per_second(msgs, secs: int) -> np.ndarray:
    arr = np.zeros(secs, dtype=np.float32)
    for t, body in msgs:
        i = int(t) - CHAT_DELAY
        if 0 <= i < secs:
            arr[i] += 2.5 if HYPE.search(body) else 1.0
    return arr


def _smooth(x: np.ndarray, win: int) -> np.ndarray:
    win = max(1, min(win, len(x) // 2))
    padded = np.pad(x, (win // 2, win - 1 - win // 2), mode="edge")
    return np.convolve(padded, np.ones(win) / win, mode="valid")


def _z(x: np.ndarray) -> np.ndarray:
    sd = float(x.std())
    return (x - x.mean()) / sd if sd > 1e-6 else np.zeros_like(x)


def loud_score(loud: np.ndarray) -> np.ndarray:
    # Loudness relative to the moving average, so music or break phases do not dominate
    return _z(_smooth(loud - _smooth(loud, 300), 8))


def score_timeline(loud: np.ndarray, chat: np.ndarray, n_msgs: int) -> np.ndarray:
    score = loud_score(loud)
    if n_msgs >= 100:
        score = 0.4 * score + 0.6 * _z(_smooth(chat, 15))
    return score


def pick_candidates(score: np.ndarray, count: int, window: int) -> list[dict]:
    s = score.copy()
    secs = len(s)
    cands = []
    for _ in range(count):
        peak = int(np.argmax(s))
        if s[peak] <= -1e8:
            break
        start = max(0, peak - int(window * 0.7))
        end = min(secs, start + window)
        cands.append({"start": start, "end": end, "peak": peak, "score": round(float(score[peak]), 2)})
        s[max(0, start - window // 2) : min(secs, end + window // 2)] = -1e9
    cands.sort(key=lambda c: c["start"])
    for i, c in enumerate(cands, 1):
        c["id"] = i
    return cands


def peak_seconds(loud: np.ndarray, chat: np.ndarray, n_msgs: int, z: float = 2.0) -> set[int]:
    """Seconds with a loudness or chat peak; jump cuts never cut them out (#124).

    Same scores as the candidates: loudness relative to its moving average, and the chat only when
    the VOD has enough messages for its peaks to mean something.
    """
    hot = loud_score(loud) > z
    if n_msgs >= 100:
        hot |= _z(_smooth(chat, 5)) > z
    return {int(i) for i in np.flatnonzero(hot)}


def heat_lines(loud_score: np.ndarray, chat: np.ndarray, msgs, top_frac: float = 0.2) -> list[str]:
    """One line per minute for the most notable minutes, as context for Claude."""
    minutes = len(loud_score) // 60
    if minutes == 0:
        return []
    per_min = np.array([loud_score[m * 60 : (m + 1) * 60].max() for m in range(minutes)])
    chat_min = np.array([chat[m * 60 : (m + 1) * 60].sum() for m in range(minutes)])
    avg_chat = chat_min.mean() if chat_min.mean() > 0 else 1.0
    combined = _z(per_min) + (_z(chat_min) if len(msgs) >= 100 else 0)
    thresh = np.quantile(combined, 1 - top_frac)
    lines = []
    by_min = Counter()
    for t, body in msgs:
        m = int(t) // 60
        if HYPE.search(body):
            by_min[(m, HYPE.search(body).group(0).lower())] += 1
    for m in range(minutes):
        if combined[m] < thresh:
            continue
        emotes = sorted(((k[1], v) for k, v in by_min.items() if k[0] == m), key=lambda x: -x[1])[:3]
        em = ", ".join(f"{e}x{n}" for e, n in emotes)
        lines.append(
            f"{m // 60:02d}:{m % 60:02d}:00  chat={chat_min[m] / avg_chat:.1f}x  "
            f"laut={per_min[m]:+.1f}" + (f"  reaktionen: {em}" if em else "")
        )
    return lines
