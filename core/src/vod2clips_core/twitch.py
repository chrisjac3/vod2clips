import contextlib
import json
import os
import re
import shutil
import subprocess
import sys
import threading
import time
from pathlib import Path

from . import events
from .rate import Rate
from .util import ProgressBar, ffmpeg, ffprobe, fmt_duration, log, run, twitch_downloader


def _ytdlp() -> list[str]:
    return [sys.executable, "-m", "yt_dlp"]


def list_vods(channel: str, limit: int) -> list[str]:
    """The channel's newest archive VODs (past broadcasts), newest first."""
    url = f"https://www.twitch.tv/{channel}/videos?filter=archives&sort=time"
    res = run(_ytdlp() + ["--flat-playlist", "--dump-single-json", "--playlist-end", str(limit), url])
    data = json.loads(res.stdout)
    ids = []
    for e in data.get("entries") or []:
        vid = str(e.get("id") or "").lstrip("v")
        if vid.isdigit():
            ids.append(vid)
    return ids


def _started_from_thumbnail(url: str | None) -> int | None:
    """Flat playlist entries have no timestamp, but archive thumbnails end in
    ``<login>_<stream id>_<unix start>//thumb/...``."""
    m = re.search(r"_\d+_(\d{9,11})/+thumb/", url or "")
    return int(m.group(1)) if m else None


def list_vod_details(channel: str, limit: int) -> list[dict]:
    """Like :func:`list_vods`, with title, start (UTC ms), duration and whether the newest one is
    still live. For the app's VOD list without a Twitch login."""
    url = f"https://www.twitch.tv/{channel}/videos?filter=archives&sort=time"
    res = run(_ytdlp() + ["--flat-playlist", "--dump-single-json", "--playlist-end", str(limit), url])
    vods = []
    for e in json.loads(res.stdout).get("entries") or []:
        vid = str(e.get("id") or "").lstrip("v")
        if not vid.isdigit():
            continue
        ts, dur = e.get("timestamp") or _started_from_thumbnail(e.get("thumbnail")), e.get("duration")
        vods.append(
            {
                "id": vid,
                "title": e.get("title") or "",
                "created_at": int(ts * 1000) if ts else None,
                "duration_s": int(dur) if dur else None,
                "live": False,
            }
        )
    if vods:
        # Only the newest VOD can belong to a running stream.
        vods[0]["live"] = not is_finished(vod_info(vods[0]["id"]))
    return vods


def vod_info(vod_id: str) -> dict:
    res = run(
        _ytdlp()
        + ["--dump-json", "--skip-download", "--no-playlist", f"https://www.twitch.tv/videos/{vod_id}"]
    )
    return json.loads(res.stdout)


def is_finished(info: dict, grace_minutes: int = 30) -> bool:
    """A VOD of a running stream is still growing and is skipped."""
    if info.get("is_live"):
        return False
    ts, dur = info.get("timestamp"), info.get("duration")
    return not (ts and dur and time.time() - (ts + dur) < grace_minutes * 60)


def _clip_range(days: int) -> str:
    """Twitch's clip page offers only these periods; the smallest one that covers ``days``."""
    if days <= 1:
        return "24hr"
    if days <= 7:
        return "7d"
    return "30d" if days <= 30 else "all"


def list_clips(channel: str, days: int, limit: int) -> list[dict]:
    """The channel's Twitch clips of the last ``days`` (#136), most viewed first, without a login.

    ``slug`` identifies a clip for :func:`download_clip`; the title is the one its creator gave it
    (often only "Clip von <name>")."""
    url = f"https://www.twitch.tv/{channel}/clips?filter=clips&range={_clip_range(days)}"
    res = run(_ytdlp() + ["--flat-playlist", "--dump-single-json", "--playlist-end", str(limit), url])
    clips = []
    for e in json.loads(res.stdout).get("entries") or []:
        m = re.search(r"/clip/([A-Za-z0-9_-]+)", e.get("url") or "")
        if not m:
            continue
        ts, dur = e.get("timestamp"), e.get("duration")
        clips.append(
            {
                "slug": m.group(1),
                "title": (e.get("title") or "").strip(),
                "created_at": int(ts * 1000) if ts else None,
                "duration_s": float(dur) if dur else None,
                "views": int(e.get("view_count") or 0),
                "thumbnail": e.get("thumbnail"),
            }
        )
    return clips


