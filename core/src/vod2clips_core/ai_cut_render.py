"""Renders an edit plan of the AI (``ai_cut.py``): every shot on its own, then the usual last pass.

A shot is a part of the source in one layout. The shots are drawn in the frame first and joined; hook,
subtitles, logo, loudness, endcard, music and effects come from ``render.py`` as for every clip.
"""

import shutil
from collections.abc import Callable, Sequence
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from . import ai_cut, assets, events, render
from .geometry import H, W, split_cam_height
from .util import ffmpeg, log, run

FPS = 60
WORKERS = 2
APART = 190  # pixels between the centres of hook, subtitles and extra text once the AI moved one
TEXT_PLACES = (render.TEXT_Y, 1150, 1400, 500, 250)
SHARE_OF_SHOTS = 60  # percent of the progress; the last pass takes the rest


def _camera(auto: Sequence[dict], cfg: dict, size: tuple[int, int]) -> dict | None:
    """The camera's rectangle, 0-1 of the source, if the clip shows one next to the game."""
    split = [s for s in auto if s["layout"] == "split"]
    if not split:
        return None
    rect = next((s["params"] for s in split if "w" in s["params"]), None) or cfg["facecam"]
    w, h = size
    return {"x": rect["x"] / w, "y": rect["y"] / h, "w": rect["w"] / w, "h": rect["h"] / h}


def _part(area: dict, aspect: float, factor: float, x: float, y: float) -> dict:
    """The largest rectangle of the shape ``aspect`` in ``area``, ``factor`` times closer.

    ``aspect`` is width by height in shares of the source; ``x`` and ``y`` are the wanted centre.
    """
    h = min(area["h"], area["w"] / aspect) / factor
    w = h * aspect
    left = min(max(x - w / 2, area["x"]), area["x"] + area["w"] - w)
    top = min(max(y - h / 2, area["y"]), area["y"] + area["h"] - h)
    return {"x": left, "y": top, "w": w, "h": h}


FULL = {"x": 0.0, "y": 0.0, "w": 1.0, "h": 1.0}


def looks(seg: dict, auto: Sequence[dict], cfg: dict, size: tuple[int, int]) -> list[dict]:
    """The shots ``{start, end, layout, params}`` of one segment of the plan.

    A view the clip cannot show (no camera found) falls back to the automatic layout.
    """
    camera = _camera(auto, cfg, size)
    zoom, view = seg["zoom"], seg["view"]
    whole = [{"start": seg["start"], "end": seg["end"]}]
    here = [
        {**a, "start": max(a["start"], seg["start"]), "end": min(a["end"], seg["end"])}
        for a in auto
        if min(a["end"], seg["end"]) - max(a["start"], seg["start"]) > 1.5 / FPS
    ]
    if not here:
        here = [{**auto[-1], **whole[0]}]
    here[0]["start"], here[-1]["end"] = seg["start"], seg["end"]
    for a, b in zip(here, here[1:], strict=False):
        b["start"] = a["end"]
    if view == "auto" and zoom:
        view = "split" if camera else "game"
    if view == "cam" and not camera:
        view = "auto"  # the automatic layout already shows a full camera where there is one
    if view == "split" and not camera:
        view = "game" if zoom else "auto"
    if view == "auto":
        return here

    def pixels(area: dict, box: tuple[int, int], part: str, centre: tuple[float, float]) -> dict:
        shape = box[0] / box[1] * size[1] / size[0]
        near = zoom if zoom and zoom["part"] == part else None
        at = (near["x"], near["y"]) if near and part == "game" else centre
        return render._pixels(_part(area, shape, near["factor"] if near else 1.0, *at), *size)

    face = (camera["x"] + camera["w"] / 2, camera["y"] + camera["h"] * 0.45) if camera else (0.5, 0.5)
    middle = (float(cfg.get("crop_center_x", 0.5)), 0.5)
    if view == "game":
        return [{**whole[0], "layout": "crop", "params": {"game": pixels(FULL, (W, H), "game", middle)}}]
    if view == "cam":
        return [{**whole[0], "layout": "fullcam", "params": pixels(camera, (W, H), "cam", face)}]
    ch = split_cam_height(cfg)
    params = pixels(camera, (W, ch), "cam", face)
    params["game"] = pixels(FULL, (W, H - ch), "game", (0.5, 0.5))
    return [{**whole[0], "layout": "split", "params": params}]


