"""Transcription with faster-whisper, word timestamps absolute to the VOD start."""

import os
import re
import sys
import time
from pathlib import Path

import numpy as np

from . import events
from .analyze import SR
from .util import log


def _add_nvidia_dll_dirs() -> None:
    """On Windows, cuBLAS/cuDNN from the pip packages are not on the DLL search path."""
    if sys.platform != "win32":
        return
    for sp in map(Path, sys.path):
        nv = sp / "nvidia"
        if not nv.is_dir():
            continue
        for bin_dir in nv.glob("*/bin"):
            os.add_dll_directory(str(bin_dir))
            os.environ["PATH"] = str(bin_dir) + os.pathsep + os.environ.get("PATH", "")


def cuda_available() -> bool:
    """A CUDA device usable by faster-whisper (for the ``hello`` event); False if anything is missing."""
    try:
        _add_nvidia_dll_dirs()
        import ctranslate2

        return ctranslate2.get_cuda_device_count() > 0
    except Exception:  # noqa: BLE001
        return False


def load_model(cfg: dict, cpu_model: str | None = None):
    """Whisper on the GPU (``whisper_model``) if possible, else on the CPU (``cpu_model`` or
    ``whisper_model_cpu``). Returns the model, the device and the model name."""
    from faster_whisper import WhisperModel

    dev = cfg.get("whisper_device", "auto")
    if dev in ("auto", "cuda"):
        _add_nvidia_dll_dirs()
        try:
            model = WhisperModel(cfg["whisper_model"], device="cuda", compute_type="float16")
            # Only a real run shows whether the CUDA libraries actually load
            list(model.transcribe(np.zeros(SR, dtype=np.float32), language=cfg["language"])[0])
            log.info("Whisper runs on the GPU (%s)", cfg["whisper_model"])
            return model, "cuda", cfg["whisper_model"]
        except Exception as e:  # noqa: BLE001
            if dev == "cuda":
                raise
            log.warning("GPU not usable (%s), using the CPU", str(e)[:200])
    name = cpu_model or cfg.get("whisper_model_cpu", "small")
    log.info("Whisper runs on the CPU (%s)", name)
    return WhisperModel(name, device="cpu", compute_type="int8"), "cpu", name


def hotwords(cfg: dict) -> str | None:
    """``transcribe.hotwords`` as one string for faster-whisper, or None when there are none."""
    words = [w.strip() for w in cfg.get("transcribe", {}).get("hotwords", []) if w.strip()]
    return " ".join(words) or None


def _pairs(cfg: dict) -> list[tuple[str, str]]:
    """``wrong`` and ``right`` of the ``transcribe.replacements`` entries ``wrong = right``."""
    items = (item.partition("=") for item in cfg.get("transcribe", {}).get("replacements", []))
    return [(wrong.strip(), right.strip()) for wrong, sep, right in items if sep and wrong.strip()]


def _whole_word(text: str) -> re.Pattern:
    return re.compile(rf"(?<!\w){re.escape(text)}(?!\w)", re.IGNORECASE)


def replacements(cfg: dict) -> list[tuple[re.Pattern, str]]:
    """``transcribe.replacements`` as whole-word, case-insensitive rules."""
    return [(_whole_word(wrong), right) for wrong, right in _pairs(cfg)]


def apply_replacements(segments: list[dict], rules: list[tuple[re.Pattern, str]]) -> list[dict]:
    """Segments with the rules applied to their text and to every word (single-word rules only
    match single words, so subtitles keep their timing)."""

    def fix(text: str) -> str:
        for pattern, right in rules:
            text = pattern.sub(lambda _m, r=right: r, text)
        return text

    if not rules:
        return segments
    return [
        {**seg, "text": fix(seg["text"]), "words": [{**w, "word": fix(w["word"])} for w in seg["words"]]}
        for seg in segments
    ]


def heard(segments: list[dict]) -> list[dict]:
    """The segments of :func:`correct` as Whisper heard them."""

    def raw(item: dict, key: str) -> dict:
        if "heard" not in item:
            return item
        return {**{k: v for k, v in item.items() if k != "heard"}, key: item["heard"]}

    return [{**raw(seg, "text"), "words": [raw(w, "word") for w in seg["words"]]} for seg in segments]


