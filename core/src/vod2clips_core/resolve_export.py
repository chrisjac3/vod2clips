"""Package per clip for DaVinci Resolve: video without text, music and effects as separate files,
hook and subtitles as data for the import script (which creates Text+ titles from them).

Layout:  output/<date>_<vod>/resolve/<NN_title>/{video.mp4, musik.wav, sfx_01.wav, clip.lua}
         ... and clip.xml, untertitel.srt, hook_01.png for Premiere Pro (premiere_export, #129)
         output/<date>_<vod>/resolve/index.lua     list of this VOD's clip packages
         output/<date>_<vod>/resolve/latest.lua    list of the packages of the last run
         output/resolve_latest.lua                 points to the most recent latest.lua
"""

import copy
import itertools
import json
import shutil
from pathlib import Path

from . import fonts, paths, platform, premiere_export, render
from . import logo as logo_mod
from .util import ffmpeg, ffprobe, log, run

# Own file name, so the original pipeline's "TikTok Clips importieren.lua" is never overwritten.
SCRIPT_TEMPLATE = Path(__file__).parent / "resolve" / "VOD2Clips Import.lua"
# A bin with one plain Text+ ("VOD2Clips Text"), exported from Resolve 21. The script imports it
# when the project has no own templates, since scripts cannot create a Text+ in the media pool (#224).
TEMPLATE_BIN = Path(__file__).parent / "resolve" / "VOD2Clips Text.drb"
# Between these lines of the installed script stand the clips' data: scripts cannot read files in
# the free Resolve 21.1 and later (#395). The app writes them too (`fill_script` in clips.rs).
READY_BEGIN, READY_END = "-- READY BEGIN", "-- READY END"


def _lua_str(value: str) -> str:
    s = str(value)
    level = "=="
    while f"]{level}]" in s:
        level += "="
    return f"[{level}[{s}]{level}]"


def _lua(value, indent: int = 0) -> str:
    pad = "  " * indent
    if value is None:
        return "nil"
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, (int, float)):
        return repr(round(float(value), 3)) if isinstance(value, float) else str(value)
    if isinstance(value, (str, Path)):
        return _lua_str(str(value))
    if isinstance(value, list):
        inner = ",\n".join(pad + "  " + _lua(v, indent + 1) for v in value)
        return "{\n" + inner + ("\n" if value else "") + pad + "}"
    if isinstance(value, dict):
        inner = ",\n".join(f'{pad}  ["{k}"] = {_lua(v, indent + 1)}' for k, v in value.items())
        return "{\n" + inner + "\n" + pad + "}"
    raise TypeError(type(value))


def _probe(path: Path) -> tuple[float, float]:
    res = run(
        [
            ffprobe(),
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=r_frame_rate:format=duration",
            "-of",
            "json",
            path,
        ]
    )
    data = json.loads(res.stdout)
    num, den = data["streams"][0]["r_frame_rate"].split("/")
    fps = round(int(num) / int(den), 3)
    return (int(fps) if fps == int(fps) else fps), float(data["format"]["duration"])


def _audio_duration(path: Path) -> float:
    res = run([ffprobe(), "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", path])
    return float(res.stdout.strip() or 0)


def _subtitle_chunks(words: list[dict], clip: dict, cfg: dict) -> list[dict]:
    sub = cfg["subtitles"]
    start, end = clip["start"], clip["end"]
    ws = [w for w in words if w["end"] > start and w["start"] < end and w["word"].strip()]
    chunks, cur = [], []
    for w in ws:
        if cur and (len(cur) >= sub["words_per_chunk"] or w["start"] - cur[-1]["end"] > 0.6):
            chunks.append(cur)
            cur = []
        cur.append(w)
    if cur:
        chunks.append(cur)
    highlight = cfg.get("resolve_export", {}).get("word_highlight", False)
    out = []
    for c in chunks:
        cleaned = [render._clean(w["word"], sub.get("uppercase", True)) for w in c]
        item = {
            "start": max(0.0, c[0]["start"] - start),
            "end": min(end, c[-1]["end"] + 0.15) - start,
            "text": " ".join(cleaned),
        }
        if highlight:
            item["words"] = _word_ranges(cleaned, [max(0.0, w["start"] - start) for w in c])
        out.append(item)
    for a, b in itertools.pairwise(out):
        a["end"] = min(a["end"], b["start"])
    return [c for c in out if c["end"] - c["start"] > 0.05]