def download_clip(slug: str, out: Path) -> None:
    """A Twitch clip in its best quality (#136). Clips are short, so there is no progress display."""
    if out.exists() and out.stat().st_size > 0:
        log.info("Clip already present: %s", out.name)
        return
    out.parent.mkdir(parents=True, exist_ok=True)
    tmp = out.with_name(out.stem + ".part.mp4")
    log.info("Downloading Twitch clip %s ...", slug)
    run(
        [
            twitch_downloader(),
            "clipdownload",
            "--id",
            slug,
            "-o",
            tmp,
            "--ffmpeg-path",
            ffmpeg(),
            "--collision",
            "Overwrite",
        ]
    )
    tmp.replace(out)


# TwitchDownloaderCLI's quality for the audio rendition; the output must end in .m4a (#160).
AUDIO_QUALITY = "audio"


def download_video(vod_id: str, out: Path, quality: str, threads: int) -> None:
    """The whole VOD; with ``quality`` :data:`AUDIO_QUALITY` and an ``.m4a`` file only its audio."""
    if out.exists() and out.stat().st_size > 0:
        log.info("Already present: %s", out.name)
        return
    tmp = out.with_name(out.stem + ".part" + out.suffix)
    if _complete_leftover(tmp, out.parent / "chat.json"):
        log.info("Found a complete file from an interrupted run, using it")
        tmp.replace(out)
        shutil.rmtree(out.parent / "tmp", ignore_errors=True)  # leftover parts
        return
    # TwitchDownloaderCLI does not reuse the parts of an interrupted download, they only take up space
    shutil.rmtree(out.parent / "tmp", ignore_errors=True)
    log.info("Downloading VOD %s (%s) ...", vod_id, quality)
    _download_with_progress(
        vod_id,
        [
            twitch_downloader(),
            "videodownload",
            "--id",
            vod_id,
            "-o",
            tmp,
            "-q",
            quality,
            "-t",
            str(threads),
            "--ffmpeg-path",
            ffmpeg(),
            "--temp-path",
            out.parent / "tmp",
            "--collision",
            "Overwrite",
        ],
        out.parent / "tmp",
    )
    tmp.replace(out)


def download_section(vod_id: str, out: Path, start: int, end: int, quality: str, threads: int) -> None:
    """Only ``start`` to ``end`` seconds of the VOD (#128), for re-rendering after the VOD was deleted."""
    if out.exists() and out.stat().st_size > 0:
        return
    tmp = out.with_name(out.stem + ".part.mp4")
    temp = out.with_suffix(".tmp")  # its own: sections may download at the same time (#369)
    shutil.rmtree(temp, ignore_errors=True)
    log.info("Downloading %d s of VOD %s (%s) ...", end - start, vod_id, quality)
    _download_with_progress(
        vod_id,
        [
            twitch_downloader(),
            "videodownload",
            "--id",
            vod_id,
            "-b",
            f"{start}s",
            "-e",
            f"{end}s",
            "-o",
            tmp,
            "-q",
            quality,
            "-t",
            str(threads),
            "--ffmpeg-path",
            ffmpeg(),
            "--temp-path",
            temp,
            "--collision",
            "Overwrite",
        ],
        temp,
        quiet=True,
    )
    tmp.replace(out)
    log.info("Section downloaded: %.1f MB", out.stat().st_size / 1e6)


def download_chat(vod_id: str, out: Path) -> None:
    if out.exists() and out.stat().st_size > 0:
        return
    log.info("Downloading chat log ...")
    try:
        run([twitch_downloader(), "chatdownload", "--id", vod_id, "-o", out, "--collision", "Overwrite"])
    except RuntimeError as e:
        # Without chat the detection still works, from audio and transcript only
        log.warning("Chat download failed, continuing without chat: %s", str(e)[:300])


def _complete_leftover(part: Path, chat_json: Path) -> bool:
    """An interrupted run can leave a fully merged video behind."""
    if not part.exists() or not chat_json.exists():
        return False
    try:
        with open(chat_json, encoding="utf-8") as f:
            expected = float(json.load(f)["video"]["length"])
        res = run([ffprobe(), "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", part])
        if float(res.stdout.strip()) < expected * 0.99:
            return False
        # Still being written or truncated? The last minute must be recent and decodable
        if time.time() - part.stat().st_mtime < 60:
            return False
        tail = run(
            [
                ffprobe(),
                "-v",
                "quiet",
                "-select_streams",
                "v:0",
                "-read_intervals",
                f"{expected - 8:.1f}%+3",
                "-show_entries",
                "packet=pts_time",
                "-of",
                "csv=p=0",
                part,
            ]
        )
        return len(tail.stdout.split()) >= 10
    except Exception:  # noqa: BLE001  (an incomplete MP4 has no index yet -> ffprobe fails)
        return False


