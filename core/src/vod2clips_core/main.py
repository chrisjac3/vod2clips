"""Twitch VOD -> vertical clips.

Usage: vod2clips-core run --config <file> [--vod ID] [--reselect] [--select-only] [--clips N,M]
       [--dry-run] [--all] [--json]
       vod2clips-core run --config <file> --twitch-clip SLUG [--title TEXT] [--json]

With ``--json`` stdout carries only protocol events (ADR 0002) and ``cancel`` on stdin stops the
run at the next safe point.
"""

import argparse
import hashlib
import json
import math
import os
import re
import shutil
import sys
import time
from collections.abc import Callable
from concurrent.futures import FIRST_EXCEPTION, ThreadPoolExecutor, wait
from pathlib import Path

from . import (
    ai_cut,
    ai_cut_render,
    analyze,
    cuts,
    editor_plan,
    events,
    highlights,
    hooks,
    music_detect,
    paths,
    platform,
    providers,
    proxy,
    render,
    resolve_export,
    space,
    stream_info,
    transcribe,
    triggers,
    twitch,
    viewer_clips,
)
from .ahead import Ahead
from .util import failure_text, hms, load_config, log, read_json, setup_logging, write_json


def state_file() -> Path:
    return paths.current().data / "state.json"


class ClaudeUnavailable(RuntimeError):
    """The AI returned no selection (e.g. usage limit, logged out, local server not running)."""


def slug(text: str) -> str:
    s = re.sub(r"[^\w\- ]", "", text, flags=re.UNICODE).strip().replace(" ", "_")
    return s[:50] or "clip"


def output_dir(vod_id: str, reuse: bool) -> Path:
    """``<date>_<vod>`` in the output folder; with ``reuse`` the newest existing one for this VOD."""
    out = paths.current().output
    if reuse:
        existing = sorted(p for p in out.glob(f"*_{vod_id}") if p.is_dir())
        if existing:
            return existing[-1]
    return out / f"{time.strftime('%Y-%m-%d')}_{vod_id}"


def _second_pass(
    tr: dict, tr_file: Path, clips: list[dict], samples, duration: float, cfg: dict
) -> list[dict]:
    """Transcribe the chosen clips again with the large model (#41) and store the result in the
    transcript, so the review and the subtitles use it. Clips with edited words, windows done
    before and transcripts that already came from the large model are skipped."""
    big = cfg["whisper_model"]
    if tr.get("model") == big:
        return tr["segments"]
    done = [tuple(w) for w in tr.get("refined", [])]
    windows = [
        (max(0, int(c["start"]) - 1), min(int(duration), int(c["end"]) + 2))
        for c in clips
        if not c.get("words")
    ]
    windows = sorted({w for w in windows if w not in done})
    if not windows:
        return tr["segments"]
    em = events.current()
    em.stage("transcribe", "start")
    log.info("Second pass with %s for %d clips", big, len(windows))
    model = transcribe.load_model(cfg, cpu_model=big)[0]
    new = transcribe.transcribe_spans(model, samples, windows, cfg["language"], transcribe.hotwords(cfg))
    del model
    segments = transcribe.merge_windows(transcribe.heard(tr["segments"]), new, windows)
    segments = transcribe.correct(segments, cfg)
    tr.update(segments=segments, refined=[list(w) for w in done + windows], keeps_heard=True)
    write_json(tr_file, tr)
    em.stage("transcribe", "end")
    return segments