def shots(plan: dict, auto: Sequence[dict], cfg: dict, size: tuple[int, int]) -> list[dict]:
    """Every shot in output order, with its first frame ``at`` and its number of ``frames``."""
    out, at = [], 0
    for n, seg in enumerate(plan["segments"]):
        parts = looks(seg, auto, cfg, size)
        for k, look in enumerate(parts):
            hold = seg["hold"] if k == len(parts) - 1 else 0.0
            frames = max(1, round(((look["end"] - look["start"]) / seg["speed"] + hold) * FPS))
            shot = {**look, "speed": seg["speed"], "effect": seg["effect"], "segment": n}
            out.append({**shot, "at": at, "frames": frames})
            at += frames
    return out


def places(seg: dict, layouts: Sequence[str], clip: dict, cfg: dict) -> tuple[int | None, int | None, int]:
    """Centres of hook, subtitles and extra text in one segment, in pixels; ``None``: the usual place.

    What the AI moved must not land on something else: then the subtitles give way, then the text.
    """
    hook = round(seg["hook_y"] * H) if seg["hook_y"] is not None else None
    subs = round(seg["subtitles_y"] * H) if seg["subtitles_y"] is not None else None
    if hook is None and subs is None:
        return None, None, render.TEXT_Y
    fixed = hook or render.hook_y(clip)
    tcfg = cfg.get("title_overlay", {})
    # The usual place is next to the seam: its middle, for a hook of up to two lines
    off = tcfg.get("gap", 18) + tcfg.get("size", 72)
    off = off if tcfg.get("position", "above") == "below" else -off
    hooks = [fixed] if fixed else [render.seam_y(name, cfg) + off for name in layouts]
    if not seg["hook"]:
        hooks = []
    at = subs or render.subtitle_y(clip, cfg)
    if seg["subtitles"] and any(abs(at - y) < APART for y in hooks):
        below, above = max(hooks) + APART, min(hooks) - APART
        at = subs = below if below <= ai_cut.HIGHEST_Y * H else above
    taken = [*hooks, *([at] if seg["subtitles"] else [])]
    free = [y for y in TEXT_PLACES if all(abs(y - other) >= APART for other in taken)]
    return hook, subs, free[0] if free else render.TEXT_Y


def timeline(
    plan: dict, shot_list: Sequence[dict], clip: dict, cfg: dict
) -> tuple[list[dict], list[dict], list[dict], list[dict]]:
    """Subtitle words, texts, sound effects and the times of the hook in seconds of the output."""
    words, texts, sounds, hooks = [], [], [], []
    for n, seg in enumerate(plan["segments"]):
        own = [s for s in shot_list if s["segment"] == n]
        start, end = own[0]["at"] / FPS, (own[-1]["at"] + own[-1]["frames"]) / FPS
        hook_y, subtitles_y, text_y = places(seg, [s["layout"] for s in own], clip, cfg)
        if seg["hook"]:
            # Half a frame short: two places would both show in the frame at the cut
            if hooks and hooks[-1]["y"] == hook_y and start - hooks[-1]["end"] < 1 / FPS:
                hooks[-1]["end"] = end - 0.5 / FPS
            else:
                hooks.append({"start": start, "end": end - 0.5 / FPS, "y": hook_y})
        if seg["text"]:
            texts.append({"start": start, "end": end, "text": seg["text"], "y": text_y})
        if seg["sound"]:
            sounds.append({"file": seg["sound"], "at": round(start, 2)})
        if not seg["subtitles"]:
            continue
        for k, w in enumerate(plan["words"]):
            # A cut may lie a little after a word's start (`ai_cut._snap`): the word belongs to the part
            # where it is heard (#499)
            heard = w["start"] + min(ai_cut.SLACK, (w["end"] - w["start"]) / 2)
            if not seg["start"] <= heard < seg["end"]:
                continue
            a = start + max(0.0, w["start"] - seg["start"]) / seg["speed"]
            b = min(end, start + (w["end"] - seg["start"]) / seg["speed"])
            text = w["word"].strip()
            if k in plan["bleep"]:
                text = text[:1] + "***"
            place = {} if subtitles_y is None else {"y": subtitles_y}
            words.append({"start": round(a, 3), "end": round(b, 3), "word": text, **place})
    return words, texts, sounds, hooks


