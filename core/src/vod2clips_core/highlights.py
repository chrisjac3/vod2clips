"""Clip-Auswahl ueber Claude Code im Headless-Modus (laeuft ueber das Claude-Abo)."""

import csv
import json
import re
import subprocess
import time
from pathlib import Path

from . import assets, events, paths
from .util import claude_cli, hms, log


def usage_csv():
    return paths.current().logs / "claude_usage.csv"


RUN_USAGE = {"calls": 0, "input": 0, "cache_write": 0, "cache_read": 0, "output": 0, "cost": 0.0}

TS = re.compile(r"^(\d+):(\d{1,2}):(\d{1,2}(?:\.\d+)?)$")


def parse_ts(v) -> float:
    if isinstance(v, (int, float)):
        return float(v)
    m = TS.match(str(v).strip())
    if not m:
        raise ValueError(f"Ungueltiger Zeitstempel: {v}")
    return int(m[1]) * 3600 + int(m[2]) * 60 + float(m[3])


PROMPTS = Path(__file__).parent / "prompts"

# Lines added to the packaged templates for the optional style settings, per template language.
STYLE_LINES = {
    "de": {
        "title_examples": "- Beispiele fuer den Stil dieses Kanals: {}\n",
        "chat_hints": " Typische Reaktionen in diesem Chat: {}.",
    },
    "en": {
        "title_examples": "- Examples of this channel's style: {}\n",
        "chat_hints": " Typical reactions in this chat: {}.",
    },
}


def prompt_template(cfg: dict) -> tuple[str, str]:
    """Template text and its language: the configured file, else the packaged default."""
    own = paths.current().prompt
    lang = "de" if str(cfg.get("language", "")).lower().startswith("de") else "en"
    if own:
        return own.read_text(encoding="utf-8"), lang
    return (PROMPTS / f"highlights.{lang}.md").read_text(encoding="utf-8"), lang


def style_fields(cfg: dict, lang: str) -> dict:
    """Channel-specific prompt parts from the ``prompt`` settings; empty when not configured."""
    pcfg = cfg.get("prompt", {})
    lines = STYLE_LINES[lang]
    examples = [str(e).strip() for e in pcfg.get("title_examples", []) if str(e).strip()]
    hints = [str(h).strip() for h in pcfg.get("chat_hints", []) if str(h).strip()]
    return {
        "channel_name": pcfg.get("channel_name") or cfg["channel"],
        "title_examples": lines["title_examples"].format(", ".join(f'"{e}"' for e in examples))
        if examples
        else "",
        "chat_hints": lines["chat_hints"].format(", ".join(hints)) if hints else "",
    }


def build_input(cfg: dict, segments: list[dict], heat: list[str], cands: list[dict], full: bool) -> str:
    tmpl, lang = prompt_template(cfg)
    acfg = cfg.get("audio", {})
    head = tmpl.format(
        **style_fields(cfg, lang),
        channel=cfg["channel"],
        clips=cfg["clips_per_vod"],
        clips_max=cfg.get("clips_max_per_vod", cfg["clips_per_vod"]),
        min=cfg["clip_min_seconds"],
        max=cfg["clip_max_seconds"],
        max_sfx=acfg.get("max_sfx", 3),
    )
    mus = list(assets.music()) if acfg.get("music", True) else []
    fx = list(assets.sfx()) if acfg.get("sfx", True) else []
    parts = [
        head,
        "\n## Musik-Dateien\n",
        "\n".join(mus) or "(keine, Feld leer lassen)",
        "\n## Soundeffekt-Dateien\n",
        "\n".join(fx) or "(keine, Liste leer lassen)",
        "\n## Auffaellige Minuten\n",
        "\n".join(heat) or "(keine Daten)",
        "\n## Transkript\n",
    ]
    if full:
        parts += [f"[{hms(s['start'])}] {s['text']}" for s in segments]
    else:
        for c in cands:
            parts.append(f"\n=== Ausschnitt {hms(c['start'])} bis {hms(c['end'])} ===")
            parts += [
                f"[{hms(s['start'])}] {s['text']}" for s in segments if c["start"] <= s["start"] < c["end"]
            ]
    return "\n".join(parts)