def process_vod(
    vod_id: str,
    cfg: dict,
    reselect: bool = False,
    select_only: bool = False,
    only: set[int] | None = None,
    ai_clips: set[int] | None = None,
) -> int | None:
    """Process one VOD; returns the number of clips, or ``None`` with ``select_only``.

    ``select_only`` stops after the selection (``selection.json``) so the clips can be reviewed.
    ``only`` renders just these clips (1-based) into the VOD's existing output folder. A clip in
    ``selection.json`` may carry its own subtitle ``words`` (absolute times), edited in the app.
    """
    d = paths.current().data / vod_id
    d.mkdir(parents=True, exist_ok=True)
    video, chat_file, wav = d / "vod.mp4", d / "chat.json", d / "audio.wav"
    # Only the audio rendition (~300 MB instead of ~10 GB, #160); clips render from sections.
    audio = d / "audio.m4a"
    em = events.current()
    em.vod = vod_id  # reset by the caller once the VOD is finished or failed
    # The VOD was deleted after its selection (keep_vod = false): the stored transcript and
    # selection are used and only each rendered clip's section is downloaded (#128)
    sections = (
        not reselect
        and not video.exists()
        and (d / "transcript.json").exists()
        and (d / "selection.json").exists()
    )
    analyze.configure(cfg)
    # A full video from an earlier run is used as it is; otherwise the setting decides.
    audio_only = not video.exists() and cfg.get("download_audio_only", True)

    with em.stage_span("download"):
        twitch.download_chat(vod_id, chat_file)
        if select_only:
            count = 0
        elif only:
            count = len(only)
        elif sections:
            count = sum(not c.get("discarded") for c in read_json(d / "selection.json"))
        else:
            count = cfg.get("clips_max_per_vod", cfg["clips_per_vod"])
        seconds = space.vod_seconds(chat_file)
        need = space.for_vod(seconds, cfg, d, audio_only=audio_only, download=not sections)
        space.check_run(need, count)
        if sections:
            pass
        elif audio_only:
            twitch.download_video(vod_id, audio, twitch.AUDIO_QUALITY, cfg["download_threads"])
        else:
            twitch.download_video(vod_id, video, cfg["quality"], cfg["download_threads"])
    # Without the full video every clip is rendered from its own section download (#128).
    from_sections = sections or audio_only
    em.check_cancel()
    msgs = analyze.load_chat(chat_file)
    if sections:
        em.stage("audio", "skip")
        samples = loud = fine = chat = None
        if select_only:
            log.info("VOD %s was deleted: reviewing the stored selection", vod_id)
        else:
            which = sorted(only) if only else "all"
            log.info("VOD %s was deleted: downloading only the sections of clips %s", vod_id, which)
    else:
        with em.stage_span("audio"):
            analyze.extract_audio(audio if audio_only else video, wav)
            samples = analyze.load_wav(wav)
            duration = len(samples) / analyze.SR
            loud = analyze.loudness_per_second(samples)
            # Finer loudness for the jump cuts (#259)
            fine = (
                analyze.loudness_per_second(samples, cuts.FRAME_RATE)
                if cuts.settings(cfg)["enabled"]
                else None
            )
            chat = analyze.chat_per_second(msgs, len(loud))
            score = analyze.score_timeline(loud, chat, len(msgs))
            cands = analyze.pick_candidates(score, cfg["candidate_count"], cfg["candidate_window_seconds"])
            heat = analyze.heat_lines(analyze.loud_score(loud), chat, msgs)
        log.info(
            "VOD %s: %s long, %d chat messages, %d candidates", vod_id, hms(duration), len(msgs), len(cands)
        )

    tr_file = d / "transcript.json"
    tr = read_json(tr_file)
    em.check_cancel()
    clipped = [] if sections else viewer_clips.moments(cfg, duration)  # by viewers on Twitch (#370)
    if tr is not None and not tr["full"]:
        clipped = viewer_clips.transcribed(clipped, tr["spans"])
    if clipped:
        cands = viewer_clips.widen(cands, clipped, score, duration)
        log.info("Viewers clipped %d moments", len(clipped))
    if tr is not None:
        em.stage("transcribe", "skip")
    else:
        em.stage("transcribe", "start")
        model, device, model_name = transcribe.load_model(cfg)
        mode = cfg.get("transcribe_mode", "auto")
        full = mode == "full" or (mode == "auto" and device == "cuda")
        spans = [(0, int(duration))] if full else [(c["start"], c["end"]) for c in cands]
        segments = transcribe.transcribe_spans(
            model, samples, spans, cfg["language"], transcribe.hotwords(cfg)
        )
        tr = {"full": full, "spans": spans, "segments": segments, "model": model_name, "keeps_heard": True}
        write_json(tr_file, tr)
        del model
        em.stage("transcribe", "end")
    stored = tr["segments"] if tr.get("keeps_heard") else transcribe.undo_repeated(tr["segments"], cfg)
    fixed = transcribe.correct(stored, cfg)
    if fixed != tr["segments"]:
        # Stored, so the app's review shows the same words as Claude and the subtitles
        tr = {**tr, "segments": fixed, "keeps_heard": True}
        write_json(tr_file, tr)
    full, spans, segments = tr["full"], [tuple(s) for s in tr["spans"]], tr["segments"]
    words = [w for s in segments for w in s["words"]]

    sel_file = d / "selection.json"
    clips = None if reselect else read_json(sel_file)
    em.check_cancel()
    if clips is not None:
        em.stage("select", "skip")
    else:
        em.stage("select", "start")
        # A local model has a small context: it gets the candidates only
        whole = full and providers.name(cfg) != "local"
        marks = triggers.moments(segments, cfg)  # "Clip das" (#234)
        if marks:
            log.info("The streamer marked %d moments", len(marks))
        mark_lines = triggers.prompt_lines(marks)
        about = stream_info.prompt_lines(chat_file, duration, highlights.template_language(cfg))
        viewers = viewer_clips.prompt_lines(clipped, highlights.template_language(cfg))
        extra = (mark_lines, about, viewers)
        prompt_input = highlights.build_input(cfg, segments, heat, cands, whole, *extra)
        if whole and len(prompt_input) > 450_000:
            prompt_input = highlights.build_input(cfg, segments, heat, cands, False, *extra)
        try:
            raw = highlights.ask(cfg, prompt_input, vod_id)
            clips = triggers.add_missing(highlights.normalize(raw, cfg, words, duration, spans), marks)
        except Exception as e:  # noqa: BLE001
            # Better later with Claude than now with signal peaks only: VOD and transcript are kept
            raise ClaudeUnavailable(str(e)[:500]) from e
        missing = cfg["clips_per_vod"] - len(clips)
        if missing > 0:
            log.warning("Only %d clips from the AI, filling %d from signal peaks", len(clips), missing)
            clips += highlights.fallback(cands, cfg, duration, taken=clips, count=missing)
        hooks.add_missing(clips, words, cfg, vod_id)
        for c in clips:
            if music_detect.keep_own_music(c, samples, words, cfg):
                log.info("Clip %s-%s has music of its own: no track added", hms(c["start"]), hms(c["end"]))
        write_json(sel_file, clips)
        em.stage("select", "end")
    if cfg.get("transcribe", {}).get("second_pass") and not sections:
        segments = _second_pass(tr, tr_file, clips, samples, duration, cfg)
        words = [w for s in segments for w in s["words"]]
    if cuts.settings(cfg)["enabled"] and not sections:
        # The review shows the length after cutting; the render plans the cuts again from the
        # (maybe edited) clip
        peaks = analyze.peak_seconds(loud, chat, len(msgs))
        for c in clips:
            pieces = _plan_cuts(cuts.edited(c), c.get("words") or words, fine, peaks, cfg)
            c["cut_seconds"] = cuts.duration(pieces)
            editor_plan.put(c, {"pause_cuts": editor_plan.pause_cuts(c, pieces)})
        editor_plan.store_cuts(sel_file, clips)
    if select_only:
        log.info("Selection of VOD %s ready for review: %d clips", vod_id, len(clips))
        em.selection_ready(clips=len(clips))
        return None
    if only and not only <= set(range(1, len(clips) + 1)):
        raise ValueError(f"no clip {sorted(only - set(range(1, len(clips) + 1)))} in the selection")
    # Clips discarded in the review (#169) are only rendered when asked for by number
    todo = [i for i, c in enumerate(clips, 1) if (i in only if only else not c.get("discarded"))]

    out_dir = output_dir(vod_id, reuse=bool(only))
    clean_dir, music_dir = out_dir / "ohne_musik", out_dir / "mit_musik"
    for p in (clean_dir, music_dir):
        p.mkdir(parents=True, exist_ok=True)
    both = cfg.get("audio", {}).get("both_versions", True)
    notes = [f"# Clips aus VOD {vod_id}\n"]
    packages = []
    em.stage("render", "start")
    use_cuts = cuts.settings(cfg)["enabled"]
    peaks = analyze.peak_seconds(loud, chat, len(msgs)) if use_cuts and not sections else set()
    names = {i: f"{i:02d}_{slug(c['title'])}.mp4" for i, c in enumerate(clips, 1)}
    done_pct = dict.fromkeys(todo, 0.0)
    rendered: list[int] = []  # without the clips that only got new music

    def info_path(i: int) -> Path:
        return d / "rendered" / f"{Path(names[i]).stem}.json"

    def render_one(i: int, c: dict) -> dict | None:
        """Render clip ``i``; returns its Resolve package, if any. Runs in a worker thread."""
        name = names[i]
        ai = i in (ai_clips or ())
        em.check_cancel()  # before each clip: finished clips stay, the VOD is not marked done

        def clip_progress(pct: float) -> None:
            done_pct[i] = pct
            em.progress("render", sum(done_pct.values()) / len(todo))

        clip_progress(0)
        highlights.resolve_assets(c)
        highlights.ensure_music(c, cfg)
        c = cuts.edited(c)
        key, info_file = _video_key(c, cfg), info_path(i)
        if not ai and only and both and _remix(c, key, info_file, clean_dir / name, music_dir / name, cfg):
            clip_progress(100)
            em.clip_done(
                index=i,
                title=c.get("title", ""),
                hook=c.get("overlay", ""),
                caption=c.get("caption", ""),
                start=c["start"],
                end=c["end"],
                files=[str(f.resolve()) for f in (clean_dir / name, music_dir / name) if f.exists()],
            )
            return None
        log.info("Render %s (%s - %s)", name, hms(c["start"]), hms(c["end"]))
        work = d / "work" / f"{i:02d}"
        clean = clean_dir / name if both else work / "clean.mp4"
        clip_words = c.get("words") or words
        if from_sections:
            ahead.take(i)
            source, c_loud, c_peaks, rc0, clip_words = _section(d, i, c, clip_words, msgs, cfg)
        else:
            source, c_loud, c_peaks, rc0 = video, fine, peaks, c
        if ai:
            shift_s = rc0["start"] - c["start"]
            chat_lines = [(t + shift_s, text) for t, text in msgs if c["start"] <= t < c["end"]]
            files = rendered_files(clean_dir, music_dir, name)
            target = out_dir / ai_cut.FOLDER / files[0].name
            _ai_cut(source, rc0, clip_words, chat_lines, target, work, cfg, vod_id, clip_progress)
            em.clip_done(
                index=i,
                title=c.get("title", ""),
                hook=c.get("overlay", ""),
                caption=c.get("caption", ""),
                start=c["start"],
                end=c["end"],
                files=[str(f.resolve()) for f in files],
            )
            return None
        src, rc, rwords, pieces = _apply_cuts(source, rc0, clip_words, c_loud, c_peaks, work, cfg)
        segments = render.render_clip(src, rc, rwords, clean, work, cfg, progress=clip_progress)
        offset = round(c["start"] - rc0["start"])
        editor_plan.store(sel_file, i, c, rc, segments, pieces, src, offset)
        if render.add_music(clean, rc, music_dir / name, cfg):
            pass
        elif both:
            (music_dir / name).unlink(missing_ok=True)  # no music any more (#223): no stale version
        else:
            shutil.copy2(clean, music_dir / name)
        write_json(
            info_file,
            {
                "key": key,
                "base_start": rc0["start"],
                "start": rc["start"],
                "end": rc["end"],
                "pieces": pieces,
            },
        )
        package = None
        if cfg.get("resolve_export", {}).get("enabled", False):
            try:
                package = resolve_export.export_clip(
                    source if pieces else src,
                    rc,
                    rwords,
                    segments,
                    out_dir / "resolve" / Path(name).stem,
                    work / "resolve",
                    cfg,
                    pieces=pieces,
                    source_segments=rc0.get("segments"),
                )
            except Exception:  # noqa: BLE001  (finished MP4s matter more than the Resolve package)
                log.exception("Resolve package for %s failed", name)
        rendered.append(i)
        em.clip_done(
            index=i,
            title=c.get("title", ""),
            hook=c.get("overlay", ""),
            caption=c.get("caption", ""),
            start=c["start"],
            end=c["end"],
            files=[str(f.resolve()) for f in (clean_dir / name, music_dir / name) if f.exists()],
        )
        return package

    workers = _workers(cfg, len(todo))
    if workers > 1:
        log.info("Rendering %d clips, %d at once", len(todo), workers)

    def fetch(i: int) -> None:
        em.check_cancel()
        file, offset, end = _section_file(d, i, clips[i - 1])
        twitch.download_section(vod_id, file, offset, end, cfg["quality"], cfg["download_threads"])

    # The next clips' sections download while the current ones render (#369). A clip that was
    # rendered before may only need new music: its section is downloaded when it turns out to be needed.
    likely = [i for i in todo if i in (ai_clips or ()) or not (only and both and info_path(i).exists())]
    with Ahead(fetch, likely if from_sections else [], workers) as ahead:
        results = _run_all(lambda i: render_one(i, clips[i - 1]), todo, workers)
    for i, c in enumerate(clips, 1):
        if i in results:
            notes.append(_note(names[i], c))
            if results[i]:
                packages.append(results[i])
        elif not c.get("discarded"):
            notes.append(_note(names[i], c))
    em.stage("render", "end")
    if packages:
        with em.stage_span("resolve"):
            # By the selection's names: the folder may still hold a clip under an earlier title
            every = [out_dir / "resolve" / Path(name).stem for name in names.values()]
            every = [p for p in every if (p / "clip.lua").exists()]
            resolve_export.write_index(out_dir / "resolve", vod_id, packages, every)
    if not any(music_dir.iterdir()):
        music_dir.rmdir()  # no music or effect files present
    (out_dir / "captions.md").write_text("\n".join(notes), encoding="utf-8")
    em.stage("cleanup", "start")
    if cfg.get("keep_editor_previews", True):
        _editor_previews(vod_id, d, clips, sorted(rendered), None if from_sections else video, cfg)
    shutil.rmtree(d / "work", ignore_errors=True)
    shutil.rmtree(d / "sections", ignore_errors=True)
    shutil.rmtree(d / "preview", ignore_errors=True)  # review previews (#169)
    if not cfg.get("keep_vod", True):
        del samples  # close the memory map, otherwise Windows locks the WAV file
        freed = sum(f.stat().st_size for f in (video, audio, wav) if f.exists())
        for f in (video, audio, wav):
            f.unlink(missing_ok=True)
        shutil.rmtree(d / "tmp", ignore_errors=True)
        log.info("VOD video and audio deleted (%.1f GB freed), transcript and selection kept", freed / 1e9)
    em.stage("cleanup", "end")
    log.info("Done: %d clips in %s", len(clips), out_dir)
    em.vod_done(clips=len(clips), out_dir=str(out_dir.resolve()))
    return len(clips)