EFFECT = {
    "none": "",
    "bw": ",hue=s=0",
    "shake": f",crop=iw-48:ih-86:'24+24*sin(n*1.9)':'43+43*cos(n*2.3)',scale={W}:{H},setsar=1",
}


def shot_filter(shot: dict, cfg: dict, bleeps: Sequence[tuple[float, float]]) -> str:
    """The filter graph of one shot, ``[v]`` and ``[a]``; ``bleeps`` in seconds of its source part."""
    speed = shot["speed"]
    video = (
        f"[0:v]setpts=(PTS-STARTPTS)/{speed:.4f},fps={FPS}[in];"
        + render._chain(shot["layout"], shot["params"], cfg, "in", "pic", 0)
        + f";[pic]null{EFFECT[shot['effect']]},tpad=stop_mode=clone:stop=-1,format=yuv420p[v]"
    )
    tempo, left = "", speed
    while left < 0.5:
        tempo, left = tempo + ",atempo=0.5", left / 0.5
    if left != 1:
        tempo += f",atempo={left:.4f}"
    audio = f"[0:a:0]{render.FMT},asetpts=PTS-STARTPTS"
    if bleeps:
        on = "+".join(f"between(t,{a:.3f},{b:.3f})" for a, b in bleeps)
        audio += (
            f",volume=0:enable='{on}'[quiet];sine=frequency=1000:sample_rate=48000,{render.FMT},"
            f"volume=0:enable='not({on})'[tone];[quiet][tone]amix=inputs=2:duration=first:normalize=0"
        )
    return f"{video};{audio}{tempo},apad[a]"


def _render_shot(source: Path, start: float, shot: dict, bleeps: list, out: Path, cfg: dict) -> None:
    seconds = shot["frames"] / FPS
    run(
        [ffmpeg(), "-y", "-v", "error", "-ss", f"{start + shot['start']:.3f}"]
        + ["-t", f"{shot['end'] - shot['start']:.3f}", "-i", source.resolve()]
        + ["-filter_complex", shot_filter(shot, cfg, bleeps), "-map", "[v]", "-map", "[a]"]
        + ["-frames:v", str(shot["frames"]), "-t", f"{seconds:.4f}"]
        + ["-c:v", "libx264", "-preset", "veryfast", "-crf", "12", "-bf", "0", "-c:a", "pcm_s16le"]
        + [out.resolve()]
    )


def _join(files: Sequence[Path], out: Path) -> None:
    listing = out.with_suffix(".txt")
    listing.write_text("".join(f"file '{f.name}'\n" for f in files), encoding="utf-8")
    run(
        [ffmpeg(), "-y", "-v", "error", "-f", "concat", "-safe", "0", "-i", listing.name, "-c", "copy"]
        + [out.name],
        cwd=out.parent,
    )


