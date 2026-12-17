"""Portrait render (1080x1920): layout per segment, title, subtitles, music, sound effects."""

import re
import shutil
from collections.abc import Callable
from functools import lru_cache
from pathlib import Path

from . import fonts, paths, platform
from .util import ffmpeg, log, run, run_ffmpeg

W, H = 1080, 1920


def fonts_dir() -> Path:
    return paths.current().fonts


@lru_cache(maxsize=1)
def video_codec(pref: str) -> tuple[str, ...]:
    if pref in ("auto", "nvenc"):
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
                    "-c:v",
                    "h264_nvenc",
                    "-f",
                    "null",
                    "-",
                ]
            )
            log.info("Encoder: h264_nvenc")
            return ("-c:v", "h264_nvenc", "-preset", "p5", "-rc", "vbr", "-cq", "21", "-b:v", "0")
        except RuntimeError:
            if pref == "nvenc":
                raise
    log.info("Encoder: libx264")
    return ("-c:v", "libx264", "-preset", "medium", "-crf", "20")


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
        fg_h = int(W * cfg.get("blur_fg_zoom", 1.0) * 9 / 16)
        return (H - fg_h) // 2
    return cfg.get("split_cam_height", 620)


@lru_cache(maxsize=2)
def brand_band(path: str) -> tuple[int, int, int] | None:
    """(line, top, bottom) of the overlay content in the 1080x1920 frame. The line is the row
    left of the lettering that is filled the most."""
    try:
        import numpy as np
        from PIL import Image
    except ImportError:
        return None
    alpha = np.asarray(Image.open(path).convert("RGBA"))[:, :, 3]
    rows = np.where(alpha.max(axis=1) > 0)[0]
    if len(rows) == 0:
        return None
    left = (alpha[:, : alpha.shape[1] // 3] > 128).sum(axis=1)
    line = int(np.argmax(left)) if left.max() > 0 else int((rows[0] + rows[-1]) // 2)
    return line, int(rows[0]), int(rows[-1])


def _brand(cfg: dict) -> tuple[Path, tuple[int, int, int]] | None:
    ocfg = cfg.get("overlay", {})
    if not ocfg.get("enabled", True) or not ocfg.get("file"):
        return None
    path = paths.current().asset(ocfg["file"])
    if not path.exists():
        return None
    band = brand_band(str(path))
    return (path, band) if band else None


def warn_missing_files(cfg: dict) -> None:
    """Say once per run which configured images or videos the clips will go without (#220)."""
    ocfg = cfg.get("overlay", {})
    wanted = {
        "Overlay": ocfg.get("file") if ocfg.get("enabled", True) else None,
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
    title = _clean(clip.get("overlay") or clip.get("hook") or "", False).upper()
    if title and tcfg.get("enabled", True) and ass_title:
        # The title stays for the whole clip, at the seam between camera and game
        moved = hook_y(clip)
        for seg in segments:
            y = moved if moved is not None else _title_y(seg["layout"], cfg)
            lines.append(
                f"Dialogue: 1,{_ass_time(seg['start'])},{_ass_time(seg['end'])},Title,,0,0,0,,"
                f"{{\\pos({W // 2},{y})}}{title}"
            )
    if sub.get("enabled", True):
        clip_start, clip_end = clip["start"], clip["end"]
        ws = [w for w in words if w["end"] > clip_start and w["start"] < clip_end and w["word"].strip()]
        chunks, cur = [], []
        for w in ws:
            if cur and (len(cur) >= sub["words_per_chunk"] or w["start"] - cur[-1]["end"] > 0.6):
                chunks.append(cur)
                cur = []
            cur.append(w)
        if cur:
            chunks.append(cur)
        hl, y = _bgr(sub["highlight_color"]), round(subtitle_y(clip, cfg) * height / H)
        upper = sub.get("uppercase", True)
        font_file = _font_file(font)
        events = []
        for chunk in chunks:
            cleaned = [_clean(x["word"], upper) for x in chunk]
            fs = fit_size(cleaned, font_file, size, out)
            # \r goes back to the style, so a smaller chunk sets its size again after it.
            start_tag, reset = ("", "{\\r}") if fs == size else (f"{{\\fs{fs}}}", f"{{\\r\\fs{fs}}}")
            for i, w in enumerate(chunk):
                s = w["start"] - clip_start
                e = (chunk[i + 1]["start"] if i + 1 < len(chunk) else w["end"] + 0.15) - clip_start
                text = start_tag + " ".join(
                    (f"{{\\c{hl}}}{word}{reset}" if j == i else word) for j, word in enumerate(cleaned)
                )
                events.append([s, e, text])
        # libass would stack overlapping events on top of each other
        for k in range(len(events) - 1):
            events[k][1] = min(events[k][1], events[k + 1][0])
        for s, e, text in events:
            lines.append(
                f"Dialogue: 0,{_ass_time(s)},{_ass_time(max(e, s + 0.05))},Sub,,0,0,0,,"
                f"{{\\pos({W // 2},{y})}}{text}"
            )
    return header + "\n".join(lines) + "\n"


def _chain(layout: str, params: dict, cfg: dict, inp: str, out: str, k: int) -> str:
    """Filter chain for one layout from label inp to label out."""
    if layout == "crop":
        cx = cfg.get("crop_center_x", 0.5)
        return f"[{inp}]scale=-2:{H},crop={W}:{H}:'min(max(iw*{cx}-{W}/2,0),iw-{W})':0,setsar=1[{out}]"
    if layout == "fullcam":
        return f"[{inp}]crop={params['w']}:ih:{params['x']}:0,scale={W}:{H},setsar=1[{out}]"
    if layout == "split":
        fc, ch = params or cfg["facecam"], cfg.get("split_cam_height", 640)
        gh = H - ch
        return (
            f"[{inp}]split=2[a{k}][b{k}];"
            f"[a{k}]crop={fc['w']}:{fc['h']}:{fc['x']}:{fc['y']},"
            f"scale={W}:{ch}:force_original_aspect_ratio=increase,crop={W}:{ch}[cam{k}];"
            f"[b{k}]scale=-2:{gh},crop={W}:{gh}[game{k}];"
            f"[cam{k}][game{k}]vstack,setsar=1[{out}]"
        )
    zoom = cfg.get("blur_fg_zoom", 1.0)
    fw = int(W * zoom) // 2 * 2
    return (
        f"[{inp}]split=2[bg{k}][fg{k}];"
        f"[bg{k}]scale={W}:{H}:force_original_aspect_ratio=increase,crop={W}:{H},"
        f"gblur=sigma=30,eq=brightness=-0.1[bgb{k}];"
        f"[fg{k}]scale={fw}:-2,crop='min(iw,{W})':ih[fgs{k}];"
        f"[bgb{k}][fgs{k}]overlay=(W-w)/2:(H-h)/2,setsar=1[{out}]"
    )


def build_video_filter(
    segments: list[dict],
    cfg: dict,
    title_input: int | None = None,
    brand_input: int | None = None,
    brand_band_: tuple | None = None,
    hook_center: int | None = None,
) -> str:
    """One filter graph: layout per segment, name overlay on the seam, title next to it, subtitles."""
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

    def overlay_per_segment(inp: int, prefix: str, y_expr, only=None) -> None:
        nonlocal cur
        segs = [(k, s) for k, s in enumerate(segments) if only is None or only(s)]
        if not segs:
            return
        if len(segs) > 1:
            parts.append(f"[{inp}:v]split={len(segs)}" + "".join(f"[{prefix}i{k}]" for k, _ in segs))
        for k, s in segs:
            src = f"[{prefix}i{k}]" if len(segs) > 1 else f"[{inp}:v]"
            parts.append(
                f"[{cur}]{src}overlay=x=(W-w)/2:y={y_expr(s)}:"
                f"enable='between(t,{s['start']:.3f},{s['end']:.3f})'[{prefix}{k}]"
            )
            cur = f"{prefix}{k}"

    # Name overlay only where camera and game/screen are visible together
    with_brand = (lambda s: s["layout"] == "split") if brand_input is not None else (lambda s: False)
    line, top, bottom = brand_band_ or (0, 0, 0)
    if brand_input is not None:
        # The overlay is a full 1080x1920 image: shift it so its line sits on the seam
        overlay_per_segment(brand_input, "br", lambda s: seam_y(s["layout"], cfg) - line, with_brand)
    if title_input is not None and hook_center is not None:
        # Moved by hand (#225): the same height in every layout
        overlay_per_segment(title_input, "tt", lambda s: f"{hook_center}-h/2")
    elif title_input is not None:
        tcfg = cfg.get("title_overlay", {})
        gap = tcfg.get("gap", 18)
        if tcfg.get("position", "above") == "below":
            overlay_per_segment(
                title_input,
                "tt",
                lambda s: seam_y(s["layout"], cfg) + gap + ((bottom - line) if with_brand(s) else 0),
            )
        else:
            overlay_per_segment(
                title_input,
                "tt",
                lambda s: f"{seam_y(s['layout'], cfg) - gap - ((line - top) if with_brand(s) else 0)}-h",
            )
    parts.append(f"[{cur}]subtitles=subs.ass[v]")
    return ";".join(parts)


def plan_layout(video: Path, clip: dict, cfg: dict) -> list[dict]:
    layout = cfg.get("layout", "auto")
    dur = clip["end"] - clip["start"]
    if layout == "auto" and (cfg.get("camera") or {}).get("source") == "none":
        layout = "blur"  # streams without a camera: no face detection (#133)
    if layout == "auto":
        from .facecam import plan_segments

        try:
            return plan_segments(
                video, clip["start"], clip["end"], cfg, W, H, cfg.get("split_cam_height", 640)
            )
        except Exception as e:  # noqa: BLE001
            log.warning("Camera detection failed (%s), using blur", str(e)[:200])
            layout = "blur"
    return [{"start": 0.0, "end": dur, "layout": layout, "params": {}}]


FMT = "aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo"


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
    title = _clean(clip.get("overlay") or clip.get("hook") or "", False).upper()
    png = workdir / "title.png"
    use_png = (
        bool(title) and cfg.get("title_overlay", {}).get("enabled", True) and make_title_png(title, cfg, png)
    )
    (workdir / "subs.ass").write_text(
        build_ass(words, clip, segments, cfg, ass_title=not use_png), encoding="utf-8"
    )
    # Copy fonts next to the ASS file: relative paths avoid escaping drive letters
    fdir = workdir / "fonts"
    copy_fonts(fdir, cfg)

    inputs = ["-ss", f"{start:.2f}", "-to", f"{end:.2f}", "-i", video.resolve()]
    idx = 1
    title_in = brand_in = None
    if use_png:
        inputs += ["-i", png.resolve()]
        title_in, idx = idx, idx + 1
    brand = _brand(cfg)
    if brand:
        inputs += ["-i", brand[0].resolve()]
        brand_in, idx = idx, idx + 1
    vf = build_video_filter(
        segments, cfg, title_in, brand_in, brand[1] if brand else None, hook_center=hook_y(clip)
    ).replace("subtitles=subs.ass", "subtitles=subs.ass:fontsdir=fonts")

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

    tmp = out.with_name(out.stem + ".part.mp4")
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
    tmp.replace(out)
    return segments


def music_lufs(clip: dict, cfg: dict) -> int:
    """Loudness of the music: the clip's own value (#260), else ``audio.music_lufs``."""
    own = clip.get("music_lufs")
    return int(own) if own is not None else int(cfg.get("audio", {}).get("music_lufs", -30))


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
            f"[{idx}:a:0]{FMT},atrim=0:{dur:.2f},"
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
    tmp = out.with_name(out.stem + ".part.mp4")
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
    tmp.replace(out)
    return True
