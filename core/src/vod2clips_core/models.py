"""Fetch the Whisper model before the first VOD needs it (#333): ``vod2clips-core fetch-model``.

It lands in the same cache a run reads. A run that starts meanwhile waits for the library's lock
on the file. An interrupted download starts over; files that were complete are kept.
"""

import json
from collections.abc import Callable
from pathlib import Path

from tqdm import tqdm

from . import transcribe

#: A download reports its files as it gets to them, the small ones first. Below this total only
#: those are known, and their percentage would jump to 100 and back.
MIN_TOTAL = 20_000_000


def needed(cfg: dict) -> list[str]:
    """The models a run with these settings loads, see ``transcribe.load_model``."""
    device = cfg.get("whisper_device", "auto")
    if device == "cuda" or (device == "auto" and transcribe.cuda_available()):
        return [cfg["whisper_model"]]
    names = [cfg.get("whisper_model_cpu", "small")]
    if cfg.get("transcribe", {}).get("second_pass"):
        names.append(cfg["whisper_model"])
    return list(dict.fromkeys(names))


def _bar(report: Callable[[int], None]) -> type[tqdm]:
    """A progress bar that draws nothing and passes on whole percents, each once and rising."""
    last = -1

    class Bar(tqdm):
        def __init__(self, *args, **kwargs):
            # One bar counts the bytes from the network; the others count files and, in a few big
            # steps, the bytes on disk
            self.counts = str(kwargs.get("desc", "")).startswith("Downloading")
            self.bytes = kwargs.get("initial") or 0
            super().__init__(*args, **{**kwargs, "disable": True})

        def update(self, n=1):
            nonlocal last
            self.bytes += n or 0
            if self.counts and (self.total or 0) >= MIN_TOTAL:
                pct = min(100, int(self.bytes * 100 / self.total))
                if pct > last:
                    last = pct
                    report(pct)

    return Bar


def present(name: str) -> bool:
    """Whether the model is complete on this computer; asks no server."""
    from faster_whisper.utils import download_model

    if Path(name).is_dir():
        return True
    try:
        return (Path(download_model(name, local_files_only=True)) / "model.bin").is_file()
    except Exception:  # noqa: BLE001 - unknown names fail with their own message in the download
        return False


def fetch(cfg: dict) -> None:
    """Download what is missing; one JSON line ``{"model", "pct"}`` on stdout per percent."""
    from faster_whisper import utils

    for name in needed(cfg):
        if present(name):
            continue
        # The library has no argument for progress, only this bar of its own
        utils.disabled_tqdm = _bar(
            lambda pct, name=name: print(json.dumps({"model": name, "pct": pct}), flush=True)
        )
        utils.download_model(name)