def _render(
    source: Path,
    clip: dict,
    plan: dict,
    out: Path,
    work: Path,
    cfg: dict,
    progress: Callable[[float], None],
    clean_out: Path | None = None,
) -> float:
    """Render ``plan`` to ``out``; returns its seconds. With ``clean_out`` that file gets the version
    without music and effects, and ``out`` only exists when there are any."""
    from .facecam import probe_size

    em = events.current()
    size = probe_size(str(source))
    auto = render.plan_layout(source, clip, cfg)
    shot_list = shots(plan, auto, cfg, size)
    marked = [plan["words"][n] for n in plan["bleep"]]
    files = [work / f"shot_{n:03d}.mkv" for n in range(len(shot_list))]
    done = []

    def one(n: int) -> None:
        em.check_cancel()
        shot = shot_list[n]
        bleeps = [
            (max(0.0, w["start"] - shot["start"]), w["end"] - shot["start"])
            for w in marked
            if w["end"] > shot["start"] and w["start"] < shot["end"]
        ]
        _render_shot(source, clip["start"], shot, bleeps, files[n], cfg)
        done.append(n)
        progress(len(done) / len(shot_list) * SHARE_OF_SHOTS)

    with ThreadPoolExecutor(WORKERS, thread_name_prefix="shot") as pool:
        jobs = [pool.submit(one, n) for n in range(len(shot_list))]
        try:
            for job in jobs:
                job.result()
        except BaseException:
            pool.shutdown(cancel_futures=True)
            raise
    base = work / "ai_base.mkv"
    _join(files, base)

    words, texts, sounds, hooks = timeline(plan, shot_list, clip, cfg)
    last = shot_list[-1]
    paths = assets.sfx()
    own = {k: v for k, v in clip.items() if k not in ("segments", "removed", "hook_start", "hook_end")}
    edited = {
        **own,
        "start": 0.0,
        "end": (last["at"] + last["frames"]) / FPS,
        "overlay": plan["hook"],
        "hook_spans": hooks,
        "texts": texts,
        "sfx_paths": [{**s, "path": str(paths[s["file"]])} for s in sounds],
    }
    # Already in the frame; the layout only says where the seam is
    ready: list[dict] = []
    for s in shot_list:
        end = (s["at"] + s["frames"]) / FPS
        if ready and ready[-1]["layout"] == s["layout"]:
            ready[-1]["end"] = end
        else:
            ready.append(
                {"start": s["at"] / FPS, "end": end, "layout": s["layout"], "params": {"ready": True}}
            )
    clean = work / "ai_clean.mp4"
    rest = (100 - SHARE_OF_SHOTS) / 100
    render.render_clip(
        base, edited, words, clean, work, cfg, ready, progress=lambda p: progress(SHARE_OF_SHOTS + p * rest)
    )
    out.parent.mkdir(parents=True, exist_ok=True)
    mixed = render.add_music(clean, edited, out, cfg)
    if clean_out:
        clean_out.parent.mkdir(parents=True, exist_ok=True)
        shutil.move(clean, clean_out)
        if not mixed:
            out.unlink(missing_ok=True)  # from an earlier edit
            if not any(out.parent.iterdir()):
                out.parent.rmdir()
    elif not mixed:
        shutil.move(clean, out)
    return edited["end"]


def make(
    source: Path,
    clip: dict,
    words: Sequence[dict],
    chat: Sequence[tuple[float, str]],
    out: Path,
    work: Path,
    cfg: dict,
    vod_id: str,
    progress: Callable[[float], None],
    *,
    notes: Sequence[str] = (),
    longest: float | None = None,
    clean_out: Path | None = None,
) -> dict:
    """Let the AI edit ``clip`` of ``source`` and render the result to ``out`` (see :func:`_render`).

    Returns the plan, with the ``seconds`` of the result.
    """
    kept = ai_cut.plan_file(out)
    plan = ai_cut.make_plan(source, clip, words, chat, work, cfg, vod_id, notes, longest, kept)
    log.info("The AI's edit has %d segments, hook: %s", len(plan["segments"]), plan["hook"] or "-")
    seconds = _render(source, clip, plan, out, work, cfg, progress, clean_out)
    ai_cut.save_plan(kept, plan, source, clip)
    return {**plan, "seconds": seconds}