def _word_ranges(cleaned: list[str], starts: list[float]) -> list[dict]:
    """When each word of a subtitle is spoken, and its first and last character (from 0) in the
    text; Text+ counts characters, not bytes (#40)."""
    out, pos = [], 0
    for word, at in zip(cleaned, starts, strict=True):
        if word:
            out.append({"at": at, "first": pos, "last": pos + len(word) - 1})
        pos += len(word) + 1
    return out


def _rgb(ass_color: str) -> list[float]:
    """``&HAABBGGRR`` as red, green and blue from 0 to 1."""
    bgr = render._bgr(ass_color)[2:8]
    return [round(int(bgr[i : i + 2], 16) / 255, 3) for i in (4, 2, 0)]


def _hook_items(clip: dict, segments: list[dict], cfg: dict) -> list[dict]:
    text = render.title_text(clip, cfg)
    if not text:
        return []
    tcfg = cfg.get("title_overlay", {})
    logo = logo_mod.load(cfg)
    below = tcfg.get("position", "above") == "below"
    gap, half_h = tcfg.get("gap", 18), tcfg.get("size", 80) * 0.75
    moved = render.hook_y(clip)
    items = []
    for s in render.hook_segments(clip, segments):
        if moved is not None:  # moved by hand (#225)
            items.append({"start": s["start"], "end": s["end"], "text": text, "y": 1 - moved / render.H})
            continue
        seam = render.seam_y(s["layout"], cfg)
        edge = logo.hook_edge(s["layout"], seam, gap, below) if logo else seam
        center = edge + gap + half_h if below else edge - gap - half_h
        # Fusion coordinates: 0 = bottom, 1 = top
        items.append({"start": s["start"], "end": s["end"], "text": text, "y": 1 - center / render.H})
    return items


def _style(cfg: dict, clip: dict | None = None) -> dict:
    """Font, size and height of the titles for the app's own Text+ template (#224).

    Text+ sizes are a share of the frame width; Fusion's y runs from 0 (bottom) to 1 (top).
    """
    sub, tcfg = cfg.get("subtitles", {}), cfg.get("title_overlay", {})
    hook_file = render.title_font_file(tcfg)
    style = {
        "subs": {
            "font": render._font(sub.get("font", "")),
            "size": round(sub.get("size", 140) / render.W * TEXT_PLUS_SCALE, 4),
            "y": round(1 - render.subtitle_y(clip or {}, cfg) / render.H, 4),
        },
        "hook": {
            "font": (fonts.family(hook_file) if hook_file else None) or "Impact",
            "size": round(tcfg.get("size", 80) / render.W * TEXT_PLUS_SCALE, 4),
        },
    }
    if cfg.get("resolve_export", {}).get("word_highlight", False):
        style["highlight"] = _rgb(sub["highlight_color"])
    return style


# Pixel font size (as in the rendered clip) to Text+ size per frame width, measured in Resolve 21
TEXT_PLUS_SCALE = 1.05


# The file may run this much longer than its window: the container rounds up and the audio ends later
_ENDCARD_MIN_SECONDS = 0.25


def piece_offsets(pieces: list[tuple[float, float]], video_duration: float) -> list[list[float]]:
    """Kept pieces as seconds in the uncut ``video.mp4``; an endcard after the window is one more piece."""
    first, last = pieces[0][0], pieces[-1][1]
    out = [[round(s - first, 3), round(e - first, 3)] for s, e in pieces]
    if video_duration - (last - first) > _ENDCARD_MIN_SECONDS:
        out.append([round(last - first, 3), round(video_duration, 3)])
    return out