def _run_clip(slug: str, title: str, cfg: dict, ai: bool = False) -> tuple[int, str]:
    """Render one Twitch clip (#136); exit code and summary like :func:`_run`."""
    from . import twitch_clip

    em = events.current()
    em.clip = slug
    lock = twitch_clip.acquire_lock(slug)
    if lock is None:
        log.warning("Twitch clip %s is being processed by another run", slug)
        em.clip = None
        return 0, "Twitch clip already running"
    try:
        space.check_run(0, 1)
        twitch_clip.process_clip(slug, cfg, title, ai=ai)
        return 0, "1 Twitch clip"
    except events.Cancelled:
        log.info("Cancelled. Twitch clip %s stays open, finished steps will be reused.", slug)
        return EXIT_CANCELLED, "cancelled"
    except Exception as e:  # noqa: BLE001
        log.exception("Twitch clip %s failed", slug)
        em.error("clip_failed", failure_text(e), retryable=True)
        return 1, "Twitch clip failed"
    finally:
        em.clip = None
        lock.close()


def _run_file(path: Path, file_id: str, cfg: dict, cut: bool = False) -> tuple[int, str]:
    """Subtitle one finished video (#230), or let the AI ``cut`` a clip from it (#473); exit code and
    summary like :func:`_run`."""
    from . import own_cut, own_video

    em = events.current()
    em.vod = own_video.PREFIX + file_id
    lock = own_video.acquire_lock(file_id)
    if lock is None:
        log.warning("%s is being processed by another run", path.name)
        em.vod = None
        return 0, "video already running"
    try:
        # A subtitled video is about as long as its source, in up to two versions
        size = path.stat().st_size if path.is_file() else 0  # a missing file is reported below
        space.check_run(0, 1, output=0 if cut else 2 * size)
        (own_cut if cut else own_video).process_file(path, file_id, cfg)
        return 0, "1 clip from a video" if cut else "1 video subtitled"
    except events.Cancelled:
        log.info("Cancelled. %s keeps its transcript if it was finished.", path.name)
        return EXIT_CANCELLED, "cancelled"
    except Exception as e:  # noqa: BLE001
        log.exception("%s failed", path.name)
        em.error("clip_failed", failure_text(e), retryable=True)
        return 1, "video failed"
    finally:
        em.vod = None
        lock.close()


