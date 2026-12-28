"""A Twitch clip -> vertical clip (#136).

The clip is its own selection: no chat, no candidate search. The AI is only asked for a hook when
the clip has no title of its own (#236). Download,
transcription and rendering are the same as for a VOD clip; the result goes to
``<output>/<date>_clip_<slug>`` with both versions and a Resolve package.
"""

import re
import shutil
import time
from pathlib import Path

from . import (
    ai_cut,
    analyze,
    cuts,
    editor_plan,
    events,
    highlights,
    music_detect,
    paths,
    platform,
    render,
    resolve_export,
    transcribe,
    twitch,
)
from .main import _ai_cut, _apply_cuts, rendered_files
from .main import slug as file_name
from .util import ffprobe, log, read_json, run, write_json

# Twitch names a clip without a title after its creator; that is no hook.
_DEFAULT_TITLE = re.compile(r"^clip (von|from|by)\b", re.IGNORECASE)


def data_dir(slug: str) -> Path:
    return paths.current().data / "clips" / slug


def acquire_lock(slug: str):
    """The same clip must not run twice."""
    d = data_dir(slug)
    d.mkdir(parents=True, exist_ok=True)
    return platform.try_lock(d / "run.lock")


def duration(video: Path) -> float:
    res = run([ffprobe(), "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", video])
    return float(res.stdout.strip())


def selection(slug: str, title: str, length: float, cfg: dict) -> dict:
    """The one clip of a Twitch clip: all of it, up to ``clip_max_seconds``."""
    title = title.strip()
    hook = "" if not title or _DEFAULT_TITLE.match(title) else title
    return {
        "start": 0.0,
        "end": round(min(length, cfg["clip_max_seconds"]), 2),
        "title": hook or f"clip_{slug[:30]}",
        "overlay": hook[:60],
        "caption": hook,
        "reason": "Twitch clip",
        # The editor may shorten the clip, but not past its source (#237)
        "source_seconds": round(length, 2),
        "music": "",
        "music_path": "",
        "sfx_paths": [],
    }


def add_hook(clip: dict, segments: list[dict], cfg: dict, slug: str) -> None:
    """Title, hook and caption from the AI for a clip without a title of its own (#236).

    The AI only writes the text; start, end, music and effects stay as for every Twitch clip. When
    it fails the clip is rendered without a hook, as before.
    """
    one = {**cfg, "clips_per_vod": 1, "clips_max_per_vod": 1}
    try:
        prompt = highlights.build_input(one, segments, [], [], True)
        raw = highlights.ask(one, prompt, f"clip_{slug}")
    except events.Cancelled:
        raise
    except Exception as e:  # noqa: BLE001  (a clip without a hook beats no clip)
        log.warning("No hook for Twitch clip %s: %s", slug, e)
        return
    answer = next((r for r in raw if isinstance(r, dict)), {})
    hook = str(answer.get("overlay") or answer.get("hook") or "").strip()[:60]
    if not hook:
        log.warning("The AI wrote no hook for Twitch clip %s", slug)
        return
    clip["overlay"] = hook
    clip["caption"] = str(answer.get("caption") or "").strip() or hook
    clip["title"] = str(answer.get("title") or "").strip()[:80] or hook


def output_dir(slug: str) -> Path:
    """``<date>_clip_<slug>``; a clip rendered again replaces its newest folder."""
    out = paths.current().output
    existing = sorted(p for p in out.glob(f"*_clip_{slug}") if p.is_dir())
    return existing[-1] if existing else out / f"{time.strftime('%Y-%m-%d')}_clip_{slug}"