def export_clip(
    video: Path,
    clip: dict,
    words: list[dict],
    segments: list[dict],
    pkg: Path,
    workdir: Path,
    cfg: dict,
    pieces: list[tuple[float, float]] | None = None,
    source_segments: list[dict] | None = None,
) -> Path:
    """Resolve package of one clip.

    With ``pieces`` (jump cuts, #124) ``video`` is the VOD and ``clip``, ``words`` and ``segments``
    are on the cut timeline: ``video.mp4`` is then the uncut window, and the import script puts each
    kept piece on the timeline as its own item, so every cut can be moved in Resolve. The editor's
    segments (#306) in the time of ``video`` give the uncut window the same layouts.
    """
    pkg.mkdir(parents=True, exist_ok=True)
    dur = clip["end"] - clip["start"]

    # Video without title and subtitles, layout and name overlay as in the finished clip
    base_cfg = copy.deepcopy(cfg)
    base_cfg["subtitles"]["enabled"] = False
    base_cfg.setdefault("title_overlay", {})["enabled"] = False
    if pieces:
        raw = {**clip, "start": pieces[0][0], "end": pieces[-1][1], "sfx_paths": []}
        raw["segments"] = source_segments or []
        render.render_clip(video, raw, [], pkg / "video.mp4", workdir, base_cfg)
    else:
        render.render_clip(video, clip, [], pkg / "video.mp4", workdir, base_cfg, segments=segments)
    fps, vdur = _probe(pkg / "video.mp4")
    offsets = piece_offsets(pieces, vdur) if pieces else None
    total = sum(e - s for s, e in offsets) if offsets else vdur

    acfg = cfg.get("audio", {})
    music = None
    if clip.get("music_path") and acfg.get("music", True):
        fade = max(0.0, dur - 1.5)
        start = f"{render.music_trim(clip, dur)}," if clip.get("music_offset") else ""
        run(
            [
                ffmpeg(),
                "-y",
                "-v",
                "error",
                "-stream_loop",
                "-1",
                "-i",
                Path(clip["music_path"]).resolve(),
                "-t",
                f"{dur:.2f}",
                "-af",
                f"{start}loudnorm=I={render.music_lufs(clip, cfg)}:TP=-8:LRA=11,"
                f"afade=t=in:d=0.4,afade=t=out:st={fade:.2f}:d=1.5",
                "-ar",
                "48000",
                "-ac",
                "2",
                (pkg / "musik.wav").resolve(),
            ]
        )
        music = {"file": (pkg / "musik.wav").resolve(), "duration": dur, "name": clip.get("music", "")}

    sfx = []
    if acfg.get("sfx", True):
        for i, fx in enumerate(clip.get("sfx_paths", []), 1):
            if fx["at"] >= total:
                continue
            dst = pkg / f"sfx_{i:02d}.wav"
            run(
                [
                    ffmpeg(),
                    "-y",
                    "-v",
                    "error",
                    "-i",
                    Path(fx["path"]).resolve(),
                    "-af",
                    f"volume={acfg.get('sfx_volume', 0.8)}",
                    "-ar",
                    "48000",
                    "-ac",
                    "2",
                    dst.resolve(),
                ]
            )
            # Ends with the clip, as in the finished video (``render.add_music``)
            length = min(_audio_duration(dst), total - fx["at"])
            sfx.append({"file": dst.resolve(), "at": fx["at"], "duration": length, "name": fx["file"]})

    data = {
        "name": pkg.name,
        "fps": fps,
        "video": (pkg / "video.mp4").resolve(),
        "video_duration": vdur,
        "clip_duration": dur,
        "pieces": offsets,
        "music": music,
        "sfx": sfx,
        "hook": _hook_items(clip, segments, cfg) if cfg.get("title_overlay", {}).get("enabled", True) else [],
        "style": _style(cfg, clip),
        "subs": _subtitle_chunks(words, clip, cfg) if cfg["subtitles"].get("enabled", True) else [],
    }
    (pkg / "clip.lua").write_text("return " + _lua(data) + "\n", encoding="utf-8")
    premiere_export.write(pkg, data, clip, segments, cfg)
    return pkg


