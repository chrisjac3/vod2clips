import json
import subprocess
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer

import pytest

from vod2clips_core import highlights, paths, providers

ANSWER = '[{"start": "0:00:10", "end": "0:00:40", "title": "t"}]'


def test_claude_stays_the_default(cfg, monkeypatch):
    monkeypatch.setattr(highlights, "ask_claude", lambda cfg, text, vod="": [text, vod])
    assert highlights.ask(cfg, "prompt", "123") == ["prompt", "123"]


def test_an_unknown_provider_is_refused(cfg):
    with pytest.raises(ValueError, match="unknown ai.provider"):
        highlights.ask(dict(cfg, ai={"provider": "other"}), "prompt")


@pytest.mark.parametrize("text", [ANSWER, f"Hier:\n```json\n{ANSWER}\n```", f"<think>[1]?</think>{ANSWER}"])
def test_the_list_is_found_in_the_answer(text):
    assert providers.parse_list(text)[0]["title"] == "t"


# --- Codex ---


@pytest.fixture
def codex(tmp_paths, tmp_path, monkeypatch):
    """Codex with a fixed output; the recorded calls."""
    exe = tmp_path / "codex"
    exe.write_bytes(b"")
    paths.use(paths.Paths(**{**tmp_paths.__dict__, "codex": str(exe)}))
    state = {"calls": [], "stdout": "", "stderr": "", "code": 0}

    def run(cmd, **kw):
        state["calls"].append((cmd, kw))
        return subprocess.CompletedProcess(cmd, state["code"], state["stdout"], state["stderr"])

    monkeypatch.setattr(subprocess, "run", run)
    return state


# Recorded from codex-cli 0.177.3 (with other numbers)
CODEX_EVENTS = [
    {"type": "thread.started", "thread_id": "x"},
    {"type": "turn.started"},
    {"type": "item.completed", "item": {"id": "item_0", "type": "agent_message", "text": ANSWER}},
    {
        "type": "turn.completed",
        "usage": {
            "input_tokens": 1000,
            "cached_input_tokens": 400,
            "cache_write_input_tokens": 100,
            "output_tokens": 70,
            "reasoning_output_tokens": 20,
        },
    },
]


def test_codex_answers_without_tools(cfg, codex, tmp_paths):
    codex["stdout"] = "\n".join(map(json.dumps, CODEX_EVENTS))
    clips = highlights.ask(dict(cfg, ai={"provider": "codex", "codex_model": "gpt-x"}), "PROMPT", "123")
    assert clips[0]["title"] == "t"
    cmd, kw = codex["calls"][0]
    text = " ".join(cmd)
    for part in ("--sandbox read-only", "--ephemeral", "--ignore-user-config", "-m gpt-x"):
        assert part in text
    # The prompt holds messages of strangers: Codex must not read files or run commands
    for switch in ("features.shell_tool=false", "features.apps=false", "approval_policy=never"):
        assert switch in cmd
    assert cmd[-1] == "-" and "PROMPT" in kw["input"] and "PROMPT" not in text
    assert kw["cwd"] != str(tmp_paths.data)
    row = (tmp_paths.logs / "claude_usage.csv").read_text(encoding="utf-8").splitlines()[1].split(";")
    assert row[1:8] == ["123", "codex gpt-x", "500", "100", "400", "70", "0.0"]


def test_codex_errors_name_the_reason(cfg, codex):
    ask = dict(cfg, ai={"provider": "codex"})
    codex.update(code=1, stdout=json.dumps({"type": "turn.failed", "error": {"message": "usage limit"}}))
    with pytest.raises(RuntimeError, match="usage limit"):
        highlights.ask(ask, "p")
    codex.update(code=2, stdout="", stderr="error: unexpected argument '--ephemeral' found")
    with pytest.raises(RuntimeError, match="please update Codex"):
        highlights.ask(ask, "p")


# --- Local model ---


@pytest.fixture
def server():
    """An OpenAI-compatible server that gives the queued answers."""
    state = {"answers": [], "requests": [], "tokens": 5000}

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_POST(self):
            body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            state["requests"].append((self.path, body))
            answer = state["answers"].pop(0)
            if isinstance(answer, int):
                self.send_response(answer)
                self.send_header("Location", "http://example.invalid/")
                self.end_headers()
                return
            data = {
                "choices": [{"message": {"role": "assistant", "content": answer}}],
                "usage": {"prompt_tokens": state["tokens"], "completion_tokens": 9},
            }
            self.send_response(200)
            self.end_headers()
            self.wfile.write(json.dumps(data).encode())

    httpd = HTTPServer(("127.0.0.1", 0), Handler)
    thread = threading.Thread(target=httpd.serve_forever, daemon=True)
    thread.start()
    state["url"] = f"http://127.0.0.1:{httpd.server_port}/v1/"
    yield state
    httpd.shutdown()
    httpd.server_close()


def local(cfg, server):
    return dict(cfg, ai={"provider": "local", "local_url": server["url"], "local_model": "m"})


def test_local_model_gets_a_second_chance_for_json(cfg, server, tmp_paths, monkeypatch):
    monkeypatch.setenv("http_proxy", "http://127.0.0.1:1")  # must not be used
    monkeypatch.delenv("no_proxy", raising=False)
    server["answers"] = ["Gerne! Hier sind die Clips.", ANSWER]
    assert highlights.ask(local(cfg, server), "PROMPT", "123")[0]["title"] == "t"
    (path, first), (_, second) = server["requests"]
    assert path == "/v1/chat/completions" and first["model"] == "m" and first["stream"] is False
    assert first["messages"][0]["content"].startswith("PROMPT")
    assert [m["role"] for m in second["messages"]] == ["user", "assistant", "user"]
    row = (tmp_paths.logs / "claude_usage.csv").read_text(encoding="utf-8").splitlines()[1].split(";")
    assert (row[2], row[3], row[6]) == ("local m", "10000", "18")


def test_a_cut_prompt_is_explained(cfg, server, tmp_paths):
    server.update(answers=["no", "no"], tokens=4096)
    with pytest.raises(ValueError, match="context length"):
        highlights.ask(local(cfg, server), "x" * 100_000)


def test_local_errors(cfg, server, tmp_paths):
    server["answers"] = [404]
    with pytest.raises(RuntimeError, match="answered 404"):
        highlights.ask(local(cfg, server), "p")
    server["answers"] = [302]
    with pytest.raises(RuntimeError, match="answered 302"):
        highlights.ask(local(cfg, server), "p")
    with pytest.raises(RuntimeError, match="no local model at"):
        highlights.ask(
            dict(cfg, ai={"provider": "local", "local_url": "http://localhost:1", "local_model": "m"}), "p"
        )
    with pytest.raises(ValueError, match="local_model"):
        highlights.ask(dict(cfg, ai={"provider": "local"}), "p")


@pytest.mark.parametrize(
    "url",
    [
        "http://example.com/v1",
        "http://192.168.0.5:1234",
        "https://localhost",
        "http://localhost@evil.test/v1",
    ],
)
def test_only_this_computer_is_asked(url):
    with pytest.raises(ValueError, match="this computer"):
        providers.local_url({"ai": {"local_url": url}})
