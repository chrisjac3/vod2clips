"""The logo (#221; ``overlay`` in the settings file): an image with transparency on the clip.

Without a position the image is centred and its line sits on the seam between camera and game,
as the original pipeline's full-frame 1080x1920 overlay does. With ``x`` and ``y`` (the centre in
the 1080x1920 frame) it stays at that place, and ``width`` scales it. It shows in the split
layout only, or in every layout with ``layouts: "all"``.

With ``source: "name"`` the logo is the channel name, drawn in one of ``NAME_STYLES`` with the
hook's font; there is no image file then.
"""

import hashlib
import threading
from dataclasses import dataclass
from functools import lru_cache
from pathlib import Path

from . import paths
from .render import H, W, title_font_file

# Drawing of the name styles; the settings preview draws them the same way (`settings/logo.ts`).
NAME_STYLES = ("outline", "box", "handle")
NAME_SIZE = 80
NAME_STROKE = 8
NAME_PAD = (32, 14)
NAME_SHADOW = 5
_DRAWING = threading.Lock()  # clips render in parallel and share the file


def channel_name(cfg: dict) -> str:
    """The name to draw: the display name for the prompt, else the channel's login name."""
    shown = str((cfg.get("prompt") or {}).get("channel_name") or "").strip()
    return shown or str(cfg.get("channel") or "").strip()


def draw_name(name: str, style: str, font_file: Path | None):
    """The channel name as a transparent RGBA image in a style of ``NAME_STYLES``."""
    from PIL import Image, ImageDraw, ImageFont

    font = ImageFont.truetype(str(font_file), NAME_SIZE) if font_file else ImageFont.load_default(NAME_SIZE)
    text = f"@{name}" if style == "handle" else name
    probe = ImageDraw.Draw(Image.new("RGBA", (1, 1)))
    stroke = NAME_STROKE if style == "outline" else 0
    left, top, right, bottom = probe.textbbox((0, 0), text, font=font, stroke_width=stroke)
    pad_x, pad_y = NAME_PAD if style == "box" else (0, 0)
    shadow = NAME_SHADOW if style == "handle" else 0
    w, h = right - left + 2 * pad_x + shadow, bottom - top + 2 * pad_y + shadow
    img = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    at = (pad_x - left, pad_y - top)
    if style == "box":
        d.rounded_rectangle((0, 0, w - 1, h - 1), radius=h // 2, fill=(0, 0, 0, 180))
    if shadow:
        d.text((at[0] + shadow, at[1] + shadow), text, font=font, fill=(0, 0, 0, 150))
    d.text(at, text, font=font, fill=(255, 255, 255, 255), stroke_width=stroke, stroke_fill=(0, 0, 0, 255))
    return img


def name_png(cfg: dict) -> Path | None:
    """The name logo as a PNG in the data folder, drawn once per name, style and font."""
    ocfg = cfg.get("overlay", {})
    name = channel_name(cfg)
    style = ocfg.get("name_style", "outline")
    if not name or style not in NAME_STYLES:
        return None
    try:
        import PIL  # noqa: F401
    except ImportError:
        return None
    font_file = title_font_file(cfg.get("title_overlay", {}))
    key = hashlib.sha1(f"{name}\0{style}\0{font_file}".encode()).hexdigest()[:12]
    path = paths.current().data / "logo" / f"name-{style}-{key}.png"
    with _DRAWING:
        if not path.exists():
            path.parent.mkdir(parents=True, exist_ok=True)
            part = path.with_suffix(".part.png")  # an interrupted write leaves no broken logo
            draw_name(name, style, font_file).save(part)
            part.replace(path)
    return path


@lru_cache(maxsize=4)
def image_info(path: str) -> tuple[int, int, int, int, int] | None:
    """(width, height, line, top, bottom) of an image. ``top`` and ``bottom`` are the first and
    last rows that are not transparent; the line is the row in the left third that is filled the
    most (the stroke under the lettering of the original overlay)."""
    try:
        import numpy as np
        from PIL import Image
    except ImportError:
        return None
    with Image.open(path) as img:
        alpha = np.asarray(img.convert("RGBA"))[:, :, 3]
    rows = np.where(alpha.max(axis=1) > 0)[0]
    if len(rows) == 0:
        return None
    left = (alpha[:, : max(1, alpha.shape[1] // 3)] > 128).sum(axis=1)
    line = int(np.argmax(left)) if left.max() > 0 else int((rows[0] + rows[-1]) // 2)
    return alpha.shape[1], alpha.shape[0], line, int(rows[0]), int(rows[-1])


def _even(v: float) -> int:
    return max(2, round(v / 2) * 2)


@dataclass(frozen=True)
class Logo:
    path: Path
    w: int  # drawn size
    h: int
    scaled: bool  # drawn at another size than the file's
    x: int  # left edge in the frame
    fixed_top: int | None  # top edge in the frame; None: the line sits on the seam
    line: int  # rows of the drawn image: the line, first and last visible row
    top: int
    bottom: int
    every_layout: bool

    def shown(self, layout: str) -> bool:
        return self.every_layout or layout == "split"

    @property
    def x_expr(self) -> str:
        """ffmpeg ``overlay`` x: centred as in the original pipeline unless placed by hand."""
        return "(W-w)/2" if self.fixed_top is None else str(self.x)

    def y(self, seam: int) -> int:
        """Top edge of the image in the frame, for a layout with its seam at ``seam``."""
        return self.fixed_top if self.fixed_top is not None else seam - self.line

    def hook_edge(self, layout: str, seam: int, gap: int, below: bool) -> int:
        """The row the hook keeps ``gap`` from: the seam, or the logo's visible edge when the logo
        reaches the seam (the hook would cover it otherwise)."""
        if not self.shown(layout):
            return seam
        top, bottom = self.y(seam) + self.top, self.y(seam) + self.bottom
        if bottom < seam - gap or top > seam + gap:
            return seam
        return max(seam, bottom) if below else min(seam, top)


def load(cfg: dict) -> Logo | None:
    """The logo the settings ask for, or ``None`` when it is off or its file is missing or empty."""
    ocfg = cfg.get("overlay", {})
    if not ocfg.get("enabled", True):
        return None
    if ocfg.get("source", "image") == "name":
        path = name_png(cfg)
    else:
        path = paths.current().asset(ocfg["file"]) if ocfg.get("file") else None
    if path is None or not path.exists():
        return None
    info = image_info(str(path))
    if info is None:
        return None
    nat_w, nat_h, line, top, bottom = info
    w = _even(ocfg["width"]) if ocfg.get("width") else min(nat_w, W)
    scale = w / nat_w
    h = nat_h if w == nat_w else _even(nat_h * scale)
    cx, cy = ocfg.get("x"), ocfg.get("y")
    if cx is not None and cy is not None:
        x, fixed_top = round(cx - w / 2), round(cy - h / 2)
    else:
        x, fixed_top = (W - w) // 2, None
        if (nat_w, nat_h) != (W, H):
            line = (top + bottom) // 2  # a small logo is centred on the seam
    return Logo(
        path=path,
        w=w,
        h=h,
        scaled=w != nat_w,
        x=x,
        fixed_top=fixed_top,
        line=round(line * scale),
        top=round(top * scale),
        bottom=round(bottom * scale),
        every_layout=ocfg.get("layouts", "split") == "all",
    )
