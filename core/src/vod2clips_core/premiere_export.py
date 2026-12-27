"""The clip's Resolve package as a timeline for Premiere Pro (#129): Final Cut Pro 7 XML (``xmeml``),
which Premiere imports, next to the files of the package.

    clip.xml         video (kept pieces), its sound, music and sound effects on their own tracks,
                     the hook as a picture on a second video track
    untertitel.srt   the subtitles, for Premiere's caption track (File > Import)
    hook_01.png      the hook at its place in the 1080x1920 frame, one per position
"""

import xml.etree.ElementTree as ET
from pathlib import Path
from urllib.parse import quote

from . import logo as logo_mod
from . import render
from .util import log

XML_NAME = "clip.xml"
SRT_NAME = "untertitel.srt"


def _rate(fps: float) -> tuple[int, bool]:
    """xmeml timebase and NTSC flag: 29.97 is timebase 30 with NTSC."""
    base = round(fps)
    return base, abs(fps - base) > 0.01


def _frames(seconds: float, fps: float) -> int:
    return round(seconds * fps)


def path_url(path: Path) -> str:
    """``file://localhost/...`` as Premiere writes it, also for ``C:\\...``."""
    posix = Path(path).resolve().as_posix()
    if not posix.startswith("/"):
        posix = "/" + posix
    return "file://localhost" + quote(posix, safe="/:")


def _srt_time(t: float) -> str:
    ms = max(0, round(t * 1000))
    return f"{ms // 3_600_000:02d}:{ms // 60_000 % 60:02d}:{ms // 1000 % 60:02d},{ms % 1000:03d}"


def srt(subs: list[dict]) -> str:
    """Subtitle chunks (seconds in the clip) as SRT."""
    blocks = [
        f"{i}\n{_srt_time(s['start'])} --> {_srt_time(s['end'])}\n{s['text']}\n"
        for i, s in enumerate(subs, 1)
    ]
    return "\n".join(blocks)