def process_clip(slug: str, cfg: dict, title: str = "", ai: bool = False) -> Path:
    """Render one Twitch clip in both versions, or its AI edit (ADR 0013); returns the output folder."""
    em = events.current()
    em.clip = slug  # reset by the caller
    d = data_dir(slug)
    video, wav = d / "clip.mp4", d / "audio.wav"

    with em.stage_span("download"):
        twitch.download_clip(slug, video)
    em.check_cancel()
    with em.stage_span("audio"):
        analyze.extract_audio(video, wav)
        samples = analyze.load_wav(wav)
        loud = analyze.loudness_per_second(samples)
        fine = analyze.loudness_per_second(samples, cuts.FRAME_RATE)
    length = duration(video)

    tr_file = d / "transcript.json"
    tr = read_json(tr_file)
    if tr is not None:
        em.stage("transcribe", "skip")
    else:
        em.stage("transcribe", "start")
        model = transcribe.load_model(cfg)[0]
        segments = transcribe.transcribe_spans(
            model, samples, [(0, int(length) + 1)], cfg["language"], transcribe.hotwords(cfg)
        )
        tr = {"segments": segments}
        write_json(tr_file, tr)
        em.stage("transcribe", "end")
    segments = transcribe.apply_replacements(tr["segments"], transcribe.replacements(cfg))
    words = [w for s in segments for w in s["words"]]

    sel_file = d / "selection.json"
    clip = (read_json(sel_file) or [None])[0]
    if clip is None:
        clip = selection(slug, title, length, cfg)
        if music_detect.keep_own_music(clip, samples, words, cfg):
            log.info("Twitch clip %s has music of its own: no track added", slug)
        # Nothing is left of a title that is only emojis: the hook's font has none (#502)
        if not render.title_text(clip, cfg).strip() and any(s["text"].strip() for s in segments):
            with em.stage_span("select"):
                add_hook(clip, segments, cfg, slug)
        else:
            em.stage("select", "skip")
        write_json(sel_file, [clip])
    else:
        em.stage("select", "skip")
        # Edited in the app (#237): stay inside the Twitch clip, remember its length
        clip["source_seconds"] = round(length, 2)
        clip["end"] = round(min(clip["end"], length), 2)
        clip["start"] = round(min(max(0.0, clip["start"]), max(0.0, clip["end"] - 1)), 2)
        write_json(sel_file, [clip])
    em.check_cancel()

    out_dir = output_dir(slug)
    clean_dir, music_dir = out_dir / "ohne_musik", out_dir / "mit_musik"
    for p in (clean_dir, music_dir):
        p.mkdir(parents=True, exist_ok=True)
    name = f"01_{file_name(clip['title'])}.mp4"
    both = cfg.get("audio", {}).get("both_versions", True)
    work = d / "work"
    clean = clean_dir / name if both else work / "clean.mp4"

    em.stage("render", "start")
    highlights.resolve_assets(clip)
    highlights.ensure_music(clip, cfg)
    clip = cuts.edited(clip)
    if ai:
        files = rendered_files(clean_dir, music_dir, name)
        target = out_dir / ai_cut.FOLDER / files[0].name
        clip_words = clip.get("words") or words
        _ai_cut(video, clip, clip_words, [], target, work, cfg, slug, lambda pct: em.progress("render", pct))
        em.stage("render", "end")
        _finish(em, clip, files, out_dir, work)
        del samples  # close the memory map, otherwise Windows locks the WAV file
        wav.unlink(missing_ok=True)
        return out_dir
    # A Twitch clip is short: clip_min_seconds must not stop the jump cuts from shortening it.
    ccfg = {**cfg, "clip_min_seconds": min(cfg["clip_min_seconds"], length / 2)}
    peaks = analyze.peak_seconds(loud, None, 0) if cuts.settings(cfg)["enabled"] else set()
    # Subtitle words edited in the app replace the transcript's (#237)
    src, rc, rwords, pieces = _apply_cuts(video, clip, clip.get("words") or words, fine, peaks, work, ccfg)
    rendered = render.render_clip(
        src, rc, rwords, clean, work, cfg, progress=lambda pct: em.progress("render", pct)
    )
    editor_plan.store(sel_file, 1, clip, rc, rendered, pieces, src)
    if render.add_music(clean, rc, music_dir / name, cfg):
        pass
    elif both:
        (music_dir / name).unlink(missing_ok=True)  # no music any more (#223): no stale version
    else:
        shutil.copy2(clean, music_dir / name)
    em.stage("render", "end")
    if cfg.get("resolve_export", {}).get("enabled", False):
        with em.stage_span("resolve"):
            try:
                package = resolve_export.export_clip(
                    video if pieces else src,
                    rc,
                    rwords,
                    rendered,
                    out_dir / "resolve" / Path(name).stem,
                    work / "resolve",
                    cfg,
                    pieces=pieces,
                    source_segments=clip.get("segments"),
                )
                resolve_export.write_index(out_dir / "resolve", f"clip_{slug}", [package])
            except Exception:  # noqa: BLE001  (finished MP4s matter more than the Resolve package)
                log.exception("Resolve package for %s failed", name)
    if not any(music_dir.iterdir()):
        music_dir.rmdir()
    _finish(em, clip, [f for f in (clean_dir / name, music_dir / name) if f.exists()], out_dir, work)
    del samples  # close the memory map, otherwise Windows locks the WAV file
    wav.unlink(missing_ok=True)
    return out_dir


def _finish(em, clip: dict, files: list[Path], out_dir: Path, work: Path) -> None:
    """Report the finished clip and remove the work folder."""
    em.clip_done(
        index=1,
        title=clip["title"],
        hook=clip.get("overlay", ""),
        caption=clip.get("caption", ""),
        start=clip["start"],
        end=clip["end"],
        files=[str(f.resolve()) for f in files],
    )
    shutil.rmtree(work, ignore_errors=True)
    log.info("Done: Twitch clip in %s", out_dir)
    em.vod_done(clips=1, out_dir=str(out_dir.resolve()))
