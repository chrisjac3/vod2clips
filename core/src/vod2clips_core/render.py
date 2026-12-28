"""Portrait render (1080x1920): layout per segment, title, subtitles, music, sound effects."""

import re
import shutil
import unicodedata
from collections.abc import Callable
from functools import lru_cache
from pathlib import Path
from typing import TYPE_CHECKING

from . import fonts, geometry, paths, platform
from .geometry import H, W
from .util import ffmpeg, finished_video, log, run, run_ffmpeg

if TYPE_CHECKING:
    from .logo import Logo


def fonts_dir() -> Path:
    return paths.current().fonts


# Hardware encoders in `auto` probe order, each set to about the quality of libx264 CRF 20.
HW_ENCODERS: dict[str, tuple[str, ...]] = {
    "nvenc": ("-c:v", "h264_nvenc", "-preset", "p5", "-rc", "vbr", "-cq", "21", "-b:v", "0"),
    "videotoolbox": ("-c:v", "h264_videotoolbox", "-q:v", "65"),
    "qsv": ("-c:v", "h264_qsv", "-preset", "medium", "-global_quality", "21"),
    "amf": ("-c:v", "h264_amf", "-quality", "quality", "-rc", "cqp", "-qp_i", "20", "-qp_p", "20"),
}
LIBX264 = ("-c:v", "libx264", "-preset", "medium", "-crf", "20")


def _works(args: tuple[str, ...]) -> bool:
    try:
        run(
            [
                ffmpeg(),
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=black:s=256x256:d=0.2",
                *args,
                "-f",
                "null",
                "-",
            ]
        )
        return True
    except RuntimeError:
        return False


@lru_cache(maxsize=1)
def video_codec(pref: str) -> tuple[str, ...]:
    """Encoder arguments for `pref`: `auto`, `libx264` or a key of HW_ENCODERS.

    The probe runs with the real arguments, so a GPU that lacks an option (e.g. `-q:v` on
    Intel Macs) counts as missing. A forced encoder that does not work raises.
    """
    if pref == "libx264":
        candidates = []
    elif pref == "auto":
        candidates = list(HW_ENCODERS)
    else:
        candidates = [pref]
    for name in candidates:
        if _works(HW_ENCODERS[name]):
            log.info("Encoder: %s", HW_ENCODERS[name][1])
            return HW_ENCODERS[name]
        if pref != "auto":
            raise RuntimeError(f"Video encoder {HW_ENCODERS[name][1]} does not work on this computer")
    log.info("Encoder: libx264")
    return LIBX264


def _ass_time(t: float) -> str:
    t = max(0.0, t)
    cs = int(round(t * 100))
    return f"{cs // 360000}:{cs // 6000 % 60:02d}:{cs // 100 % 60:02d}.{cs % 100:02d}"


def _bgr(ass_color: str) -> str:
    return "&H" + ass_color.strip("&Hh")[-6:] + "&"


def _clean(word: str, upper: bool) -> str:
    w = re.sub(r"[{}\\]", "", word.strip())
    return w.upper() if upper else w


def _font(name: str) -> str:
    """The family libass is asked for: an asset font, an installed one (#162), otherwise Impact
    (part of Windows and macOS)."""
    if any(name.lower().replace(" ", "") in f.stem.lower() for f in fonts.asset_fonts()):
        return name
    found = fonts.find(name)
    return (fonts.family(found) or name) if found else "Impact"


# Left and right margin of the subtitle style; libass wraps a chunk within the rest of the width.
SUB_MARGIN = 60
# Centre of an extra text of the AI's edit: below the seam, above the subtitles
TEXT_Y = 860


def _font_file(name: str) -> Path | None:
    """The font file libass uses for ``name``: an asset or installed one, else the system's Impact."""
    return fonts.find(name) or platform.fallback_font()


def title_font_file(tcfg: dict) -> Path | None:
    """The hook's font: the one chosen (#162), else the first asset font, else Impact."""
    chosen = fonts.find(tcfg.get("font") or "")
    return chosen or next(iter(fonts.asset_fonts()), None) or platform.fallback_font()


