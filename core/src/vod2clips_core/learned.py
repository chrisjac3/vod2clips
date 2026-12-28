"""Earlier review decisions in the selection prompt (#324).

The app passes ``learned``: suggestions the user kept or discarded in earlier reviews, oldest
first. The newest of each kind go into the prompt as examples, once there are enough of them, with the
reason for discarding one and the times the user changed (#475).
"""

import statistics

MIN_DECISIONS = 10
MIN_POSTS = 10
PER_END = 5
PER_KIND = 10

PROMPT_TEXT = {
    "de": {
        "head": "\n## Fruehere Entscheidungen\n"
        "Aus frueheren VODs dieses Kanals hat der Nutzer diese Vorschlaege behalten oder verworfen. "
        "Waehle Momente, die den behaltenen aehneln, und meide solche wie die verworfenen. "
        "Uebernimm keine Titel daraus.",
        "kept": "Behalten (im Schnitt {avg} s):",
        "dropped": "Verworfen (im Schnitt {avg} s):",
        "item": '- "{title}" / Overlay "{hook}", {seconds} s',
        "why": ", Grund: {}",
        "moved": ", Nutzer hat {} verschoben",
        "start": "den Start um {:+.0f} s",
        "end": "das Ende um {:+.0f} s",
        "and": " und ",
        "times": "Wo der Nutzer die Zeiten geaendert hat, waehle Start und Ende gleich so.",
        "reasons": {
            "boring": "langweilig",
            "no_context": "ohne Vorwissen nicht verstaendlich",
            "no_payoff": "keine Pointe",
            "too_long": "zu lang",
            "too_short": "zu kurz",
            "unwanted": "will der Nutzer nicht posten",
        },
    },
    "en": {
        "head": "\n## Earlier decisions\n"
        "From earlier VODs of this channel the user kept or discarded these suggestions. "
        "Choose moments like the kept ones and avoid ones like the discarded. "
        "Do not reuse their titles.",
        "kept": "Kept (on average {avg} s):",
        "dropped": "Discarded (on average {avg} s):",
        "item": '- "{title}" / overlay "{hook}", {seconds} s',
        "why": ", reason: {}",
        "moved": ", the user moved {}",
        "start": "the start by {:+.0f} s",
        "end": "the end by {:+.0f} s",
        "and": " and ",
        "times": "Where the user changed the times, choose start and end like that right away.",
        "reasons": {
            "boring": "boring",
            "no_context": "not clear without knowing what came before",
            "no_payoff": "no punchline",
            "too_long": "too long",
            "too_short": "too short",
            "unwanted": "the user does not want to post it",
        },
    },
}


def _item(d: dict, t: dict) -> str:
    line = t["item"].format(title=d["title"], hook=d["hook"], seconds=round(d["seconds"]))
    if d.get("reason") in t["reasons"]:
        line += t["why"].format(t["reasons"][d["reason"]])
    moves = zip(("start", "end"), d.get("moved") or (), strict=False)
    if moved := [t[side].format(by) for side, by in moves if abs(by) >= 1]:
        line += t["moved"].format(t["and"].join(moved))
    return line


def prompt_lines(cfg: dict, lang: str) -> list[str]:
    """The prompt section for ``learned``; empty below MIN_DECISIONS or when it is switched off."""
    decisions = cfg.get("learned") or []
    if not cfg.get("prompt", {}).get("learn_from_review", True) or len(decisions) < MIN_DECISIONS:
        return []
    t = PROMPT_TEXT[lang]
    lines = [t["head"]]
    for kept, label in ((True, "kept"), (False, "dropped")):
        group = [d for d in decisions if d["kept"] is kept]
        if not group:
            continue
        avg = round(sum(d["seconds"] for d in group) / len(group))
        lines.append(t[label].format(avg=avg))
        newest = group[-PER_KIND:]
        lines += [_item(d, t) for d in newest]
        if any(d.get("moved") for d in newest):
            lines.append(t["times"])
    return lines


POSTED_TEXT = {
    "de": {
        "head": "\n## Ergebnisse auf TikTok\n"
        "So liefen fruehere Clips dieses Kanals auf TikTok (Median {median} Aufrufe). Achte darauf, was die "
        "erfolgreichen von den schwachen unterscheidet: Thema, Art des Moments, Hook und Laenge. Das ist ein "
        "Hinweis, kein Gesetz. Uebernimm keine Titel daraus.",
        "best": "Am erfolgreichsten:",
        "worst": "Am schwaechsten:",
        "item": '- "{title}" / Overlay "{hook}", {seconds} s: {views} Aufrufe, {likes} Likes',
    },
    "en": {
        "head": "\n## Results on TikTok\n"
        "This is how earlier clips of this channel did on TikTok (median {median} views). Look at what "
        "sets the successful ones apart from the weak ones: topic, kind of moment, hook and length. It is a "
        "hint, not a law. Do not reuse their titles.",
        "best": "Most successful:",
        "worst": "Weakest:",
        "item": '- "{title}" / overlay "{hook}", {seconds} s: {views} views, {likes} likes',
    },
}


def posted_lines(cfg: dict, lang: str) -> list[str]:
    """The prompt section for ``posted``, clips with their TikTok numbers (#476).

    Empty below MIN_POSTS, when learning is switched off, or when all did about the same.
    """
    posts = sorted(cfg.get("posted") or [], key=lambda p: p["views"], reverse=True)
    if not cfg.get("prompt", {}).get("learn_from_review", True) or len(posts) < MIN_POSTS:
        return []
    n = min(PER_END, len(posts) // 3)
    best, worst = posts[:n], posts[-n:]
    if best[-1]["views"] < 2 * worst[0]["views"]:
        return []  # nothing to tell apart
    t = POSTED_TEXT[lang]
    lines = [t["head"].format(median=round(statistics.median(p["views"] for p in posts)))]
    for group, label in ((best, "best"), (worst, "worst")):
        lines.append(t[label])
        lines += [t["item"].format(**{**p, "seconds": round(p["seconds"])}) for p in group]
    return lines