def hook_pictures(clip: dict, segments: list[dict], cfg: dict, pkg: Path) -> list[dict]:
    """The hook as full-frame PNGs placed like the overlay in ``render.build_video_filter``.

    One file per position (the seam moves with the layout); each item says when it shows.
    """
    text = render._clean(clip.get("overlay") or clip.get("hook") or "", False).upper()
    tcfg = cfg.get("title_overlay", {})
    if not text or not tcfg.get("enabled", True) or not segments:
        return []
    title = pkg / "hook_title.png"
    if not render.make_title_png(text, cfg, title):
        return []
    from PIL import Image

    box = Image.open(title).convert("RGBA")
    title.unlink()
    logo = logo_mod.load(cfg)
    gap, below = tcfg.get("gap", 18), tcfg.get("position", "above") == "below"
    moved = render.hook_y(clip)
    files: dict[int, Path] = {}
    items = []
    for s in render.hook_segments(clip, segments):
        seam = render.seam_y(s["layout"], cfg)
        edge = logo.hook_edge(s["layout"], seam, gap, below) if logo else seam
        y = edge + gap if below else edge - gap - box.height
        if moved is not None:  # moved by hand (#225)
            y = moved - box.height // 2
        if y not in files:
            frame = Image.new("RGBA", (render.W, render.H), (0, 0, 0, 0))
            frame.alpha_composite(box, ((render.W - box.width) // 2, max(0, y)))
            files[y] = pkg / f"hook_{len(files) + 1:02d}.png"
            frame.save(files[y])
        items.append({"start": s["start"], "end": s["end"], "file": files[y]})
    return items


class _Timeline:
    """Builds the ``xmeml`` tree; every file is described once and referenced after that."""

    def __init__(self, fps: float):
        self.fps = fps
        self.files: dict[str, str] = {}
        self.ids = 0

    def rate(self, parent: ET.Element) -> None:
        base, ntsc = _rate(self.fps)
        r = ET.SubElement(parent, "rate")
        ET.SubElement(r, "timebase").text = str(base)
        ET.SubElement(r, "ntsc").text = "TRUE" if ntsc else "FALSE"

    def file(self, parent: ET.Element, path: Path, duration: float, video: bool, audio: bool) -> None:
        key = str(path)
        known = key in self.files
        fid = self.files.setdefault(key, f"file-{len(self.files) + 1}")
        el = ET.SubElement(parent, "file", id=fid)
        if known:
            return
        ET.SubElement(el, "name").text = path.name
        ET.SubElement(el, "pathurl").text = path_url(path)
        self.rate(el)
        ET.SubElement(el, "duration").text = str(_frames(duration, self.fps))
        media = ET.SubElement(el, "media")
        if video:
            sc = ET.SubElement(ET.SubElement(media, "video"), "samplecharacteristics")
            ET.SubElement(sc, "width").text = str(render.W)
            ET.SubElement(sc, "height").text = str(render.H)
        if audio:
            a = ET.SubElement(media, "audio")
            ET.SubElement(a, "channelcount").text = "2"

    def item(
        self,
        track: ET.Element,
        path: Path,
        file_duration: float,
        at: float,
        src_in: float,
        src_out: float,
        *,
        video: bool,
        audio: bool,
        still: bool = False,
    ) -> None:
        self.ids += 1
        el = ET.SubElement(track, "clipitem", id=f"clipitem-{self.ids}")
        ET.SubElement(el, "name").text = path.name
        ET.SubElement(el, "enabled").text = "TRUE"
        ET.SubElement(el, "duration").text = str(_frames(file_duration, self.fps))
        self.rate(el)
        start = _frames(at, self.fps)
        # Rounded on the timeline, not in the source: else items back to back leave a frame between
        # them or overlap by one
        length = _frames(at + (src_out - src_in), self.fps) - start
        first = max(0, min(_frames(src_in, self.fps), _frames(file_duration, self.fps) - length))
        ET.SubElement(el, "start").text = str(start)
        ET.SubElement(el, "end").text = str(start + length)
        ET.SubElement(el, "in").text = str(first)
        ET.SubElement(el, "out").text = str(first + length)
        if still:
            ET.SubElement(el, "stillframe").text = "TRUE"
        self.file(el, path, file_duration, video, audio)
        if audio and not video:
            st = ET.SubElement(el, "sourcetrack")
            ET.SubElement(st, "mediatype").text = "audio"
            ET.SubElement(st, "trackindex").text = "1"


def _lanes(items: list[dict]) -> list[list[dict]]:
    """Sound effects spread over as few tracks as possible without overlaps."""
    lanes: list[list[dict]] = []
    for fx in sorted(items, key=lambda f: f["at"]):
        for lane in lanes:
            last = lane[-1]
            if last["at"] + last["duration"] <= fx["at"]:
                lane.append(fx)
                break
        else:
            lanes.append([fx])
    return lanes


def timeline(data: dict, hooks: list[dict]) -> ET.Element:
    """The sequence of a package (``data`` as in ``clip.lua``)."""
    fps = data["fps"]
    tl = _Timeline(fps)
    video, vdur = Path(data["video"]), data["video_duration"]
    pieces = data.get("pieces") or [[0.0, vdur]]
    root = ET.Element("xmeml", version="4")
    seq = ET.SubElement(root, "sequence", id="sequence-1")
    ET.SubElement(seq, "name").text = data["name"]
    total = sum(e - s for s, e in pieces)
    ET.SubElement(seq, "duration").text = str(_frames(total, fps))
    tl.rate(seq)
    media = ET.SubElement(seq, "media")

    v = ET.SubElement(media, "video")
    fmt = ET.SubElement(ET.SubElement(v, "format"), "samplecharacteristics")
    tl.rate(fmt)
    ET.SubElement(fmt, "width").text = str(render.W)
    ET.SubElement(fmt, "height").text = str(render.H)
    ET.SubElement(fmt, "pixelaspectratio").text = "square"
    track = ET.SubElement(v, "track")
    at = 0.0
    for s, e in pieces:
        tl.item(track, video, vdur, at, s, e, video=True, audio=True)
        at += e - s
    if hooks:
        track = ET.SubElement(v, "track")
        for h in hooks:
            tl.item(
                track,
                h["file"],
                h["end"] - h["start"],
                h["start"],
                0,
                h["end"] - h["start"],
                video=True,
                audio=False,
                still=True,
            )

    a = ET.SubElement(media, "audio")
    ET.SubElement(a, "numOutputChannels").text = "2"
    track = ET.SubElement(a, "track")
    at = 0.0
    for s, e in pieces:
        tl.item(track, video, vdur, at, s, e, video=False, audio=True)
        at += e - s
    if data.get("music"):
        m = data["music"]
        track = ET.SubElement(a, "track")
        tl.item(track, Path(m["file"]), m["duration"], 0, 0, m["duration"], video=False, audio=True)
    for lane in _lanes(data.get("sfx") or []):
        track = ET.SubElement(a, "track")
        for fx in lane:
            tl.item(
                track, Path(fx["file"]), fx["duration"], fx["at"], 0, fx["duration"], video=False, audio=True
            )
    return root


def write(pkg: Path, data: dict, clip: dict, segments: list[dict], cfg: dict) -> Path:
    """``clip.xml``, ``untertitel.srt`` and the hook pictures in the package; returns the XML."""
    hooks = hook_pictures(clip, segments, cfg, pkg)
    root = timeline(data, hooks)
    ET.indent(root)
    xml = (
        '<?xml version="1.0" encoding="UTF-8"?>\n<!DOCTYPE xmeml>\n'
        + ET.tostring(root, encoding="unicode")
        + "\n"
    )
    out = pkg / XML_NAME
    out.write_text(xml, encoding="utf-8")
    if data.get("subs"):
        (pkg / SRT_NAME).write_text(srt(data["subs"]), encoding="utf-8")
    log.debug("Premiere timeline written: %s", out)
    return out
