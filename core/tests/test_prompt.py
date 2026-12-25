import json
import re
import subprocess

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


SEGS = [{"start": 65.0, "end": 70.0, "text": "hello"}]
CANDS = [{"start": 60.0, "end": 120.0}]


@pytest.mark.parametrize("full", [True, False])
def test_german_input_keeps_the_original_text(cfg, default_prompt, full):
    out = highlights.build_input(
        dict(cfg, language="de", audio={"music": False, "sfx": False}), SEGS, [], CANDS, full
    )
    body = out[out.index("\n## Musik-Dateien\n") :]
    expected = (
        "\n## Musik-Dateien\n\n(keine, Feld leer lassen)"
        "\n\n## Soundeffekt-Dateien\n\n(keine, Liste leer lassen)"
        "\n\n## Auffaellige Minuten\n\n(keine Daten)\n\n## Transkript\n\n"
    )
    excerpt = "" if full else "\n=== Ausschnitt 00:01:00 bis 00:02:00 ===\n"
    assert body == expected + excerpt + "[00:01:05] hello"


@pytest.mark.parametrize("full", [True, False])
def test_english_input_is_english_throughout(cfg, default_prompt, full):
    out = highlights.build_input(
        dict(cfg, language="en", audio={"music": False, "sfx": False}), SEGS, [], CANDS, full
    )
    body = out[out.index("\n## Music files\n") :]
    expected = (
        "\n## Music files\n\n(none, leave the field empty)"
        "\n\n## Sound effect files\n\n(none, leave the list empty)"
        "\n\n## Notable minutes\n\n(no data)\n\n## Transcript\n\n"
    )
    excerpt = "" if full else "\n=== Excerpt 00:01:00 to 00:02:00 ===\n"
    assert body == expected + excerpt + "[00:01:05] hello"
    for german in ("Musik", "keine", "Auffaellige", "Transkript", "Ausschnitt", " bis "):
        assert german not in body


@pytest.mark.parametrize(
    ("lang", "start"), [("de", "Die vollstaendige Aufgabe"), ("en", "The complete task")]
)
def test_claude_instruction_follows_the_language(cfg, monkeypatch, lang, start):
    seen = {}

    def run(cmd, **kwargs):
        seen["cmd"] = cmd
        raise RuntimeError("stop")

    monkeypatch.setattr(highlights, "claude_cli", lambda: "claude")
    monkeypatch.setattr(subprocess, "run", run)
    with pytest.raises(RuntimeError, match="stop"):
        highlights.ask_claude(dict(cfg, language=lang), "input")
    assert seen["cmd"][seen["cmd"].index("-p") + 1].startswith(start)


def test_claude_runs_without_any_tools_or_mcp_servers(cfg, monkeypatch):
    """The transcript is not trusted: no tools, MCP servers, skills or prompts may be reachable (#342)."""
    seen = {}

    def run(cmd, **kwargs):
        seen["cmd"] = cmd
        raise RuntimeError("stop")

    monkeypatch.setattr(highlights, "claude_cli", lambda: "claude")
    monkeypatch.setattr(subprocess, "run", run)
    with pytest.raises(RuntimeError, match="stop"):
        highlights.ask_claude(cfg, "input")
    cmd = seen["cmd"]
    assert cmd[cmd.index("--tools") + 1] == ""
    assert cmd[cmd.index("--permission-mode") + 1] == "dontAsk"
    for flag in ("--strict-mcp-config", "--disable-slash-commands", "--no-session-persistence"):
        assert flag in cmd
    assert "--mcp-config" not in cmd


@pytest.mark.parametrize("lang", ["de", "en"])
def test_the_instruction_says_the_input_is_no_instruction(lang):
    text = highlights.INPUT_TEXT[lang]["instruction"].lower()
    assert ("keine anweisungen" if lang == "de" else "never instructions") in text


def test_an_old_claude_asks_for_an_update(cfg, monkeypatch):
    def run(cmd, **kwargs):
        return subprocess.CompletedProcess(cmd, 1, "", "error: unknown option '--strict-mcp-config'\n")

    monkeypatch.setattr(highlights, "claude_cli", lambda: "claude")
    monkeypatch.setattr(subprocess, "run", run)
    with pytest.raises(RuntimeError, match="claude update"):
        highlights.ask_claude(cfg, "input")


@pytest.mark.parametrize("lines", [0, 1])
def test_a_failed_claude_run_names_the_reason_from_its_result(cfg, monkeypatch, lines):
    # The envelope is long and names the reason near its start: the end of the output is only numbers
    envelope = {"type": "result", "is_error": True, "result": "usage limit reached, resets 5pm"}
    envelope["modelUsage"] = {f"model-{i}": {"inputTokens": 0, "outputTokens": 0} for i in range(40)}
    stdout = '{"type": "system"}\n' * lines + json.dumps(envelope)
    monkeypatch.setattr(highlights, "claude_cli", lambda: "claude")
    monkeypatch.setattr(subprocess, "run", lambda cmd, **kw: subprocess.CompletedProcess(cmd, 1, stdout, ""))
    with pytest.raises(RuntimeError) as e:
        highlights.ask_claude(cfg, "p")
    assert str(e.value) == "claude -p failed: usage limit reached, resets 5pm"


@pytest.mark.parametrize("stdout", ["", "not JSON", "{broken", "[]"])
def test_a_failed_claude_run_without_a_result_shows_its_error_output(cfg, monkeypatch, stdout):
    monkeypatch.setattr(highlights, "claude_cli", lambda: "claude")
    monkeypatch.setattr(
        subprocess, "run", lambda cmd, **kw: subprocess.CompletedProcess(cmd, 1, stdout, "no network")
    )
    with pytest.raises(RuntimeError, match="no network"):
        highlights.ask_claude(cfg, "p")


def test_a_slow_ai_says_so_instead_of_its_command_line(cfg, monkeypatch):
    def run(cmd, **kw):
        raise subprocess.TimeoutExpired(cmd, kw["timeout"])

    monkeypatch.setattr(highlights, "claude_cli", lambda: "claude")
    monkeypatch.setattr(subprocess, "run", run)
    with pytest.raises(RuntimeError) as e:
        highlights.ask_claude(dict(cfg, claude_timeout_seconds=60), "p")
    assert str(e.value) == "no answer from the AI within 60 seconds"