# TwitchDownloaderCLI prints e.g. "[STATUS] - Downloading 45% [2/4]" and updates the line with \r
STATUS = re.compile(
    r"\[STATUS\] - (?P<label>[A-Za-z ]+?) (?P<pct>\d{1,3})%(?: \[(?P<step>\d)/(?P<steps>\d)\])?"
)
LABELS = {
    "Downloading": "Download",
    "Verifying Parts": "Verify",
    "Finalizing Video": "Merge",
    "Redownloading Missing Parts": "Refetch",
}


def _dir_size(path) -> int:
    total = 0
    for root, _, files in os.walk(path):
        for f in files:
            with contextlib.suppress(OSError):
                total += os.path.getsize(os.path.join(root, f))
    return total


# How often the temp folder is measured for the download speed, in seconds.
SPEED_INTERVAL = 2.0


def _download_with_progress(
    vod_id: str, cmd: list, tmp_dir, clock=time.monotonic, *, quiet: bool = False
) -> None:
    """Starts the download and shows progress, time left and speed.

    Time left and speed come from the last seconds only (:class:`Rate`, #170), so a slow start or a
    short stall does not throw them off; the last measured speed stays shown while downloading.
    ``quiet`` shows nothing: a section downloads while clips render, and only their progress counts.
    It stops on a cancel, a section is quickly downloaded again.
    """
    bar = ProgressBar(f"VOD {vod_id}")
    state = {
        "label": "Start",
        "pct": 0.0,
        "speed": "",
        "mbps": None,
        "step": 1,
        "steps": 1,
    }
    progress = Rate(window=45.0, warmup=10.0, clock=clock)
    written = Rate(window=10.0, warmup=SPEED_INTERVAL)  # measured in its own thread
    tail: list[str] = []
    logged = set()
    stop = threading.Event()

    def measure_speed() -> None:
        while True:
            if state["label"] == "Download":
                written.add(_dir_size(tmp_dir))
                rate = written.per_second()
                if rate is not None:
                    state["mbps"] = rate / 1e6
                    state["speed"] = f"{state['mbps']:5.1f} MB/s"
            if stop.wait(SPEED_INTERVAL):
                return

    def render() -> None:
        if quiet:
            return
        pct = state["pct"]
        progress.add(pct)
        left = progress.eta(100.0) if pct < 100 else None
        eta = f"noch {fmt_duration(left)}" if left is not None else ""
        downloading = state["label"] == "Download"
        bar.update(pct, state["label"], f"{eta}  {state['speed'] if downloading else ''}")
        # Overall progress across TwitchDownloaderCLI's steps ("[2/4]"), time left of the current step.
        overall = (state["step"] - 1 + pct / 100) / state["steps"] * 100
        events.current().progress(
            "download",
            overall,
            eta_s=left,
            speed=state["mbps"] if downloading else None,
            unit="MB/s" if downloading and state["mbps"] is not None else None,
        )

    threading.Thread(target=measure_speed, daemon=True).start()
    proc = subprocess.Popen(
        [str(c) for c in cmd],
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        encoding="utf-8",
        errors="replace",
        bufsize=1,
    )
    buf = ""
    try:
        while True:
            ch = proc.stdout.read(1)
            if not ch:
                break
            if ch not in "\r\n":
                buf += ch
                continue
            line, buf = buf.strip(), ""
            if not line:
                continue
            if quiet:
                events.current().check_cancel()
            m = STATUS.search(line)
            if not m:
                tail.append(line)
                del tail[:-30]
                continue
            label = LABELS.get(m["label"].strip(), m["label"].strip())
            if label != state["label"]:
                state.update(label=label, pct=0.0)
                progress.reset()
            state["pct"] = float(m["pct"])
            if m["steps"]:
                state.update(step=int(m["step"]), steps=max(1, int(m["steps"])))
            render()
            step = (label, int(state["pct"]) // 25)
            if label == "Download" and step not in logged:
                logged.add(step)
                log.debug("Download %d%%", int(state["pct"]))
        proc.wait()
    finally:
        stop.set()
        bar.close()
        if proc.poll() is None:
            proc.kill()
    if proc.returncode != 0:
        raise RuntimeError(f"TwitchDownloaderCLI failed ({proc.returncode}):\n" + "\n".join(tail[-15:]))
