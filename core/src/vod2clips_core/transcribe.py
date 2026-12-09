"""Transkription mit faster-whisper, Wort-Zeitstempel absolut zum VOD-Start."""

import os
import sys
import time
from pathlib import Path

import numpy as np

from . import events
from .analyze import SR
from .util import log


def _add_nvidia_dll_dirs() -> None:
    """Unter Windows liegen cuBLAS/cuDNN aus den pip-Paketen nicht im DLL-Suchpfad."""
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


def load_model(cfg: dict):
    from faster_whisper import WhisperModel

    dev = cfg.get("whisper_device", "auto")
    if dev in ("auto", "cuda"):
        _add_nvidia_dll_dirs()
        try:
            model = WhisperModel(cfg["whisper_model"], device="cuda", compute_type="float16")
            # Erst ein echter Lauf zeigt, ob die CUDA-Bibliotheken wirklich laden
            list(model.transcribe(np.zeros(SR, dtype=np.float32), language=cfg["language"])[0])
            log.info("Whisper laeuft auf der GPU (%s)", cfg["whisper_model"])
            return model, "cuda"
        except Exception as e:  # noqa: BLE001
            if dev == "cuda":
                raise
            log.warning("GPU nicht nutzbar (%s), nehme CPU", str(e)[:200])
    name = cfg.get("whisper_model_cpu", "small")
    log.info("Whisper laeuft auf der CPU (%s)", name)
    return WhisperModel(name, device="cpu", compute_type="int8"), "cpu"


def transcribe_spans(model, samples: np.ndarray, spans: list[tuple[int, int]], language: str) -> list[dict]:
    """Gibt Segmente [{start, end, text, words:[{start,end,word}]}] mit absoluten Zeiten zurueck."""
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
        log.info("Transkribiere %d/%d (%ds)", i, len(spans), e - s)
        chunk_len = 1800  # 30-Minuten-Bloecke halten den RAM-Bedarf klein
        for cs in range(s, e, chunk_len):
            ce = min(e, cs + chunk_len)
            audio = np.asarray(samples[cs * SR : ce * SR], dtype=np.float32) / 32768.0
            segs, _ = model.transcribe(
                audio,
                language=language,
                word_timestamps=True,
                vad_filter=True,
                condition_on_previous_text=False,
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
