"""One frame of a clip as the render makes it (#316), to compare the editor's monitor with.

The request (JSON) is what the monitor shows at one moment; the frame goes through the same filter
graph, hook image, subtitles and logo as :func:`render.render_clip`::

    {"at": 12.4, "out": 3.1, "duration": 24.0, "layout": "split", "params": {"x": 0.7, ...},
     "clip": {"overlay": "HOOK", "hook_y": null, ...}, "words": [{"start": ..., "end": ..., "word": ...}]}

``at`` is the second in the video file, ``out`` the second in the finished clip (also of the
words), ``params`` the layout parameters as 0-1 of the source.
"""

import tempfile
from pathlib import Path

from . import render
from .util import ffmpeg, run

SOURCE_WIDTH = 1920
"""The proxy is smaller than the VOD: positions in the settings are for this width."""


def make(video: Path, request: dict, out: Path, cfg: dict) -> None:
    """Write the frame as a 1080x1920 PNG."""
    at, now = max(0.0, float(request["at"])), max(0.0, float(request["out"]))
    duration = max(float(request["duration"]), now + 0.1)
    clip = {**request["clip"], "start": 0.0, "end": duration}
    with tempfile.TemporaryDirectory(prefix="vod2clips-still-") as tmp:
        work = Path(tmp)
        frame = work / "frame.mkv"
        # Past the last frame, as at the end of a Twitch clip, the last one: the monitor shows it too
        size = _grab(video, ["-ss", f"{at:.3f}"], "", frame) or _grab(
            video, ["-sseof", "-2"], "reverse,", frame
        )
        if not size:
            raise ValueError("no picture at this time")
        params = _pixels(request.get("params") or {}, *size)
        segments = [{"start": 0.0, "end": duration, "layout": request["layout"], "params": params}]
        inputs, graph = render.picture(clip, request.get("words") or [], segments, work, cfg)
        run(
            [
                *(ffmpeg(), "-y", "-v", "error", "-itsoffset", f"{now:.3f}", "-i", frame, *inputs),
                *("-filter_complex", graph, "-map", "[v]", "-frames:v", "1"),
                *("-fps_mode", "passthrough", out.resolve()),
            ],
            cwd=work,
        )


def _grab(video: Path, seek: list[str], first: str, frame: Path) -> tuple[int, int] | None:
    """The first picture after ``seek`` and the filter ``first`` into ``frame``; its size, if there is one."""
    from .facecam import probe_size

    run(
        [
            *(ffmpeg(), "-y", "-v", "error", *seek, "-i", video.resolve(), "-frames:v", "1", "-an"),
            *("-vf", f"{first}scale={SOURCE_WIDTH}:-2,setpts=0"),
            *("-pix_fmt", "yuv420p", "-c:v", "ffv1", frame),
        ]
    )
    try:
        return probe_size(str(frame))
    except (RuntimeError, LookupError, ValueError):
        return None  # without a picture ffmpeg succeeds and leaves a file that cannot be read


def _pixels(params: dict, width: int, height: int) -> dict:
    """Shares of the source as the pixels the render takes."""
    if not params:
        return {}
    whole = {"x": 0.0, "y": 0.0, "w": 1.0, "h": 1.0}
    box = {k: v for k, v in params.items() if k in whole}
    px = render._pixels({**whole, **box}, width, height)
    result = {k: px[k] for k in box}
    if params.get("game"):
        result["game"] = render._pixels(params["game"], width, height)
    return result