def correct(segments: list[dict], cfg: dict) -> list[dict]:
    """Segments with the correction rules applied to what Whisper heard, which is kept as ``heard``
    where a rule changed it. So a stored transcript can be corrected again on every run (#497), also
    after the rules changed."""

    def keep(old: dict, new: dict, key: str) -> dict:
        return new if new[key] == old[key] else {**new, "heard": old[key]}

    before = heard(segments)
    after = apply_replacements(before, replacements(cfg))
    return [
        {
            **keep(a, b, "text"),
            "words": [keep(v, w, "word") for v, w in zip(a["words"], b["words"], strict=True)],
        }
        for a, b in zip(before, after, strict=True)
    ]


def undo_repeated(segments: list[dict], cfg: dict) -> list[dict]:
    """A transcript stored before ``heard`` existed, without the words that rules like
    ``Sven = Sven Meier`` added to it on every run. What other rules changed stays as it is."""
    undo = [
        (_whole_word(right), wrong)
        for wrong, right in _pairs(cfg)
        if len(right) > len(wrong) and _whole_word(wrong).search(right)
    ]
    while (fewer := apply_replacements(segments, undo)) != segments:
        segments = fewer
    return segments


def transcribe_spans(
    model, samples: np.ndarray, spans: list[tuple[int, int]], language: str, hotwords: str | None = None
) -> list[dict]:
    """Returns segments [{start, end, text, words:[{start,end,word}]}] with absolute times."""
    segments = []
    em = events.current()
    total = sum(e - s for s, e in spans) or 1
    done, t0 = 0.0, time.monotonic()

    def report(pos: float) -> None:
        frac = min(1.0, (done + pos) / total)
        elapsed = time.monotonic() - t0
        eta = elapsed / frac * (1 - frac) if frac > 0.01 else None
        em.progress(
            "transcribe", frac * 100, eta_s=eta, speed=(done + pos) / elapsed if elapsed else None, unit="x"
        )

    for i, (s, e) in enumerate(spans, 1):
        log.info("Transcribing %d/%d (%ds)", i, len(spans), e - s)
        chunk_len = 1800  # 30-minute blocks keep the memory footprint small
        for cs in range(s, e, chunk_len):
            ce = min(e, cs + chunk_len)
            audio = np.asarray(samples[cs * SR : ce * SR], dtype=np.float32) / 32768.0
            segs, _ = model.transcribe(
                audio,
                language=language,
                word_timestamps=True,
                vad_filter=True,
                condition_on_previous_text=False,
                **({"hotwords": hotwords} if hotwords else {}),
            )
            for seg in segs:
                report(cs - s + seg.end)
                words = [
                    {"start": round(cs + w.start, 2), "end": round(cs + w.end, 2), "word": w.word}
                    for w in (seg.words or [])
                ]
                segments.append(
                    {
                        "start": round(cs + seg.start, 2),
                        "end": round(cs + seg.end, 2),
                        "text": seg.text.strip(),
                        "words": words,
                    }
                )
        done += e - s
        report(0)
    segments.sort(key=lambda x: x["start"])
    return segments


def merge_windows(segments: list[dict], new: list[dict], windows: list[tuple[int, int]]) -> list[dict]:
    """``segments`` with every word inside ``windows`` replaced by the words of ``new``."""

    def inside(t: float) -> bool:
        return any(s <= t < e for s, e in windows)

    def piece(seg: dict, words: list[dict]) -> dict:
        text = "".join(w["word"] for w in words).strip()
        return {**seg, "start": words[0]["start"], "end": words[-1]["end"], "text": text, "words": words}

    kept = []
    for seg in segments:
        if not any(inside(w["start"]) for w in seg["words"]):
            kept.append(seg)
            continue
        run: list[dict] = []  # a segment around a window is split into the parts before and after
        for w in seg["words"]:
            if inside(w["start"]):
                if run:
                    kept.append(piece(seg, run))
                run = []
            else:
                run.append(w)
        if run:
            kept.append(piece(seg, run))
    return sorted(kept + new, key=lambda x: x["start"])