def _fmt(n: int) -> str:
    return f"{n:,}".replace(",", ".")


def record_usage(envelope: dict, vod_id: str, model: str) -> None:
    """Tokenverbrauch eines claude-Aufrufs anzeigen, fuer den Lauf aufsummieren und in logs/ ablegen."""
    u = envelope.get("usage") or {}
    row = {
        "zeit": time.strftime("%Y-%m-%d %H:%M:%S"),
        "vod": vod_id,
        "modell": model,
        "input": int(u.get("input_tokens") or 0),
        "cache_write": int(u.get("cache_creation_input_tokens") or 0),
        "cache_read": int(u.get("cache_read_input_tokens") or 0),
        "output": int(u.get("output_tokens") or 0),
        "kosten_usd": float(envelope.get("total_cost_usd") or 0.0),
        "dauer_s": round((envelope.get("duration_ms") or 0) / 1000, 1),
    }
    events.current().usage(
        model=model,
        input=row["input"],
        cache_write=row["cache_write"],
        cache_read=row["cache_read"],
        output=row["output"],
        cost_usd=row["kosten_usd"],
        duration_s=row["dauer_s"],
    )
    RUN_USAGE["calls"] += 1
    for k in ("input", "cache_write", "cache_read", "output"):
        RUN_USAGE[k] += row[k]
    RUN_USAGE["cost"] += row["kosten_usd"]
    total_in = row["input"] + row["cache_write"] + row["cache_read"]
    log.info(
        "Claude-Verbrauch: %s Tokens Eingabe, %s Ausgabe, %.0f s (API-Gegenwert ca. %.2f USD)",
        _fmt(total_in),
        _fmt(row["output"]),
        row["dauer_s"],
        row["kosten_usd"],
    )
    csv_file = usage_csv()
    new = not csv_file.exists()
    csv_file.parent.mkdir(parents=True, exist_ok=True)
    with open(csv_file, "a", newline="", encoding="utf-8") as f:
        w = csv.DictWriter(f, fieldnames=list(row), delimiter=";")
        if new:
            w.writeheader()
        w.writerow(row)


def run_usage_summary() -> str | None:
    r = RUN_USAGE
    if not r["calls"]:
        return None
    total_in = r["input"] + r["cache_write"] + r["cache_read"]
    return (
        f"Claude in diesem Lauf: {r['calls']} Aufruf(e), {_fmt(total_in)} Tokens Eingabe, "
        f"{_fmt(r['output'])} Ausgabe (API-Gegenwert ca. {r['cost']:.2f} USD)"
    )


def ask_claude(cfg: dict, prompt_input: str, vod_id: str = "") -> list[dict]:
    cmd = [
        claude_cli(),
        "-p",
        "Die vollstaendige Aufgabe und alle Daten stehen in der Eingabe. "
        "Antworte nur mit dem geforderten JSON-Array.",
        "--output-format",
        "json",
        "--tools",
        "",
        "--no-session-persistence",
        "--max-turns",
        "1",
        "--model",
        cfg.get("claude_model", "sonnet"),
    ]
    log.info("Frage Claude nach Highlights (%d Zeichen Kontext) ...", len(prompt_input))
    res = subprocess.run(
        cmd,
        input=prompt_input,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=cfg.get("claude_timeout_seconds", 900),
        cwd=paths.current().data,
    )
    if res.returncode != 0:
        raise RuntimeError(f"claude -p fehlgeschlagen: {(res.stderr or res.stdout)[-1000:]}")
    envelope = json.loads(res.stdout)
    try:
        record_usage(envelope, vod_id, cfg.get("claude_model", "sonnet"))
    except Exception as e:  # noqa: BLE001  (Statistik darf die Pipeline nie aufhalten)
        log.warning("Tokenverbrauch nicht auswertbar: %s", e)
    if envelope.get("is_error"):
        raise RuntimeError(f"Claude meldet Fehler: {str(envelope.get('result'))[:500]}")
    text = envelope.get("result", "")
    a, b = text.find("["), text.rfind("]")
    if a < 0 or b < a:
        raise ValueError(f"Keine JSON-Liste in der Antwort: {text[:300]}")
    return json.loads(text[a : b + 1])


