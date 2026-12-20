"""Earlier review decisions in the selection prompt (#324).

The app passes ``learned``: suggestions the user kept or discarded in earlier reviews, oldest
first. The newest of each kind go into the prompt as examples, once there are enough of them.
"""

MIN_DECISIONS = 10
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
    },
    "en": {
        "head": "\n## Earlier decisions\n"
        "From earlier VODs of this channel the user kept or discarded these suggestions. "
        "Choose moments like the kept ones and avoid ones like the discarded. "
        "Do not reuse their titles.",
        "kept": "Kept (on average {avg} s):",
        "dropped": "Discarded (on average {avg} s):",
        "item": '- "{title}" / overlay "{hook}", {seconds} s',
    },
}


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
        for d in group[-PER_KIND:]:
            lines.append(t["item"].format(title=d["title"], hook=d["hook"], seconds=round(d["seconds"])))
    return lines
