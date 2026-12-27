"""Subtitles for a finished video (#230).

The video is transcribed and gets the configured subtitles burned in. Nothing else changes: no
layout, title, overlay, endcard, music, cuts or loudness, and no length limit. The source file is
only read; the result goes to ``<output>/<date>_file_<name>/ohne_musik/<name>.mp4``.
"""

import itertools
import json
import re
import shutil
import time
from pathlib import Path

from . import analyze, events, paths, platform, render, transcribe
from .main import slug as file_name
from .util import ffmpeg, ffprobe, finished_video, log, read_json, run, run_ffmpeg, write_json

ID = re.compile(r"^[A-Za-z0-9_-]{1,64}$")
PREFIX = "file:"  # the job id in the app and the ``vod`` of this run's events
# Audio that an MP4 holds as it is; anything else becomes AAC.
_MP4_AUDIO = {"aac", "mp3"}


def data_dir(file_id: str) -> Path:
    return paths.current().data / "files" / file_id


def acquire_lock(file_id: str):
    """The same video must not run twice."""
    d = data_dir(file_id)
    d.mkdir(parents=True, exist_ok=True)
    return platform.try_lock(d / "run.lock")


def probe(video: Path) -> dict:
    """Length, frame size as shown and audio codec of ``video``."""
    res = run(
        [
            ffprobe(),
            "-v",
            "error",
            "-show_entries",
            "format=duration:stream=codec_type,codec_name,width,height:stream_side_data=rotation",
            "-of",
            "json",
            video,
        ]
    )
    info = json.loads(res.stdout)
    streams = info.get("streams", [])
    v = next((s for s in streams if s.get("codec_type") == "video"), None)
    a = next((s for s in streams if s.get("codec_type") == "audio"), None)
    if v is None:
        raise RuntimeError(f"{video.name} has no video")
    if a is None:
        raise RuntimeError(f"{video.name} has no sound, so there is nothing to subtitle")
    width, height = int(v["width"]), int(v["height"])
    # Phones store an upright video lying on its side; ffmpeg turns it before the subtitles are drawn
    turned = next((s["rotation"] for s in v.get("side_data_list", []) if "rotation" in s), 0)
    if round(float(turned)) % 180 == 90:
        width, height = height, width
    return {
        "duration": float(info["format"]["duration"]),
        "width": width,
        "height": height,
        "audio": a.get("codec_name", ""),
    }


def ass_height(width: int, height: int) -> int:
    """The frame height at 1080 pixels width, the ASS file's coordinate space."""
    return max(1, round(render.W * height / width))


def output_dir(name: str, file_id: str, seen: bool) -> Path:
    """``<date>_file_<name>``; a video subtitled again replaces its own folder.

    Another video of the same name (from another folder) gets ``<name>_2`` and so on. ``seen``: the
    video was subtitled before, perhaps when its folder was not remembered yet.
    """
    out = paths.current().output
    record = data_dir(file_id) / "output.json"
    mine = (read_json(record) or {}).get("folder")
    if mine and (out / mine).is_dir():
        return out / mine
    taken = {
        (read_json(f) or {}).get("folder")
        for f in data_dir(file_id).parent.glob("*/output.json")
        if f != record
    }
    unclaimed = sorted(p for p in out.glob(f"*_file_{name}") if p.is_dir() and p.name not in taken)
    if seen and unclaimed:
        folder = unclaimed[-1]
    else:
        base = f"{time.strftime('%Y-%m-%d')}_file_{name}"
        numbered = (out / (base if n == 1 else f"{base}_{n}") for n in itertools.count(1))
        folder = next(p for p in numbered if not p.exists())
    write_json(record, {"folder": folder.name})
    return folder


def burn(video: Path, ass: str, info: dict, out: Path, work: Path, cfg: dict, progress=None) -> None:
    """``video`` with the subtitles burned in; the sound is kept (copied when an MP4 can hold it)."""
    work.mkdir(parents=True, exist_ok=True)
    (work / "subs.ass").write_text(ass, encoding="utf-8")
    render.copy_fonts(work / "fonts", cfg)
    audio = ["-c:a", "copy"] if info["audio"] in _MP4_AUDIO else ["-c:a", "aac", "-b:a", "192k"]
    with finished_video(out) as tmp:
        cmd = [
            ffmpeg(),
            "-y",
            "-v",
            "error",
            "-i",
            video.resolve(),
            "-vf",
            "subtitles=subs.ass:fontsdir=fonts",
            "-map",
            "0:v:0",
            "-map",
            "0:a:0",
            "-dn",
            *render.video_codec(cfg.get("encoder", "auto")),
            "-pix_fmt",
            "yuv420p",
            *audio,
            "-movflags",
            "+faststart",
            tmp.resolve(),
        ]
        # Relative paths in the filter avoid escaping drive letters
        if progress:
            run_ffmpeg(cmd, info["duration"], progress, cwd=work)
        else:
            run(cmd, cwd=work)


def _stamp(video: Path) -> dict:
    """Path, size and change time: a file exported again under the same name is transcribed again."""
    st = video.stat()
    return {"path": str(video), "size": st.st_size, "mtime": int(st.st_mtime)}


def process_file(video: Path, file_id: str, cfg: dict) -> Path:
    """Subtitle one finished video; returns the output folder."""
    em = events.current()
    if not video.is_file():
        raise FileNotFoundError(f"video not found: {video}")
    d = data_dir(file_id)
    wav = d / "audio.wav"
    info = probe(video)

    tr_file = d / "transcript.json"
    tr = read_json(tr_file)
    seen = tr is not None
    if tr is not None and tr.get("source") == _stamp(video):
        em.stage("audio", "skip")
        em.stage("transcribe", "skip")
    else:
        with em.stage_span("audio"):
            wav.unlink(missing_ok=True)
            analyze.extract_audio(video, wav)
            samples = analyze.load_wav(wav)
        em.check_cancel()
        em.stage("transcribe", "start")
        model = transcribe.load_model(cfg)[0]
        segments = transcribe.transcribe_spans(
            model, samples, [(0, int(info["duration"]) + 1)], cfg["language"], transcribe.hotwords(cfg)
        )
        tr = {"source": _stamp(video), "segments": segments}
        write_json(tr_file, tr)
        em.stage("transcribe", "end")
        del samples  # close the memory map, otherwise Windows locks the WAV file
        wav.unlink(missing_ok=True)
    segments = transcribe.apply_replacements(tr["segments"], transcribe.replacements(cfg))
    words = [w for s in segments for w in s["words"]]
    em.check_cancel()

    name = file_name(video.stem)
    out_dir = output_dir(name, file_id, seen)
    clean_dir = out_dir / "ohne_musik"
    clean_dir.mkdir(parents=True, exist_ok=True)
    out = clean_dir / f"{name}.mp4"
    clip = {"start": 0.0, "end": info["duration"]}
    ass = render.build_ass(
        words, clip, [], cfg, ass_title=False, height=ass_height(info["width"], info["height"])
    )
    work = d / "work"
    with em.stage_span("render"):
        burn(video, ass, info, out, work, cfg, progress=lambda pct: em.progress("render", pct))
    shutil.rmtree(work, ignore_errors=True)
    em.clip_done(
        index=1,
        title=video.stem,
        hook="",
        caption="",
        start=0.0,
        end=round(info["duration"], 2),
        files=[str(out.resolve())],
    )
    log.info("Done: subtitles for %s in %s", video.name, out_dir)
    em.vod_done(clips=1, out_dir=str(out_dir.resolve()))
    return out_dir