def _file_id(text: str) -> str:
    from .own_video import ID

    if not ID.match(text):
        raise argparse.ArgumentTypeError(f"not a file id: {text}")
    return text


SECTION_MARGIN = 2  # seconds downloaded around a clip in section mode (#128)


def shift(c: dict, words: list[dict], offset: int) -> tuple[dict, list[dict]]:
    """Clip and words on the timeline of a section that starts ``offset`` seconds into the VOD."""
    near = [w for w in words if w["end"] > c["start"] - 1 and w["start"] < c["end"] + 1]
    moved = [{**w, "start": w["start"] - offset, "end": w["end"] - offset} for w in near]
    removed = [[a - offset, b - offset] for a, b in c.get("removed") or []]
    moved_clip = {**c, "start": c["start"] - offset, "end": c["end"] - offset}
    if removed:
        moved_clip["removed"] = removed
    if c.get("segments"):
        moved_clip["segments"] = [
            {**s, "start": s["start"] - offset, "end": s["end"] - offset} for s in c["segments"]
        ]
    return moved_clip, moved


def _editor_previews(
    vod_id: str, d: Path, clips: list[dict], numbers: list[int], video: Path | None, cfg: dict
) -> None:
    """The editor's proxies, after all clips are finished (#369).

    A cancel stops them at once and only costs the missing ones: the VOD still counts as done.
    """
    em = events.current()
    for done, i in enumerate(numbers):
        em.progress("cleanup", 100 * done / len(numbers))
        try:
            em.check_cancel()
            proxy.make(vod_id, d, i, clips[i - 1], video, cfg)
        except events.Cancelled:
            log.info("Cancelled: %d editor previews are left out", len(numbers) - done)
            return