def copy_fonts(fdir: Path, cfg: dict) -> None:
    """Asset fonts and an installed subtitle font next to the ASS file, for libass's fontsdir."""
    fdir.mkdir(parents=True, exist_ok=True)
    chosen = fonts.find(cfg.get("subtitles", {}).get("font", ""))
    for f in {*fonts.asset_fonts(), *([chosen] if chosen else [])}:
        # Contents only: system fonts on macOS carry flags that copy2 cannot set
        shutil.copyfile(f, fdir / f.name)


@lru_cache(maxsize=8)
def _measuring_font(path: str | None):
    """A Pillow font at 100 px and its line height; Pillow's own font where there is no file."""
    from PIL import ImageFont

    font = ImageFont.truetype(path, 100) if path else ImageFont.load_default(100)
    ascent, descent = font.getmetrics()
    return font, ascent + descent


def text_width(text: str, font: Path | None, size: float) -> float | None:
    """Width of ``text`` in pixels at the libass font size ``size``, without the outline.

    libass sizes a font by its line height (ascent + descent), so the width is scaled by that,
    not by the em size. None if the font cannot be read.
    """
    try:
        measure, line = _measuring_font(str(font) if font else None)
    except (ImportError, OSError):
        return None
    return measure.getlength(text) * size / line


def fit_size(words: list[str], font: Path | None, size: int, outline: int) -> int:
    """The font size at which the widest word of a chunk fits between the margins (#164).

    libass wraps a long chunk into several lines, but a single word wider than the frame runs
    out of it; only then the chunk gets smaller.
    """
    room = W - 2 * SUB_MARGIN - 2 * outline
    widest = max((text_width(w, font, size) or 0.0 for w in words), default=0.0)
    if widest <= room:
        return size
    return max(1, int(size * room / widest))


def has_hook(clip: dict, cfg: dict) -> bool:
    """Whether the hook has something to read; only emojis are none, in whatever font (#502)."""
    return any(unicodedata.category(c)[0] in "LNP" for c in title_text(clip, cfg))


def title_text(clip: dict, cfg: dict) -> str:
    """The hook as it is drawn, without characters the title font lacks.

    The title of a Twitch clip often has emojis, and Pillow draws a box for each of them.
    """
    text = _clean(clip.get("overlay") or clip.get("hook") or "", False).upper()
    font = title_font_file(cfg.get("title_overlay", {}))
    if not font:
        return text
    try:
        drawn = "".join(c if c.isspace() or _has_glyph(str(font), c) else " " for c in text)
    except (ImportError, OSError):
        return text
    return text if drawn == text else " ".join(drawn.split())


@lru_cache(maxsize=1024)
def _has_glyph(font: str, char: str) -> bool:
    """Whether the font draws ``char`` as something else than its box for missing characters."""
    measure, _ = _measuring_font(font)
    glyph, box = measure.getmask(char), measure.getmask("\U0010ffff")
    return (glyph.size, bytes(glyph)) != (box.size, bytes(box))


