import re

import pytest

from vod2clips_core import highlights, paths

PLACEHOLDER = re.compile(r"(?<!\{)\{[a-z_]*\}(?!\})")


@pytest.fixture
def default_prompt(tmp_paths):
    paths.use(paths.Paths(**{**tmp_paths.__dict__, "prompt": None}))


@pytest.mark.parametrize("lang", ["de", "en"])
def test_packaged_templates_are_channel_neutral(lang, cfg, default_prompt):
    text = (highlights.PROMPTS / f"highlights.{lang}.md").read_text(encoding="utf-8")
    assert "examplechannel" not in text
    for word in ("KEKW", "OMEGALUL", "LUL", "Pog"):
        assert word not in text
    out = highlights.build_input(dict(cfg, language=lang), [], [], [], full=True)
    assert not PLACEHOLDER.search(out.split("\n## ")[0]), "unfilled placeholder"
    assert '"start": "HH:MM:SS"' in out  # escaped JSON braces survive formatting


def test_language_picks_template(cfg, default_prompt):
    de = highlights.build_input(dict(cfg, language="de"), [], [], [], full=True)
    en = highlights.build_input(dict(cfg, language="en"), [], [], [], full=True)
    assert de.startswith("Du schneidest") and en.startswith("You cut")
    assert highlights.build_input(dict(cfg, language="fr"), [], [], [], full=True).startswith("You cut")


def test_without_style_settings(cfg, default_prompt):
    out = highlights.build_input(dict(cfg, language="de"), [], [], [], full=True)
    assert "Twitch-Kanal examplechannel." in out
    assert "Beispiele fuer den Stil" not in out and "Typische Reaktionen" not in out
    assert "starkes Signal. Nicht jede" in out


def test_with_style_settings(cfg, default_prompt):
    style = {
        "channel_name": "Example Channel",
        "title_examples": ["POV: DER BOSS", " ", "NIEMALS AUFGEBEN"],
        "chat_hints": ["xdd", "Clap"],
    }
    out = highlights.build_input(dict(cfg, language="de", prompt=style), [], [], [], full=True)
    assert "Twitch-Kanal Example Channel." in out
    assert '- Beispiele fuer den Stil dieses Kanals: "POV: DER BOSS", "NIEMALS AUFGEBEN"\n' in out
    assert "starkes Signal. Typische Reaktionen in diesem Chat: xdd, Clap. Nicht jede" in out
    en = highlights.build_input(dict(cfg, language="en", prompt=style), [], [], [], full=True)
    assert "Examples of this channel's style:" in en and "Typical reactions in this chat: xdd, Clap." in en


def test_own_template_still_wins(cfg, tmp_paths):
    out = highlights.build_input(cfg, [], [], [], full=True)
    assert out.startswith("Kanal examplechannel:")