def _snap(t: float, words: list[dict], key: str, maxdist: float = 2.0) -> float:
    best = None
    for w in words:
        d = abs(w[key] - t)
        if d <= maxdist and (best is None or d < best[0]):
            best = (d, w[key])
    return best[1] if best else t


def normalize(
    raw: list[dict], cfg: dict, words: list[dict], duration: float, spans: list[tuple[int, int]]
) -> list[dict]:
    lo, hi = cfg["clip_min_seconds"], cfg["clip_max_seconds"]
    mus, fx = assets.music(), assets.sfx()
    max_sfx = cfg.get("audio", {}).get("max_sfx", 3)
    clips = []
    for r in raw:
        try:
            s, e = parse_ts(r["start"]), parse_ts(r["end"])
        except (KeyError, ValueError) as ex:
            log.warning("Clip verworfen: %s", ex)
            continue
        s = max(0.0, _snap(s, words, "start") - 0.25)
        e = min(duration, _snap(e, words, "end") + 0.5)
        if e - s > hi:
            e = s + hi
        if e - s < lo:
            e = min(duration, s + lo)
        if not any(a - 5 <= s and e <= b + 5 for a, b in spans):
            log.warning("Clip %s-%s liegt ausserhalb der transkribierten Bereiche, verworfen", hms(s), hms(e))
            continue
        if any(s < c["end"] and c["start"] < e for c in clips):
            continue
        music = str(r.get("music") or "").strip()
        if music and music not in mus:
            log.warning("Musik '%s' nicht gefunden, ignoriert", music)
            music = ""
        sfx = []
        for item in (r.get("sfx") or [])[:max_sfx]:
            try:
                t, name = parse_ts(item["time"]), str(item["file"]).strip()
            except (KeyError, TypeError, ValueError):
                continue
            if name in fx and s <= t < e:
                sfx.append({"file": name, "at": round(t - s, 2), "path": str(fx[name])})
            else:
                log.warning("Soundeffekt '%s' bei %s verworfen", name, item.get("time"))
        clips.append(
            {
                "start": round(s, 2),
                "end": round(e, 2),
                "title": str(r.get("title", "clip"))[:80],
                "overlay": str(r.get("overlay") or r.get("hook") or "")[:60],
                "caption": str(r.get("caption", "")),
                "reason": str(r.get("reason", "")),
                "music": music,
                "music_path": str(mus[music]) if music else "",
                "sfx_paths": sfx,
            }
        )
        if len(clips) >= cfg.get("clips_max_per_vod", cfg["clips_per_vod"]):
            break
    return clips


def fallback(
    cands: list[dict], cfg: dict, duration: float, taken: list[dict] | None = None, count: int | None = None
) -> list[dict]:
    """Ohne (genug) Claude-Clips: die staerksten Signal-Spitzen mit festem Vorlauf, ohne Ueberschneidung."""
    taken = list(taken or [])
    count = cfg["clips_per_vod"] if count is None else count
    length = min(cfg["clip_max_seconds"], max(cfg["clip_min_seconds"], 40))
    out = []
    for c in sorted(cands, key=lambda c: -c["score"]):
        if len(out) >= count:
            break
        s = max(0.0, c["peak"] - length * 0.75)
        e = min(duration, s + length)
        if any(s < t["end"] and t["start"] < e for t in taken + out):
            continue
        out.append(
            {
                "start": s,
                "end": e,
                "title": f"peak_{hms(c['peak'])}",
                "overlay": "",
                "caption": "",
                "reason": "Fallback: Signal-Spitze",
                "music": "",
                "music_path": "",
                "sfx_paths": [],
            }
        )
    return out


def ensure_music(clip: dict, cfg: dict) -> None:
    """Hat Claude keine Musik gewaehlt, einen laengeren Track aus assets/musik nehmen."""
    acfg = cfg.get("audio", {})
    if clip.get("music_path") or not (acfg.get("music", True) and acfg.get("music_always", True)):
        return
    tracks = sorted(n for n, p in assets.music().items() if p.stat().st_size > 1_000_000)
    if not tracks:
        return
    name = tracks[int(clip["start"] * 100) % len(tracks)]  # stabil pro Clip, aber gestreut
    clip["music"], clip["music_path"] = name, str(assets.music()[name])