def _section_file(d: Path, i: int, c: dict) -> tuple[Path, int, int]:
    """File of the section of clip ``i`` and the seconds of the VOD it covers."""
    offset = max(0, int(c["start"]) - SECTION_MARGIN)
    end = math.ceil(c["end"]) + SECTION_MARGIN
    sec_dir = d / "sections"
    sec_dir.mkdir(exist_ok=True)
    return sec_dir / f"{i:02d}_{offset}_{end}.mp4", offset, end


def _section(d: Path, i: int, c: dict, words: list[dict], msgs, cfg: dict):
    """Source, loudness for the cuts, peaks, clip and words of one clip from its downloaded section (#128).

    Loudness and peaks only see the section, so peak protection may differ slightly from a render
    from the whole VOD.
    """
    video, offset, _ = _section_file(d, i, c)
    fine = peaks = None
    if cuts.settings(cfg)["enabled"]:
        wav = video.with_suffix(".wav")
        analyze.extract_audio(video, wav)
        samples = analyze.load_wav(wav)
        loud = analyze.loudness_per_second(samples)
        fine = analyze.loudness_per_second(samples, cuts.FRAME_RATE)
        chat = analyze.chat_per_second(msgs, offset + len(loud))[offset:]
        peaks = analyze.peak_seconds(loud, chat, len(msgs))
    rc, rwords = shift(c, words, offset)
    return video, fine, peaks or set(), rc, rwords


def _plan_cuts(c: dict, words: list[dict], fine, peaks: set[int], cfg: dict) -> list[tuple[float, float]]:
    """The kept pieces of a clip in VOD time, trimmed to ``clip_max_seconds`` (#124).

    ``fine`` is the loudness with ``cuts.FRAME_RATE`` values per second (#259), or ``None``. A clip
    whose times were set by hand (``times_by_user``, #227) keeps its length: it only loses its pauses.
    With ``cuts_decided`` (#306) the editor's segments are the pieces.
    """
    if c.get("cuts_decided") and c.get("segments"):
        return cuts.decided_pieces(c)
    pieces = cuts.keep_pieces(
        words, c["start"], c["end"], cfg, loud=fine, protect=peaks, rate=cuts.FRAME_RATE
    )
    if cuts.duration(pieces) < cfg["clip_min_seconds"]:
        log.info("Cuts would leave %.1f s, below clip_min_seconds: clip kept uncut", cuts.duration(pieces))
        pieces = [(c["start"], c["end"])]
    # Ranges cut out by hand (#261) always go, whatever length is left
    pieces = cuts.subtract(pieces, c.get("removed") or []) or pieces
    # The selection may pick a longer window with cuts on; clip_max_seconds applies after cutting,
    # but not to times set by hand
    if not cuts.settings(cfg)["enabled"] or c.get("times_by_user"):
        return pieces
    return cuts.fit(pieces, cfg["clip_max_seconds"], words)