def make_title_png(text: str, cfg: dict, path: Path) -> bool:
    """Title as a PNG with a rounded box. False if Pillow is missing (then an ASS title without rounding)."""
    try:
        from PIL import Image, ImageDraw, ImageFont
    except ImportError:
        log.warning("Pillow missing, title without rounded corners (pip install pillow)")
        return False
    tcfg = cfg.get("title_overlay", {})
    ss = 2  # draw at double size and scale down so the rounding is smooth
    font_file = title_font_file(tcfg)
    if not font_file:
        log.warning("No title font found, title without rounded corners")
        return False
    font = ImageFont.truetype(str(font_file), tcfg.get("size", 110) * ss)
    pad_x, pad_y = tcfg.get("pad_x", 30) * ss, tcfg.get("pad_y", 14) * ss
    radius = tcfg.get("radius", 26) * ss
    max_w = (W - 80) * ss - 2 * pad_x
    probe = ImageDraw.Draw(Image.new("RGBA", (1, 1)))

    def bbox(t):
        bb = probe.multiline_textbbox((0, 0), t, font=font, align="center", spacing=8 * ss)
        return tuple(int(round(v)) for v in bb)

    # Set long titles a bit smaller first, only then wrap (like "ER KANN DIE UHR NICHT LESEN")
    base = tcfg.get("size", 110) * ss
    for size in range(base, int(base * 0.62), -4):
        font = ImageFont.truetype(str(font_file), size)
        b = bbox(text)
        if b[2] - b[0] <= max_w:
            break
    if b[2] - b[0] > max_w and " " in text:
        font = ImageFont.truetype(str(font_file), int(base * 0.8))
        words = text.split()
        best = min(
            range(1, len(words)), key=lambda i: abs(len(" ".join(words[:i])) - len(" ".join(words[i:])))
        )
        text = " ".join(words[:best]) + "\n" + " ".join(words[best:])
        b = bbox(text)
    tw, th = b[2] - b[0], b[3] - b[1]
    stroke = 6 * ss if tcfg.get("style", "box") != "box" else 0
    img = Image.new("RGBA", (tw + 2 * pad_x + 2 * stroke, th + 2 * pad_y + 2 * stroke), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    if tcfg.get("style", "box") == "box":
        d.rounded_rectangle((0, 0, img.width - 1, img.height - 1), radius=radius, fill=(255, 255, 255, 255))
        fill, stroke_fill = (0, 0, 0, 255), None
    else:
        fill, stroke_fill = (255, 255, 255, 255), (0, 0, 0, 255)
    d.multiline_text(
        (pad_x + stroke - b[0], pad_y + stroke - b[1]),
        text,
        font=font,
        fill=fill,
        align="center",
        spacing=8 * ss,
        stroke_width=stroke,
        stroke_fill=stroke_fill,
    )
    img.resize((img.width // ss, img.height // ss), Image.LANCZOS).save(path)
    return True


RNNOISE = "rnnoise-cb.rnnn"


def denoise_filter(cfg: dict, workdir: Path) -> str:
    """Filter chain against fan and background noise, applied to the original audio only.

    light:  FFT noise reduction, continuously learns steady noise (fans).
    strong: additionally an RNNoise model for general signals, which keeps game and voice sounds.
    """
    dcfg = cfg.get("denoise", {})
    mode = dcfg.get("mode", "light")
    if mode == "off":
        return ""
    fft = f"afftdn=nr={dcfg.get('light_nr', 12)}:nf=-40:tn=1"
    rnnoise = paths.current().models / RNNOISE
    if mode == "strong" and rnnoise.exists():
        # A relative model path in the working folder avoids escaping drive letters on Windows
        shutil.copy2(rnnoise, workdir / "denoise.rnnn")
        return f",arnndn=m=denoise.rnnn:mix={dcfg.get('strong_mix', 0.85)},{fft}"
    return "," + fft


def seam_y(layout: str, cfg: dict) -> int:
    """Height of the line between camera and game (or the matching spot without a game)."""
    if layout == "blur":
        fg_h = int(W * geometry.blur_fg_zoom(cfg) * 9 / 16)
        return (H - fg_h) // 2
    return geometry.split_cam_height(cfg)


def warn_missing_files(cfg: dict) -> None:
    """Say once per run which configured images or videos the clips will go without (#220)."""
    ocfg = cfg.get("overlay", {})
    wanted = {
        "Overlay": ocfg.get("file")
        if ocfg.get("enabled", True) and ocfg.get("source", "image") == "image"
        else None,
        "Endcard": cfg.get("endcard"),
    }
    for what, file in wanted.items():
        if file and not (path := paths.current().asset(file)).exists():
            log.warning("%s not found, clips are rendered without it: %s", what, path)


def _title_y(layout: str, cfg: dict) -> int:
    """Centre for the ASS fallback title."""
    return seam_y(layout, cfg)


def hook_y(clip: dict) -> int | None:
    """Centre of the hook moved by hand for this clip (#225); ``None`` follows the seam."""
    own = clip.get("hook_y")
    return int(own) if own is not None else None


def hook_segments(clip: dict, segments: list[dict]) -> list[dict]:
    """The parts of ``segments`` that show the hook (#313): all, or those in ``hook_start``–``hook_end``.

    The times count from the start of the finished clip, like the segments. ``hook_spans`` (only in
    the AI's edit, #471) lists when the hook shows instead, each with its own centre ``y`` or None.
    """
    if (spans := clip.get("hook_spans")) is not None:
        parts = [
            {**s, "start": max(s["start"], a["start"]), "end": min(s["end"], a["end"]), "hook_y": a["y"]}
            for a in spans
            for s in segments
        ]
        return [p for p in parts if p["end"] - p["start"] > 0.01]
    first, last = clip.get("hook_start"), clip.get("hook_end")
    if first is None and last is None:
        return segments
    a = float(first or 0)
    cut = [
        {**s, "start": max(s["start"], a), "end": s["end"] if last is None else min(s["end"], float(last))}
        for s in segments
    ]
    return [s for s in cut if s["end"] - s["start"] > 0.01]


def subtitle_y(clip: dict, cfg: dict) -> int:
    """Centre of the subtitles: moved by hand for this clip (#225), else ``subtitles.y``."""
    own = clip.get("subtitle_y")
    return int(own) if own is not None else int(cfg.get("subtitles", {}).get("y", 1150))


def build_ass(
    words: list[dict],
    clip: dict,
    segments: list[dict],
    cfg: dict,
    ass_title: bool = True,
    height: int = H,
) -> str:
    """Subtitles (and the fallback title) as ASS for a 1080 pixel wide frame.

    ``height`` is the frame's height at that width: a video that is not 9:16 (#230) keeps its
    shape, and the subtitles keep their size relative to the width and their relative height.
    """
    sub, tcfg = cfg["subtitles"], cfg.get("title_overlay", {})
    font = _font(sub["font"])
    size, out = sub["size"], sub["outline"]
    tsize = tcfg.get("size", 72)
    if tcfg.get("style", "box") == "box":
        title_style = (
            f"Style: Title,{font},{tsize},&H00000000,&H000000FF,&H00FFFFFF,&H00FFFFFF,"
            f"0,0,0,0,100,100,0,0,3,20,0,5,40,40,0,1"
        )
    else:
        title_style = (
            f"Style: Title,{font},{tsize},&H00FFFFFF,&H000000FF,&H00000000,&H64000000,"
            f"0,0,0,0,100,100,0,0,1,6,0,5,40,40,0,1"
        )
    header = f"""[Script Info]
ScriptType: v4.00+
PlayResX: {W}
PlayResY: {height}
WrapStyle: 0
ScaledBorderAndShadow: yes

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Sub,{font},{size},{sub["color"]},&H000000FF,&H00000000,&H64000000,0,0,0,0,100,100,0,0,1,{out},2,5,60,60,0,1
{title_style}

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
"""
    lines = []
    title = title_text(clip, cfg)
    if title and tcfg.get("enabled", True) and ass_title:
        # At the seam between camera and game, for the whole clip unless it has times (#313)
        moved = hook_y(clip)
        for seg in hook_segments(clip, segments):
            own = seg.get("hook_y") or moved
            y = own if own is not None else _title_y(seg["layout"], cfg)
            lines.append(
                f"Dialogue: 1,{_ass_time(seg['start'])},{_ass_time(seg['end'])},Title,,0,0,0,,"
                f"{{\\pos({W // 2},{y})}}{title}"
            )
    if sub.get("enabled", True):
        clip_start, clip_end = clip["start"], clip["end"]
        ws = [w for w in words if w["end"] > clip_start and w["start"] < clip_end and w["word"].strip()]
        chunks, cur = [], []
        for w in ws:
            if cur and (
                len(cur) >= sub["words_per_chunk"]
                or w["start"] - cur[-1]["end"] > 0.6
                or w.get("y") != cur[-1].get("y")
            ):
                chunks.append(cur)
                cur = []
            cur.append(w)
        if cur:
            chunks.append(cur)
        hl, usual_y = _bgr(sub["highlight_color"]), subtitle_y(clip, cfg)
        upper = sub.get("uppercase", True)
        font_file = _font_file(font)
        events = []
        for chunk in chunks:
            cleaned = [_clean(x["word"], upper) for x in chunk]
            y = round((chunk[0].get("y") or usual_y) * height / H)  # a word's own: AI's edit (#471)
            fs = fit_size(cleaned, font_file, size, out)
            # \r goes back to the style, so a smaller chunk sets its size again after it.
            start_tag, reset = ("", "{\\r}") if fs == size else (f"{{\\fs{fs}}}", f"{{\\r\\fs{fs}}}")
            for i, w in enumerate(chunk):
                s = w["start"] - clip_start
                e = (chunk[i + 1]["start"] if i + 1 < len(chunk) else w["end"] + 0.15) - clip_start
                text = start_tag + " ".join(
                    (f"{{\\c{hl}}}{word}{reset}" if j == i else word) for j, word in enumerate(cleaned)
                )
                events.append([s, e, text, y])
        # libass would stack overlapping events on top of each other
        for k in range(len(events) - 1):
            events[k][1] = min(events[k][1], events[k + 1][0])
        for s, e, text, y in events:
            lines.append(
                f"Dialogue: 0,{_ass_time(s)},{_ass_time(max(e, s + 0.05))},Sub,,0,0,0,,"
                f"{{\\pos({W // 2},{y})}}{text}"
            )
    for text in clip.get("texts") or []:  # only in the AI's edit (ai_cut_render.py)
        lines.append(
            f"Dialogue: 2,{_ass_time(text['start'])},{_ass_time(text['end'])},Sub,,0,0,0,,"
            f"{{\\pos({W // 2},{text.get('y') or TEXT_Y})}}{_clean(text['text'], True)}"
        )
    return header + "\n".join(lines) + "\n"


def _cover(src: dict, w: int, h: int) -> str:
    """A part of the source that fills ``w``×``h``; what is over is cropped."""
    return (
        f"crop={src['w']}:{src['h']}:{src['x']}:{src['y']},"
        f"scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}"
    )


def _chain(layout: str, params: dict, cfg: dict, inp: str, out: str, k: int) -> str:
    """Filter chain for one layout from label inp to label out, from the steps in ``geometry.py``."""
    if params.get("ready"):  # drawn before (ai_cut_render.py)
        return f"[{inp}]null[{out}]"
    ops = geometry.layout_ops(layout, params, cfg)
    if layout in ("crop", "fullcam") and ops[0].src and ops[0].fit == "cover":
        return f"[{inp}]{_cover(ops[0].src, W, H)},setsar=1[{out}]"
    if layout == "crop":
        cx = ops[0].center_x
        return f"[{inp}]scale=-2:{H},crop={W}:{H}:'min(max(iw*{cx}-{W}/2,0),iw-{W})':0,setsar=1[{out}]"
    if layout == "fullcam":
        src = ops[0].src
        return f"[{inp}]crop={src['w']}:ih:{src['x']}:0,scale={W}:{H},setsar=1[{out}]"
    if layout == "split":
        cam, game = ops
        ch, gh = cam.box[3], game.box[3]
        game_part = _cover(game.src, W, gh) if game.src else f"scale=-2:{gh},crop={W}:{gh}"
        return (
            f"[{inp}]split=2[a{k}][b{k}];"
            f"[a{k}]{_cover(cam.src, W, ch)}[cam{k}];"
            f"[b{k}]{game_part}[game{k}];"
            f"[cam{k}][game{k}]vstack,setsar=1[{out}]"
        )
    back, front = ops
    return (
        f"[{inp}]split=2[bg{k}][fg{k}];"
        f"[bg{k}]scale={W}:{H}:force_original_aspect_ratio=increase,crop={W}:{H},"
        f"gblur=sigma={back.blur},eq=brightness={back.brightness}[bgb{k}];"
        f"[fg{k}]scale={front.zoomed}:-2,crop='min(iw,{W})':ih[fgs{k}];"
        f"[bgb{k}][fgs{k}]overlay=(W-w)/2:(H-h)/2,setsar=1[{out}]"
    )


def build_video_filter(
    segments: list[dict],
    cfg: dict,
    title_input: int | None = None,
    logo_input: int | None = None,
    logo: "Logo | None" = None,
    hook_center: int | None = None,
    hook_segs: list[dict] | None = None,
) -> str:
    """One filter graph: layout per segment, the logo (#221), the title next to it, subtitles.

    ``hook_segs`` is when the title shows (:func:`hook_segments`), by default all the time.
    """
    n = len(segments)
    if n == 1:
        s = segments[0]
        parts = [_chain(s["layout"], s["params"], cfg, "0:v", "base", 0)]
    else:
        parts = [f"[0:v]split={n}" + "".join(f"[in{k}]" for k in range(n))]
        for k, s in enumerate(segments):
            parts.append(f"[in{k}]trim=start={s['start']:.3f}:end={s['end']:.3f},setpts=PTS-STARTPTS[t{k}]")
            parts.append(_chain(s["layout"], s["params"], cfg, f"t{k}", f"s{k}", k))
        parts.append("".join(f"[s{k}]" for k in range(n)) + f"concat=n={n}:v=1:a=0[base]")
    cur = "base"

    def overlay_per_segment(src: str, prefix: str, y_expr, only=None, x_expr="(W-w)/2", of=segments) -> None:
        nonlocal cur
        segs = [(k, s) for k, s in enumerate(of) if only is None or only(s)]
        if not segs:
            return
        if len(segs) > 1:
            parts.append(f"[{src}]split={len(segs)}" + "".join(f"[{prefix}i{k}]" for k, _ in segs))
        for k, s in segs:
            label = f"[{prefix}i{k}]" if len(segs) > 1 else f"[{src}]"
            parts.append(
                f"[{cur}]{label}overlay=x={x_expr}:y={y_expr(s)}:"
                f"enable='between(t,{s['start']:.3f},{s['end']:.3f})'[{prefix}{k}]"
            )
            cur = f"{prefix}{k}"

    def seam(s: dict) -> int:
        return seam_y(s["layout"], cfg)

    with_logo = logo is not None and logo_input is not None
    if with_logo:
        src = f"{logo_input}:v"
        if logo.scaled:
            parts.append(f"[{src}]scale={logo.w}:{logo.h}[lgs]")
            src = "lgs"
        overlay_per_segment(
            src, "br", lambda s: logo.y(seam(s)), lambda s: logo.shown(s["layout"]), logo.x_expr
        )
    tin = f"{title_input}:v"
    titled = segments if hook_segs is None else hook_segs
    if title_input is not None:
        tcfg = cfg.get("title_overlay", {})
        gap = tcfg.get("gap", 18)
        below = tcfg.get("position", "above") == "below"

        def edge(s: dict) -> int:
            return logo.hook_edge(s["layout"], seam(s), gap, below) if with_logo else seam(s)

        def title_y(s: dict) -> str:
            # Moved by the AI's edit for this part (#471), or by hand (#225) for every layout
            centre = s.get("hook_y") or hook_center
            if centre is not None:
                return f"{centre}-h/2"
            return str(edge(s) + gap) if below else f"{edge(s) - gap}-h"

        overlay_per_segment(tin, "tt", title_y, of=titled)
    parts.append(f"[{cur}]subtitles=subs.ass[v]")
    return ";".join(parts)


def _pixels(rect: dict, width: int, height: int) -> dict:
    """A rectangle in 0–1 of the source as even pixels inside it."""
    w = min(max(2, round(rect["w"] * width) // 2 * 2), width)
    h = min(max(2, round(rect["h"] * height) // 2 * 2), height)
    x = min(max(0, round(rect["x"] * width) // 2 * 2), width - w)
    y = min(max(0, round(rect["y"] * height) // 2 * 2), height - h)
    return {"x": x, "y": y, "w": w, "h": h}


def _segment_params(seg: dict, video: Path) -> dict:
    """Layout parameters of a segment from the editor (#306): its ``crop`` in pixels of the source."""
    crop = seg.get("crop") or {}
    if not crop and seg["layout"] != "fullcam":
        return {}
    from .facecam import probe_size

    width, height = probe_size(str(video))
    params = _pixels(crop["facecam"], width, height) if crop.get("facecam") else {}
    if seg["layout"] == "fullcam" and not params:
        w = min(width, round(height * W / H) // 2 * 2)
        params = {"x": (width - w) // 4 * 2, "w": w}  # the middle of the picture
    if crop.get("game"):
        params["game"] = _pixels(crop["game"], width, height)
    return params


def plan_layout(video: Path, clip: dict, cfg: dict) -> list[dict]:
    """[{start, end, layout, params}] with times relative to the clip start.

    Segments of the editor with a layout keep it (#306); the rest of the clip is planned as before.
    A range between two segments (only in the uncut video of the Resolve package) belongs to the
    one before it.
    """
    start, end = clip["start"], clip["end"]
    parts: list[dict] = []
    for seg in clip.get("segments") or []:
        if seg["end"] <= start or seg["start"] >= end:
            continue
        look = {k: seg[k] for k in ("layout", "crop") if seg.get(k)}
        if not parts or parts[-1]["look"] != look:
            parts.append({"start": seg["start"] if parts else start, "look": look})
    if not any(p["look"].get("layout") for p in parts):
        return _auto_layout(video, clip, cfg)
    out = []
    for k, p in enumerate(parts):
        s, e = p["start"], parts[k + 1]["start"] if k + 1 < len(parts) else end
        if p["look"].get("layout"):
            planned = [{"start": 0.0, "end": e - s, **p["look"], "params": _segment_params(p["look"], video)}]
            planned[0].pop("crop", None)
        else:
            planned = _auto_layout(video, {**clip, "start": s, "end": e}, cfg)
        out += [{**q, "start": q["start"] + s - start, "end": q["end"] + s - start} for q in planned]
    return out


def _auto_layout(video: Path, clip: dict, cfg: dict) -> list[dict]:
    """The layout from the settings, or from the camera found in the picture."""
    layout = cfg.get("layout", "auto")
    dur = clip["end"] - clip["start"]
    if layout == "auto" and (cfg.get("camera") or {}).get("source") == "none":
        layout = "blur"  # streams without a camera: no face detection (#133)
    if layout == "auto":
        from .facecam import plan_segments

        try:
            return plan_segments(video, clip["start"], clip["end"], cfg, W, H, geometry.split_cam_height(cfg))
        except Exception as e:  # noqa: BLE001
            log.warning("Camera detection failed (%s), using blur", str(e)[:200])
            layout = "blur"
    return [{"start": 0.0, "end": dur, "layout": layout, "params": {}}]


FMT = "aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo"


def picture(
    clip: dict, words: list[dict], segments: list[dict], workdir: Path, cfg: dict
) -> tuple[list, str]:
    """The inputs after the video (input 0) and the filter graph to ``[v]`` for the clip's picture.

    Writes the hook image, the subtitles and their fonts to ``workdir``, where ffmpeg must run.
    """
    title = title_text(clip, cfg)
    png = workdir / "title.png"
    use_png = (
        bool(title) and cfg.get("title_overlay", {}).get("enabled", True) and make_title_png(title, cfg, png)
    )
    (workdir / "subs.ass").write_text(
        build_ass(words, clip, segments, cfg, ass_title=not use_png), encoding="utf-8"
    )
    # Copy fonts next to the ASS file: relative paths avoid escaping drive letters
    copy_fonts(workdir / "fonts", cfg)

    inputs: list = []
    idx = 1
    title_in = logo_in = None
    if use_png:
        inputs += ["-i", png.resolve()]
        title_in, idx = idx, idx + 1
    from . import logo as logo_mod

    logo = logo_mod.load(cfg)
    if logo:
        inputs += ["-i", logo.path.resolve()]
        logo_in = idx
    graph = build_video_filter(
        segments,
        cfg,
        title_in,
        logo_in,
        logo,
        hook_center=hook_y(clip),
        hook_segs=hook_segments(clip, segments),
    ).replace("subtitles=subs.ass", "subtitles=subs.ass:fontsdir=fonts")
    return inputs, graph


def render_clip(
    video: Path,
    clip: dict,
    words: list[dict],
    out: Path,
    workdir: Path,
    cfg: dict,
    segments: list[dict] | None = None,
    *,
    progress: Callable[[float], None] | None = None,
) -> list[dict]:
    """Renders the clip with the original audio (denoised, normalized), without music and effects.

    Returns the layout segments so a second render (Resolve package) can reuse them.
    """
    workdir.mkdir(parents=True, exist_ok=True)
    start, end = clip["start"], clip["end"]
    segments = segments if segments is not None else plan_layout(video, clip, cfg)
    overlays, vf = picture(clip, words, segments, workdir, cfg)
    inputs = ["-ss", f"{start:.2f}", "-to", f"{end:.2f}", "-i", video.resolve(), *overlays]
    idx = 1 + overlays.count("-i")

    loud = "loudnorm=I=-14:TP=-1.5:LRA=11" if cfg.get("loudnorm", True) else "anull"
    graph = vf + f";[0:a:0]{FMT}{denoise_filter(cfg, workdir)},{loud},alimiter=limit=0.95[aclip]"
    vmap, amap = "[v]", "[aclip]"
    endcard = paths.current().asset(cfg["endcard"]) if cfg.get("endcard") else None
    if endcard and endcard.exists():
        inputs += ["-i", endcard.resolve()]
        graph += (
            f";[v]fps=60,format=yuv420p[vc];[{idx}:v:0]scale={W}:{H},setsar=1,fps=60,format=yuv420p[ev];"
            f"[{idx}:a:0]{FMT}[ea];[vc][aclip][ev][ea]concat=n=2:v=1:a=1[vo][ao]"
        )
        vmap, amap = "[vo]", "[ao]"

    with finished_video(out) as tmp:
        cmd = [
            ffmpeg(),
            "-y",
            "-v",
            "error",
            *inputs,
            "-filter_complex",
            graph,
            "-map",
            vmap,
            "-map",
            amap,
            # The VOD's chapters (length: whole stream) would otherwise skew the clip length in players
            "-map_chapters",
            "-1",
            "-map_metadata",
            "-1",
            "-dn",
            *video_codec(cfg.get("encoder", "auto")),
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "160k",
            "-movflags",
            "+faststart",
            tmp.resolve(),
        ]
        if progress:
            run_ffmpeg(cmd, end - start, progress, cwd=workdir)
        else:
            run(cmd, cwd=workdir)
    return segments


def music_lufs(clip: dict, cfg: dict) -> int:
    """Loudness of the music: the clip's own value (#260), else ``audio.music_lufs``."""
    own = clip.get("music_lufs")
    return int(own) if own is not None else int(cfg.get("audio", {}).get("music_lufs", -30))


def music_trim(clip: dict, dur: float) -> str:
    """The filter that cuts ``dur`` seconds of music, from the clip's ``music_offset`` on (#314)."""
    at = float(clip.get("music_offset") or 0)
    if at <= 0:
        return f"atrim=0:{dur:.2f}"
    return f"atrim={at:.2f}:{at + dur:.2f},asetpts=PTS-STARTPTS"


def add_music(clean: Path, clip: dict, out: Path, cfg: dict) -> bool:
    """Puts music and sound effects under the finished clip. The video is copied, not re-encoded.

    The music is also lowered while someone speaks (sidechain ducking).
    """
    acfg = cfg.get("audio", {})
    music = clip.get("music_path") if acfg.get("music", True) else None
    sfx = clip.get("sfx_paths", []) if acfg.get("sfx", True) else []
    if not music and not sfx:
        return False
    dur = clip["end"] - clip["start"]
    inputs = ["-i", clean.resolve()]
    af = [f"[0:a:0]{FMT},asplit=2[orig][key]"]
    mix = ["[orig]"]
    idx = 1
    if music:
        inputs += ["-stream_loop", "-1", "-i", Path(music).resolve()]
        fade = max(0.0, dur - 1.5)
        # Each track is first brought to the same loudness so "subtle" does not depend on its mastering
        af.append(
            f"[{idx}:a:0]{FMT},{music_trim(clip, dur)},"
            f"loudnorm=I={music_lufs(clip, cfg)}:TP=-8:LRA=11,{FMT},"
            f"afade=t=in:d=0.4,afade=t=out:st={fade:.2f}:d=1.5[mraw]"
        )
        if acfg.get("ducking", True):
            af.append("[mraw][key]sidechaincompress=threshold=0.03:ratio=3:attack=40:release=600[mus]")
        else:
            af.append("[key]anullsink;[mraw]anull[mus]")
        mix.append("[mus]")
        idx += 1
    else:
        af.append("[key]anullsink")
    for k, fx in enumerate(sfx):
        inputs += ["-i", Path(fx["path"]).resolve()]
        ms = int(max(0.0, fx["at"]) * 1000)
        af.append(f"[{idx}:a:0]{FMT},volume={acfg.get('sfx_volume', 0.8)},adelay={ms}:all=1[fx{k}]")
        mix.append(f"[fx{k}]")
        idx += 1
    af.append("".join(mix) + f"amix=inputs={len(mix)}:duration=first:normalize=0,alimiter=limit=0.95[a]")
    with finished_video(out) as tmp:
        run(
            [
                ffmpeg(),
                "-y",
                "-v",
                "error",
                *inputs,
                "-filter_complex",
                ";".join(af),
                "-map",
                "0:v:0",
                "-map",
                "[a]",
                "-c:v",
                "copy",
                "-c:a",
                "aac",
                "-b:a",
                "160k",
                "-map_chapters",
                "-1",
                "-map_metadata",
                "-1",
                "-movflags",
                "+faststart",
                tmp.resolve(),
            ]
        )
    return True
