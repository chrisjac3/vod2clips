"""Twitch-VOD -> TikTok-Clips.

Aufruf: vod2clips-core run --config <datei> [--vod ID] [--reselect] [--dry-run] [--all]
"""

import argparse
import re
import shutil
import time
from pathlib import Path

from . import analyze, highlights, paths, platform, render, resolve_export, transcribe, twitch
from .util import hms, load_config, log, read_json, setup_logging, write_json


def state_file() -> Path:
    return paths.current().data / "state.json"


class ClaudeUnavailable(RuntimeError):
    """Claude hat keine Auswahl geliefert (z. B. Nutzungslimit oder abgemeldet)."""


def slug(text: str) -> str:
    s = re.sub(r"[^\w\- ]", "", text, flags=re.UNICODE).strip().replace(" ", "_")
    return s[:50] or "clip"


def process_vod(vod_id: str, cfg: dict, reselect: bool = False) -> int:
    d = paths.current().data / vod_id
    d.mkdir(parents=True, exist_ok=True)
    video, chat_file, wav = d / "vod.mp4", d / "chat.json", d / "audio.wav"

    twitch.download_chat(vod_id, chat_file)
    twitch.download_video(vod_id, video, cfg["quality"], cfg["download_threads"])
    analyze.extract_audio(video, wav)

    analyze.configure(cfg)
    samples = analyze.load_wav(wav)
    duration = len(samples) / analyze.SR
    loud = analyze.loudness_per_second(samples)
    msgs = analyze.load_chat(chat_file)
    chat = analyze.chat_per_second(msgs, len(loud))
    score = analyze.score_timeline(loud, chat, len(msgs))
    cands = analyze.pick_candidates(score, cfg["candidate_count"], cfg["candidate_window_seconds"])
    heat = analyze.heat_lines(analyze.loud_score(loud), chat, msgs)
    log.info(
        "VOD %s: %s lang, %d Chat-Nachrichten, %d Kandidaten", vod_id, hms(duration), len(msgs), len(cands)
    )

    tr_file = d / "transcript.json"
    tr = read_json(tr_file)
    if tr is None:
        model, device = transcribe.load_model(cfg)
        mode = cfg.get("transcribe_mode", "auto")
        full = mode == "full" or (mode == "auto" and device == "cuda")
        spans = [(0, int(duration))] if full else [(c["start"], c["end"]) for c in cands]
        segments = transcribe.transcribe_spans(model, samples, spans, cfg["language"])
        tr = {"full": full, "spans": spans, "segments": segments}
        write_json(tr_file, tr)
        del model
    full, spans, segments = tr["full"], [tuple(s) for s in tr["spans"]], tr["segments"]
    words = [w for s in segments for w in s["words"]]

    sel_file = d / "selection.json"
    clips = None if reselect else read_json(sel_file)
    if clips is None:
        prompt_input = highlights.build_input(cfg, segments, heat, cands, full)
        if full and len(prompt_input) > 450_000:
            prompt_input = highlights.build_input(cfg, segments, heat, cands, False)
        try:
            raw = highlights.ask_claude(cfg, prompt_input, vod_id)
            clips = highlights.normalize(raw, cfg, words, duration, spans)
        except Exception as e:  # noqa: BLE001
            # Lieber spaeter mit Claude als jetzt nur mit Signal-Spitzen: VOD und Transkript bleiben liegen
            raise ClaudeUnavailable(str(e)[:500]) from e
        missing = cfg["clips_per_vod"] - len(clips)
        if missing > 0:
            log.warning("Nur %d Clips von Claude, fuelle %d aus Signal-Spitzen auf", len(clips), missing)
            clips += highlights.fallback(cands, cfg, duration, taken=clips, count=missing)
        write_json(sel_file, clips)

    out_dir = paths.current().output / f"{time.strftime('%Y-%m-%d')}_{vod_id}"
    clean_dir, music_dir = out_dir / "ohne_musik", out_dir / "mit_musik"
    for p in (clean_dir, music_dir):
        p.mkdir(parents=True, exist_ok=True)
    both = cfg.get("audio", {}).get("both_versions", True)
    notes = [f"# Clips aus VOD {vod_id}\n"]
    packages = []
    for i, c in enumerate(clips, 1):
        highlights.ensure_music(c, cfg)
        name = f"{i:02d}_{slug(c['title'])}.mp4"
        log.info("Render %s (%s - %s)", name, hms(c["start"]), hms(c["end"]))
        work = d / "work" / f"{i:02d}"
        clean = clean_dir / name if both else work / "clean.mp4"
        segments = render.render_clip(video, c, words, clean, work, cfg)
        if not render.add_music(clean, c, music_dir / name, cfg) and not both:
            shutil.copy2(clean, music_dir / name)
        if cfg.get("resolve_export", {}).get("enabled", False):
            try:
                packages.append(
                    resolve_export.export_clip(
                        video,
                        c,
                        words,
                        segments,
                        out_dir / "resolve" / Path(name).stem,
                        work / "resolve",
                        cfg,
                    )
                )
            except Exception:  # noqa: BLE001  (fertige MP4s sind wichtiger als das Resolve-Paket)
                log.exception("Resolve-Paket fuer %s fehlgeschlagen", name)
        notes.append(
            f"## {name}\n- Zeit im VOD: {hms(c['start'])} bis {hms(c['end'])}\n"
            f"- Titel: {c.get('overlay', '')}\n- Caption: {c.get('caption', '')}\n"
            f"- Musik: {c.get('music') or '-'}\n"
            f"- Effekte: {', '.join(x['file'] for x in c.get('sfx_paths', [])) or '-'}\n"
            f"- Warum: {c.get('reason', '')}\n"
        )
    if packages:
        resolve_export.write_index(out_dir / "resolve", vod_id, packages)
    if not any(music_dir.iterdir()):
        music_dir.rmdir()  # keine Musik- oder Effektdateien vorhanden
    (out_dir / "captions.md").write_text("\n".join(notes), encoding="utf-8")
    shutil.rmtree(d / "work", ignore_errors=True)
    if not cfg.get("keep_vod", True):
        del samples  # Memory-Map schliessen, sonst sperrt Windows die WAV-Datei
        freed = sum(f.stat().st_size for f in (video, wav) if f.exists())
        for f in (video, wav):
            f.unlink(missing_ok=True)
        shutil.rmtree(d / "tmp", ignore_errors=True)
        log.info("VOD-Video und Audio geloescht (%.1f GB frei), Transkript und Auswahl bleiben", freed / 1e9)
    log.info("Fertig: %d Clips in %s", len(clips), out_dir)
    return len(clips)