def _shortened(c: dict, base: float, start: float, end: float) -> dict:
    """The clip that began at ``base``, now from ``start`` to ``end``: effects stay on their moment (#261)."""
    lead = start - base
    sfx = [
        {**x, "at": round(x["at"] - lead, 2)}
        for x in c.get("sfx_paths") or []
        if lead <= x["at"] < end - base
    ]
    return {**c, "start": start, "end": end, "sfx_paths": sfx}


def _apply_cuts(video: Path, c: dict, words: list[dict], fine, peaks: set[int], work: Path, cfg: dict):
    """Source, clip, words and kept pieces for the render (#124).

    Without cuts: the VOD, the clip (perhaps trimmed) and ``None``. With cuts: the joined pieces as an
    intermediate file, the clip and words on its timeline, and the pieces in VOD time.
    """
    if not cuts.settings(cfg)["enabled"] and not c.get("removed"):
        return video, c, words, None
    pieces = _plan_cuts(c, words, fine, peaks, cfg)
    if len(pieces) < 2:
        s, e = pieces[0]
        return video, _shortened(c, c["start"], s, e), words, None
    log.info(
        "Cuts: %.1f s of %.1f s kept in %d pieces", cuts.duration(pieces), c["end"] - c["start"], len(pieces)
    )
    rc, rwords = cuts.remap(c, words, pieces)
    return cuts.cut_source(video, pieces, work / "cut.mkv"), rc, rwords, pieces


def rendered_files(clean_dir: Path, music_dir: Path, name: str) -> list[Path]:
    """The versions of a clip that are there. A clip with a new title still has files with the old one."""
    files = [d / name for d in (clean_dir, music_dir) if (d / name).exists()]
    if not files:
        old = [
            f
            for d in (clean_dir, music_dir)
            for f in d.glob(f"{name[:3]}*.mp4")
            if not f.name.endswith(".part.mp4")  # left behind when the app was killed
        ]
        newest = max(old, key=lambda f: f.stat().st_mtime, default=None)
        files = [f for f in old if newest and f.name == newest.name]
    if not files:
        raise ValueError("render the clip before the AI edits it")
    return files


def _ai_cut(
    source: Path,
    c: dict,
    words: list[dict],
    chat: list,
    out: Path,
    work: Path,
    cfg: dict,
    vod_id: str,
    progress,
) -> None:
    """The AI's edit of a clip as an extra version (ADR 0013); the other versions stay as they are.

    ``c``, ``words`` and ``chat`` are in the time of ``source``. The AI sees the clip without the ranges
    cut out by hand, but with its pauses: it cuts them itself.
    """
    uncut = {**cfg, "cuts": {**cfg.get("cuts", {}), "enabled": False}}
    src, rc, rwords, pieces = _apply_cuts(source, c, words, None, set(), work, uncut)
    if pieces:
        chat = [(at, text) for t, text in chat if (at := cuts.to_clip_time(t, pieces)) is not None]
    said = [(t - rc["start"], text) for t, text in chat if rc["start"] <= t < rc["end"]]
    ai_cut_render.make(src, rc, rwords, said, out, work, cfg, vod_id, progress)


# Fields of a clip that only change its music and effects, or nothing in the video at all
_AUDIO_ONLY = {
    "music",
    "music_path",
    "music_lufs",
    "music_offset",
    "no_music",
    "sfx_paths",
    "caption",
    "reason",
    "cut_seconds",
    "pause_cuts",
    "layout_plan",
    "discarded",
    "discard_reason",
    "suggested",
    "duplicate",
}


# Settings that never change a clip's picture. The last four only feed the AI, and the app sends
# others with almost every run.
_NOT_IN_VIDEO = {"audio", "resolve_export", "references", "learned", "viewer_clips", "posted"}


def _video_key(c: dict, cfg: dict) -> str:
    """Everything the clip's picture and own sound depend on, but not its music and effects (#223)."""
    clip = {k: v for k, v in c.items() if k not in _AUDIO_ONLY}
    conf = {k: v for k, v in cfg.items() if k not in _NOT_IN_VIDEO}
    text = json.dumps([clip, conf], sort_keys=True, default=str)
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def _remix(c: dict, key: str, info_file: Path, clean: Path, out: Path, cfg: dict) -> bool:
    """Only the music or effects changed: mix them again onto the clean version (#223).

    Saves downloading the section and encoding the video again. False when the video itself
    must be rendered: other changes, no clean version, or a Resolve package (it holds the music).
    """
    info = read_json(info_file)
    if not info or info.get("key") != key or not clean.exists():
        return False
    if cfg.get("resolve_export", {}).get("enabled", False):
        return False
    if info.get("pieces"):
        rc, _ = cuts.remap({**c, "start": info["base_start"]}, [], [tuple(p) for p in info["pieces"]])
    else:
        rc = _shortened(c, info["base_start"], info["start"], info["end"])
    log.info("Only music or effects changed: mixing %s again", out.name)
    if not render.add_music(clean, rc, out, cfg):
        out.unlink(missing_ok=True)
    return True


def _note(name: str, c: dict) -> str:
    """A clip in captions.md. The app changes the caption in there (``set_listed_caption``)."""
    return (
        f"## {name}\n- Zeit im VOD: {hms(c['start'])} bis {hms(c['end'])}\n"
        f"- Titel: {c.get('overlay', '')}\n- Caption: {c.get('caption', '')}\n"
        f"- Musik: {c.get('music') or '-'}\n"
        f"- Effekte: {', '.join(x['file'] for x in c.get('sfx_paths', [])) or '-'}\n"
        f"- Warum: {c.get('reason', '')}\n"
    )