def write_index(
    resolve_dir: Path, vod_id: str, packages: list[Path], every: list[Path] | None = None
) -> None:
    """Offers ``packages``, the clips just rendered, to the import script. ``index.lua``, picked by
    hand, lists ``every`` package of the VOD (#407); without it, the same ones."""
    latest = resolve_dir / "latest.lua"
    for file, listed in ((resolve_dir / "index.lua", every or packages), (latest, packages)):
        file.write_text(
            "return " + _lua({"vod": vod_id, "clips": [p.resolve() for p in listed]}) + "\n",
            encoding="utf-8",
        )
    (paths.current().output / "resolve_latest.lua").write_text(
        f"return {_lua_str(str(latest.resolve()))}\n", encoding="utf-8"
    )
    try:
        _fill_script(vod_id, packages)
    except (OSError, UnicodeDecodeError) as e:
        # The packages are fine, and Resolve up to 21.0 reads the files above
        log.warning("Resolve script not updated: %s", e)


def _script_file() -> Path | None:
    """The installed import script, or None without Resolve."""
    target = paths.current().resolve_scripts or platform.resolve_scripts_dir()
    return target / SCRIPT_TEMPLATE.name if target else None


def _ready_block(text: str) -> tuple[int, int] | None:
    """Where the clips' data stands in the script, without the marker lines."""
    begin, end = text.find(f"\n{READY_BEGIN}\n"), text.rfind(f"\n{READY_END}\n")
    return (begin + len(READY_BEGIN) + 2, end + 1) if 0 <= begin < end else None


def _fill_script(vod_id: str, packages: list[Path]) -> None:
    """Writes the clips' data into the installed import script (#395)."""
    script = _script_file()
    if script is None or not script.exists():
        return
    text = script.read_text(encoding="utf-8")
    block = _ready_block(text)
    if block is None:
        return
    # Each clip.lua is a chunk that returns a table, so it works as a function's body as it is
    clips = "".join(f"(function()\n{(p / 'clip.lua').read_text(encoding='utf-8')}end)(),\n" for p in packages)
    ready = f'READY = {{ ["vod"] = {_lua_str(vod_id)}, ["clips"] = {{\n{clips}}} }}\n'
    script.write_text(text[: block[0]] + ready + text[block[1] :], encoding="utf-8")


def install_script() -> None:
    """Puts the import script into Resolve's script folder (Workspace > Scripts) if Resolve is installed."""
    dst = _script_file()
    if dst is None or not SCRIPT_TEMPLATE.exists():
        return
    dst.parent.mkdir(parents=True, exist_ok=True)
    text = (
        SCRIPT_TEMPLATE.read_text(encoding="utf-8")
        .replace("__OUTPUT_ROOT__", str(paths.current().output.resolve()))
        .replace("__TEMPLATE_BIN__", str(TEMPLATE_BIN.resolve()))
    )
    old = dst.read_text(encoding="utf-8") if dst.exists() else None
    if old and (kept := _ready_block(old)) and (block := _ready_block(text)):
        text = text[: block[0]] + old[kept[0] : kept[1]] + text[block[1] :]  # clips not imported yet
    if old != text:
        dst.write_text(text, encoding="utf-8")
        log.info("Resolve script installed: %s", dst)


def cleanup_workdir(workdir: Path) -> None:
    shutil.rmtree(workdir, ignore_errors=True)