def acquire_lock(vod_id: str):
    """Sperre pro VOD: verschiedene VODs duerfen parallel laufen, dasselbe VOD nicht doppelt."""
    return platform.try_lock(paths.current().data / vod_id / "run.lock")


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(prog="vod2clips-core run")
    ap.add_argument("--config", required=True, type=Path, help="Einstellungen inkl. paths (JSON)")
    ap.add_argument("--vod", help="bestimmte VOD-ID verarbeiten (auch erneut)")
    ap.add_argument("--reselect", action="store_true", help="Claude-Auswahl neu erzeugen")
    ap.add_argument("--dry-run", action="store_true", help="nur anzeigen, welche VODs dran waeren")
    ap.add_argument(
        "--all",
        action="store_true",
        help="alle noch nicht verarbeiteten VODs des Kanals abarbeiten, aelteste zuerst",
    )
    ap.add_argument("--keep-awake", action="store_true", help="Standby verhindern (macht sonst die App)")
    args = ap.parse_args(argv)

    cfg = load_config(args.config)
    setup_logging()
    if args.keep_awake:
        platform.keep_awake()
    try:
        resolve_export.install_script()
    except Exception as e:  # noqa: BLE001
        log.warning("Resolve-Skript nicht installiert: %s", e)
    state = read_json(state_file(), {"done": []})

    if args.vod:
        todo = [args.vod]
    else:
        todo = []
        try:
            vods = twitch.list_vods(cfg["channel"], 500 if args.all else cfg["look_back_vods"])
        except Exception as e:  # noqa: BLE001
            log.error(
                "VOD-Liste fuer '%s' nicht ladbar. Kanalname in config.json pruefen.\n%s",
                cfg["channel"],
                str(e)[-500:],
            )
            return 2
        for vid in vods:
            if vid in state["done"]:
                continue
            if not twitch.is_finished(twitch.vod_info(vid)):
                log.info("VOD %s laeuft noch, uebersprungen", vid)
                continue
            todo.append(vid)
        if args.all:
            todo.reverse()  # aelteste zuerst, die verschwinden als Erstes von Twitch
        else:
            todo = todo[: cfg["max_vods_per_run"]]

    if not todo:
        log.info("Keine neuen VODs.")
        return 0
    log.info("Zu verarbeiten: %s", ", ".join(todo))
    if args.dry_run:
        return 0

    failed = 0
    for vid in todo:
        lock = acquire_lock(vid)
        if lock is None:
            log.warning("VOD %s wird gerade von einem anderen Durchgang verarbeitet, uebersprungen", vid)
            continue
        try:
            process_vod(vid, cfg, reselect=args.reselect)
            if vid not in state["done"]:
                state["done"].append(vid)
                write_json(state_file(), state)
        except ClaudeUnavailable as e:
            log.error(
                "Claude nicht erreichbar (%s). VOD %s bleibt liegen, weitere VODs werden "
                "nicht angefangen. Spaeter einfach erneut starten.",
                e,
                vid,
            )
            failed += 1
            break
        except Exception:  # noqa: BLE001
            log.exception("VOD %s fehlgeschlagen", vid)
            failed += 1
        finally:
            lock.close()
    summary = highlights.run_usage_summary()
    if summary:
        log.info(summary)
    return 1 if failed else 0
