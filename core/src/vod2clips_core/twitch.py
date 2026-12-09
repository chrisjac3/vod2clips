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
from .util import ProgressBar, ffmpeg, ffprobe, fmt_duration, log, run, twitch_downloader


def _ytdlp() -> list[str]:
    return [sys.executable, "-m", "yt_dlp"]


def list_vods(channel: str, limit: int) -> list[str]:
    """Neueste Archiv-VODs (Past Broadcasts) des Kanals, neueste zuerst."""
    url = f"https://www.twitch.tv/{channel}/videos?filter=archives&sort=time"
    res = run(_ytdlp() + ["--flat-playlist", "--dump-single-json", "--playlist-end", str(limit), url])
    data = json.loads(res.stdout)
    ids = []
    for e in data.get("entries") or []:
        vid = str(e.get("id") or "").lstrip("v")
        if vid.isdigit():
            ids.append(vid)
    return ids


def vod_info(vod_id: str) -> dict:
    res = run(
        _ytdlp()
        + ["--dump-json", "--skip-download", "--no-playlist", f"https://www.twitch.tv/videos/{vod_id}"]
    )
    return json.loads(res.stdout)


def is_finished(info: dict, grace_minutes: int = 30) -> bool:
    """Ein VOD eines laufenden Streams waechst noch und wird uebersprungen."""
    if info.get("is_live"):
        return False
    ts, dur = info.get("timestamp"), info.get("duration")
    if ts and dur and time.time() - (ts + dur) < grace_minutes * 60:
        return False
    return True


def download_video(vod_id: str, out: Path, quality: str, threads: int) -> None:
    if out.exists() and out.stat().st_size > 0:
        log.info("Video schon vorhanden: %s", out.name)
        return
    tmp = out.with_name(out.stem + ".part.mp4")
    if _complete_leftover(tmp, out.parent / "chat.json"):
        log.info("Vollstaendige Datei aus abgebrochenem Lauf gefunden, nutze sie")
        tmp.replace(out)
        shutil.rmtree(out.parent / "tmp", ignore_errors=True)  # liegengebliebene Einzelteile
        return
    # Einzelteile eines abgebrochenen Downloads nutzt TwitchDownloaderCLI nicht wieder, sie belegen nur Platz
    shutil.rmtree(out.parent / "tmp", ignore_errors=True)
    log.info("Lade VOD %s (%s) ...", vod_id, quality)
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


def download_chat(vod_id: str, out: Path) -> None:
    if out.exists() and out.stat().st_size > 0:
        return
    log.info("Lade Chat-Log ...")
    try:
        run([twitch_downloader(), "chatdownload", "--id", vod_id, "-o", out, "--collision", "Overwrite"])
    except RuntimeError as e:
        # Ohne Chat funktioniert die Erkennung weiter, nur ueber Audio und Transkript
        log.warning("Chat-Download fehlgeschlagen, mache ohne Chat weiter: %s", str(e)[:300])


def _complete_leftover(part: Path, chat_json: Path) -> bool:
    """Ein abgebrochener Lauf kann ein fertig zusammengefuegtes Video hinterlassen."""
    if not part.exists() or not chat_json.exists():
        return False
    try:
        with open(chat_json, encoding="utf-8") as f:
            expected = float(json.load(f)["video"]["length"])
        res = run([ffprobe(), "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", part])
        if float(res.stdout.strip()) < expected * 0.99:
            return False
        # Noch in Arbeit oder abgeschnitten? Letzte Minute muss frisch zurueckliegen und dekodierbar sein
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
    except Exception:  # noqa: BLE001  (unvollstaendige MP4 hat noch keinen Index -> ffprobe scheitert)
        return False


# TwitchDownloaderCLI schreibt z. B. "[STATUS] - Downloading 45% [2/4]" und aktualisiert die Zeile per \r
STATUS = re.compile(
    r"\[STATUS\] - (?P<label>[A-Za-z ]+?) (?P<pct>\d{1,3})%(?: \[(?P<step>\d)/(?P<steps>\d)\])?"
)
LABELS = {
    "Downloading": "Download",
    "Verifying Parts": "Pruefen",
    "Finalizing Video": "Zusammenfuegen",
    "Redownloading Missing Parts": "Nachladen",
}


def _dir_size(path) -> int:
    total = 0
    for root, _, files in os.walk(path):
        for f in files:
            try:
                total += os.path.getsize(os.path.join(root, f))
            except OSError:
                pass
    return total


def _download_with_progress(vod_id: str, cmd: list, tmp_dir) -> None:
    """Startet den Download und zeigt Fortschritt, Restzeit und Geschwindigkeit an."""
    bar = ProgressBar(f"VOD {vod_id}")
    state = {
        "label": "Start",
        "pct": 0.0,
        "since": time.time(),
        "speed": "",
        "mbps": None,
        "step": 1,
        "steps": 1,
    }
    tail: list[str] = []
    logged = set()
    stop = threading.Event()

    def measure_speed() -> None:
        last_size, last_t = _dir_size(tmp_dir), time.time()
        while not stop.wait(5):
            size, t = _dir_size(tmp_dir), time.time()
            if state["label"] == "Download" and size >= last_size:
                state["mbps"] = (size - last_size) / (t - last_t) / 1e6
                state["speed"] = f"{state['mbps']:5.1f} MB/s"
            last_size, last_t = size, t

    def render() -> None:
        pct = state["pct"]
        elapsed = time.time() - state["since"]
        eta = f"noch {fmt_duration(elapsed / pct * (100 - pct))}" if 1 <= pct < 100 else ""
        bar.update(pct, state["label"], f"{eta}  {state['speed'] if state['label'] == 'Download' else ''}")
        # Overall progress across TwitchDownloaderCLI's steps ("[2/4]"), ETA of the current step.
        overall = (state["step"] - 1 + pct / 100) / state["steps"] * 100
        downloading = state["label"] == "Download"
        events.current().progress(
            "download",
            overall,
            eta_s=elapsed / pct * (100 - pct) if 1 <= pct < 100 else None,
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
            m = STATUS.search(line)
            if not m:
                tail.append(line)
                del tail[:-30]
                continue
            label = LABELS.get(m["label"].strip(), m["label"].strip())
            if label != state["label"]:
                state.update(label=label, since=time.time(), pct=0.0)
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
        raise RuntimeError(
            f"TwitchDownloaderCLI fehlgeschlagen ({proc.returncode}):\n" + "\n".join(tail[-15:])
        )
