"""Where each layout draws which part of the video: the one spec for the render and the editor's
monitor (ADR 0012, #307).

``app/src/lib/clips/edit/layout.ts`` is the same function in TypeScript; both are tested against
``protocol/v1/layout-cases.json``, written by ``core/scripts/layout_cases.py``.
"""

from typing import NamedTuple

W, H = 1080, 1920

SPLIT_CAM_HEIGHT = 620
BLUR_FG_ZOOM = 1.25

Rect = tuple[float, float, float, float]


class Op(NamedTuple):
    """One drawing step, independent of the size of the source; later steps lie on top."""

    box: tuple[int, int, int, int]
    """x, y, w, h in the frame."""
    src: dict | None = None
    """Part of the source in its pixels (x, y, w, h; the full height without h); None: all of it."""
    fit: str = "cover"
    """cover: fill the box, crop what is over; stretch: fill it exactly; contain_width: see zoomed."""
    center_x: float = 0.5
    """cover: which part of the width stays, 0 to 1."""
    zoomed: int = 0
    """contain_width: scaled to this width, cropped to the box's width, centred, height free."""
    blur: int = 0
    """Gaussian blur, sigma in px of the frame."""
    brightness: float = 0.0
    """Added to the brightness, -1 to 1."""


class Draw(NamedTuple):
    src: Rect
    dst: Rect
    blur: int
    brightness: float


def split_cam_height(cfg: dict) -> int:
    return cfg.get("split_cam_height", SPLIT_CAM_HEIGHT)


def blur_fg_zoom(cfg: dict) -> float:
    return cfg.get("blur_fg_zoom", BLUR_FG_ZOOM)


def _rect(r: dict) -> dict:
    return {k: r[k] for k in ("x", "y", "w", "h")}


def layout_ops(layout: str, params: dict, cfg: dict) -> list[Op]:
    """The drawing steps of a layout."""
    full = (0, 0, W, H)
    game = params.get("game")  # chosen in the editor (#306); None: all of the source
    if layout == "crop":
        if game:
            return [Op(full, game)]
        return [Op(full, center_x=cfg.get("crop_center_x", 0.5))]
    if layout == "fullcam":
        if "h" in params:  # chosen in the editor: any shape
            return [Op(full, _rect(params))]
        return [Op(full, {"x": params["x"], "y": 0, "w": params["w"]}, "stretch")]
    if layout == "split":
        ch = split_cam_height(cfg)
        cam = _rect(params) if "w" in params else cfg["facecam"]
        return [Op((0, 0, W, ch), cam), Op((0, ch, W, H - ch), game)]
    return [
        Op(full, blur=30, brightness=-0.1),
        Op(full, fit="contain_width", zoomed=int(W * blur_fg_zoom(cfg)) // 2 * 2),
    ]


def draws(ops: list[Op], width: float, height: float) -> list[Draw]:
    """The steps for a source of this size: source rectangle to frame rectangle.

    Exact values; ffmpeg rounds scaled sizes to whole (even) pixels on top.
    """
    out = []
    for op in ops:
        s = op.src or {"x": 0, "y": 0, "w": width}
        x, y, w, h = s["x"], s["y"], s["w"], s.get("h", height)
        bx, by, bw, bh = op.box
        if op.fit == "cover":
            if w / h > bw / bh:
                part = h * bw / bh
                x, w = x + min(max(w * op.center_x - part / 2, 0), w - part), part
            else:
                part = w * bh / bw
                y, h = y + (h - part) / 2, part
        elif op.fit == "contain_width":
            shown = min(op.zoomed, bw)
            tall = h * op.zoomed / w
            part = w * shown / op.zoomed
            x, w = x + (w - part) / 2, part
            bx, by, bw, bh = bx + (bw - shown) / 2, by + (bh - tall) / 2, shown, tall
        out.append(Draw((x, y, w, h), (bx, by, bw, bh), op.blur, op.brightness))
    return out