def acquire_lock(vod_id: str):
    """Lock per VOD: different VODs may run in parallel, the same VOD not twice."""
    return platform.try_lock(paths.current().data / vod_id / "run.lock")


EXIT_CANCELLED = 130


def _run_all[T](fn: Callable[[int], T], items: list[int], workers: int) -> dict[int, T]:
    """``fn`` for every item, ``workers`` at a time. The first failure stops items not yet started."""
    with ThreadPoolExecutor(workers, thread_name_prefix="render") as pool:
        futures = {i: pool.submit(fn, i) for i in items}
        try:
            done, _ = wait(futures.values(), return_when=FIRST_EXCEPTION)
            for f in done:
                f.result()  # re-raise the first failure before waiting for running items
            return {i: f.result() for i, f in futures.items()}
        except BaseException:
            pool.shutdown(cancel_futures=True)
            raise


def _workers(cfg: dict, clips: int) -> int:
    """How many clips render at once: the setting, or 2 on 8+ cores unless NVENC (session limit)."""
    n = cfg.get("parallel_renders", 0)
    if not n:
        try:
            nvenc = render.video_codec(cfg.get("encoder", "auto"))[1] == "h264_nvenc"
        except (RuntimeError, OSError):
            return 1  # no ffmpeg or a broken encoder: rendering reports it where it always did
        n = 1 if nvenc or (os.cpu_count() or 1) < 8 else 2
    return max(1, min(n, clips))


def _clip_numbers(text: str) -> set[int]:
    try:
        numbers = {int(n) for n in text.split(",") if n.strip()}
    except ValueError:
        raise argparse.ArgumentTypeError(f"not a list of clip numbers: {text}") from None
    if not numbers or min(numbers) < 1:
        raise argparse.ArgumentTypeError(f"not a list of clip numbers: {text}")
    return numbers


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(prog="vod2clips-core run")
    ap.add_argument("--config", required=True, type=Path, help="Einstellungen inkl. paths (JSON)")
    ap.add_argument("--vod", help="process this VOD ID (again, if already done)")
    ap.add_argument("--reselect", action="store_true", help="ask Claude for a new selection")
    ap.add_argument(
        "--select-only",
        action="store_true",
        help="stop after the selection so the clips can be reviewed (needs --vod)",
    )
    ap.add_argument(
        "--clips",
        type=_clip_numbers,
        help="render only these clips, e.g. 2,4, into the VOD's existing output folder (needs --vod)",
    )
    ap.add_argument(
        "--ai-cut",
        action="store_true",
        help="let the AI edit the clips of --clips, or the --twitch-clip, as an extra version (ADR 0013)",
    )
    ap.add_argument(
        "--ai-wish",
        default="",
        metavar="TEXT",
        help="change the last AI edit of that one clip or --cut-file after this wish (#474)",
    )
    ap.add_argument(
        "--ai-prompt",
        action="append",
        default=[],
        metavar="TEXT",
        help="what the AI should make of --cut-file (#513); can be given again, the last one counts most",
    )
    ap.add_argument(
        "--ai-plan", type=Path, metavar="JSON", help="render that AI edit again with this changed plan, no AI"
    )
    ap.add_argument("--twitch-clip", metavar="SLUG", help="render this Twitch clip instead of VODs (#136)")
    ap.add_argument("--title", default="", help="the Twitch clip's title, used as hook and caption")
    ap.add_argument(
        "--subtitle-file", type=Path, metavar="PATH", help="only add subtitles to this finished video (#230)"
    )
    ap.add_argument(
        "--cut-file", type=Path, metavar="PATH", help="let the AI edit one clip from this video (#473)"
    )
    ap.add_argument(
        "--file-id",
        type=_file_id,
        help="the app's id for that video (letters, digits, _ and -)",
    )
    ap.add_argument("--dry-run", action="store_true", help="only show which VODs would be processed")
    ap.add_argument(
        "--all",
        action="store_true",
        help="process all unprocessed VODs of the channel, oldest first",
    )
    ap.add_argument("--keep-awake", action="store_true", help="prevent standby (otherwise the app does this)")
    ap.add_argument("--json", action="store_true", help="only protocol events (NDJSON) on stdout")
    args = ap.parse_args(argv)
    if (args.select_only or args.clips) and not args.vod:
        ap.error("--select-only and --clips need --vod")
    if args.ai_cut and not (args.clips or args.twitch_clip):
        ap.error("--ai-cut needs --clips or --twitch-clip")
    if args.select_only and args.clips:
        ap.error("--select-only and --clips exclude each other")
    if args.twitch_clip and (args.vod or args.all or args.reselect or args.dry_run):
        ap.error("--twitch-clip excludes --vod, --all, --reselect and --dry-run")

    file = args.subtitle_file or args.cut_file
    option = "--cut-file" if args.cut_file else "--subtitle-file"
    if args.subtitle_file and args.cut_file:
        ap.error("--subtitle-file and --cut-file exclude each other")
    if file and (args.vod or args.all or args.reselect or args.dry_run or args.twitch_clip):
        ap.error(f"{option} excludes --vod, --all, --reselect, --dry-run and --twitch-clip")
    if bool(file) != bool(args.file_id):
        ap.error(f"{option} and --file-id go together")

    change = bool(args.ai_wish.strip()) or args.ai_plan is not None
    if change and not (args.cut_file or (args.ai_cut and (args.twitch_clip or len(args.clips) == 1))):
        ap.error("--ai-wish and --ai-plan need --cut-file, or --ai-cut with one clip")
    if args.ai_prompt and (change or not args.cut_file):
        ap.error("--ai-prompt needs --cut-file and excludes --ai-wish and --ai-plan")

    cfg = load_config(args.config)
    cfg["ai_prompts"] = args.ai_prompt
    if change:
        plan = json.loads(args.ai_plan.read_text(encoding="utf-8")) if args.ai_plan else None
        cfg["ai_change"] = {"wish": args.ai_wish.strip(), "plan": plan}
    if not args.json:
        setup_logging()
        return _run(args, cfg)[0]

    # Only events go to the real stdout; stray prints from libraries end up in stderr.
    em = events.Emitter(sys.stdout)
    events.use(em)
    real_stdout, sys.stdout = sys.stdout, sys.stderr
    try:
        setup_logging(events.LogHandler(em))
        em.hello(cuda=transcribe.cuda_available())
        em.listen_for_cancel()
        code, summary = _run(args, cfg)
        em.done(code, summary)
        return code
    finally:
        sys.stdout = real_stdout
        events.use(events.Emitter(enabled=False))


def _run(args: argparse.Namespace, cfg: dict) -> tuple[int, str]:
    """Process the VODs; returns exit code and a one-line summary for the ``done`` event."""
    em = events.current()
    if args.keep_awake:
        platform.keep_awake()
    try:
        resolve_export.install_script()
    except Exception as e:  # noqa: BLE001
        log.warning("Resolve script not installed: %s", e)
    if getattr(args, "subtitle_file", None):
        return _run_file(args.subtitle_file, args.file_id, cfg)  # no overlay or endcard involved
    render.warn_missing_files(cfg)
    if getattr(args, "cut_file", None):
        return _run_file(args.cut_file, args.file_id, cfg, cut=True)
    if getattr(args, "twitch_clip", None):
        return _run_clip(args.twitch_clip, args.title, cfg, ai=getattr(args, "ai_cut", False))
    state = read_json(state_file(), {"done": []})

    if args.vod:
        todo = [args.vod]
    else:
        todo = []
        try:
            with em.stage_span("list"):
                vods = twitch.list_vods(cfg["channel"], 500 if args.all else cfg["look_back_vods"])
                for vid in vods:
                    if vid in state["done"]:
                        continue
                    if not twitch.is_finished(twitch.vod_info(vid)):
                        log.info("VOD %s is still live, skipped", vid)
                        continue
                    todo.append(vid)
        except Exception as e:  # noqa: BLE001
            log.error(
                "Could not load the VOD list for '%s'. Check the channel name in config.json.\n%s",
                cfg["channel"],
                str(e)[-500:],
            )
            em.error("channel_not_found", f"VOD list for '{cfg['channel']}' could not be loaded")
            return 2, "VOD list unavailable"
        if args.all:
            todo.reverse()  # oldest first, they disappear from Twitch first
        else:
            todo = todo[: cfg["max_vods_per_run"]]

    if not todo:
        log.info("No new VODs.")
        return 0, "no new VODs"
    log.info("To process: %s", ", ".join(todo))
    if args.dry_run:
        return 0, f"dry run: {len(todo)} VOD(s) to process"

    failed = processed = clip_count = 0
    cancelled = False
    for vid in todo:
        if em.cancel_requested.is_set():
            cancelled = True
            break
        lock = acquire_lock(vid)
        if lock is None:
            log.warning("VOD %s is being processed by another run, skipped", vid)
            continue
        try:
            n = process_vod(
                vid,
                cfg,
                reselect=args.reselect,
                select_only=getattr(args, "select_only", False),
                only=getattr(args, "clips", None),
                ai_clips=getattr(args, "clips", None) if getattr(args, "ai_cut", False) else None,
            )
            processed += 1
            if n is None:
                continue  # waits for the review; not done yet
            clip_count += n
            if vid not in state["done"]:
                state["done"].append(vid)
                write_json(state_file(), state)
        except events.Cancelled:
            log.info("Cancelled. VOD %s stays open, finished steps will be reused.", vid)
            cancelled = True
            break
        except ClaudeUnavailable as e:
            log.error(
                "The AI for the selection is not reachable (%s). VOD %s is kept, no further VODs are "
                "started. Just run again later.",
                e,
                vid,
            )
            em.error("claude_unavailable", str(e)[:500], retryable=True)
            failed += 1
            break
        except Exception as e:  # noqa: BLE001
            log.exception("VOD %s failed", vid)
            em.error("vod_failed", failure_text(e), retryable=True)
            failed += 1
        finally:
            em.vod = None
            lock.close()
    summary = highlights.run_usage_summary()
    if summary:
        log.info(summary)
    result = f"{processed} VOD(s), {clip_count} clip(s)" + (f", {failed} failed" if failed else "")
    if cancelled:
        return EXIT_CANCELLED, "cancelled after " + result
    return (1 if failed else 0), result
