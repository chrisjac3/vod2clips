"""Other AIs than Claude Code for the clip selection (#130, ADR 0010).

- ``codex``: the user's own OpenAI Codex CLI with its own login, like ``claude -p``.
- ``local``: a model on this computer behind an OpenAI-compatible server (Ollama, LM Studio).

The prompt holds chat messages of strangers, so no AI gets tools: it only answers with text. No API
keys, and nothing is sent to another computer by this module itself.
"""

import json
import re
import subprocess
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path
from urllib.parse import urlsplit

from . import paths
from .util import find_tool, log

LOCAL_HOSTS = {"localhost", "127.0.0.1", "::1"}
LOCAL_URL = "http://localhost:11434/v1"  # Ollama; LM Studio uses port 1234

# Everything that would let Codex read files, run commands or use the user's connected accounts.
# An unknown name makes Codex fail, so a renamed switch is noticed instead of ignored.
CODEX_OFF = (
    "shell_tool",
    "unified_exec",
    "view_image",
    "apps",
    "plugins",
    "hooks",
    "multi_agent",
    "browser_use",
    "computer_use",
    "image_generation",
)


def name(cfg: dict) -> str:
    """The chosen provider: ``claude`` (default), ``codex`` or ``local``."""
    return cfg.get("ai", {}).get("provider") or "claude"


def ask(cfg: dict, instruction: str, prompt: str) -> tuple[str, dict, str]:
    """The answer, its usage in the form of Claude Code's envelope, and the model for the log."""
    provider = name(cfg)
    if provider == "codex":
        return ask_codex(cfg, instruction, prompt)
    if provider == "local":
        return ask_local(cfg, instruction, prompt)
    raise ValueError(f"unknown ai.provider: {provider}")


def _usage(total_in: int, cached: int, output: int, started: float, cache_write: int = 0) -> dict:
    return {
        "usage": {
            "input_tokens": max(0, total_in - cached - cache_write),
            "cache_creation_input_tokens": cache_write,
            "cache_read_input_tokens": cached,
            "output_tokens": output,
        },
        "duration_ms": (time.monotonic() - started) * 1000,
    }


def run_cli(cfg: dict, cmd: list[str], prompt: str, cwd: str | Path) -> subprocess.CompletedProcess:
    """Run an AI's program with ``prompt`` as its input; RuntimeError when it takes too long."""
    seconds = cfg.get("claude_timeout_seconds", 900)
    try:
        return subprocess.run(
            cmd,
            input=prompt,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=seconds,
            cwd=cwd,
        )
    except subprocess.TimeoutExpired:
        # Its own text is the whole command line, with the instruction, before the reason
        raise RuntimeError(f"no answer from the AI within {seconds} seconds") from None


def codex_command(cfg: dict, folder: str) -> list[str]:
    model = str(cfg.get("ai", {}).get("codex_model") or "").strip()
    cmd = [find_tool("codex", paths.current().codex), "exec", "--json", "--ephemeral"]
    cmd += ["--ignore-user-config", "--ignore-rules", "--skip-git-repo-check"]
    cmd += ["--sandbox", "read-only", "-C", folder]
    for feature in CODEX_OFF:
        cmd += ["-c", f"features.{feature}=false"]
    cmd += ["-c", "web_search=disabled", "-c", "approval_policy=never"]
    return [*cmd, *(["-m", model] if model else []), "-"]


def ask_codex(cfg: dict, instruction: str, prompt: str) -> tuple[str, dict, str]:
    started = time.monotonic()
    with tempfile.TemporaryDirectory() as folder:
        res = run_cli(cfg, codex_command(cfg, folder), f"{instruction}\n\n{prompt}", folder)
    answer, usage, error = None, {}, ""
    for line in res.stdout.splitlines():
        try:
            event = json.loads(line)
        except ValueError:
            continue
        kind = event.get("type")
        if kind == "item.completed" and event["item"].get("type") == "agent_message":
            answer = event["item"].get("text", "")
        elif kind == "turn.completed":
            usage = event.get("usage") or {}
        elif kind in ("error", "turn.failed"):
            error = str(event.get("message") or (event.get("error") or {}).get("message") or event)
    if res.returncode != 0 or answer is None:
        reason = error or res.stderr.strip()[-1000:] or "no answer"
        if "unexpected argument" in reason or "unknown configuration" in reason:
            reason = f"this Codex version does not fit, please update Codex ({reason.splitlines()[0]})"
        raise RuntimeError(f"codex exec failed: {reason}")
    envelope = _usage(
        int(usage.get("input_tokens") or 0),
        int(usage.get("cached_input_tokens") or 0),
        int(usage.get("output_tokens") or 0),
        started,
        int(usage.get("cache_write_input_tokens") or 0),
    )
    return answer, envelope, f"codex {cfg['ai'].get('codex_model') or ''}".strip()


def local_url(cfg: dict) -> str:
    """The server's base URL; only this computer is allowed."""
    url = str(cfg.get("ai", {}).get("local_url") or LOCAL_URL).strip().rstrip("/")
    parts = urlsplit(url)
    if parts.scheme != "http" or parts.hostname not in LOCAL_HOSTS:
        raise ValueError(f"ai.local_url must be a server on this computer (http://localhost:...): {url}")
    return url


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    """A redirect could lead to another computer."""

    def redirect_request(self, *args):
        return None


def _chat(url: str, body: dict, timeout: float) -> dict:
    request = urllib.request.Request(
        f"{url}/chat/completions",
        data=json.dumps(body).encode(),
        headers={"Content-Type": "application/json"},
    )
    # No proxy: a system proxy would carry the request off this computer.
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), _NoRedirect)
    try:
        with opener.open(request, timeout=timeout) as res:
            return json.load(res)
    except urllib.error.HTTPError as e:
        raise RuntimeError(
            f"the local model answered {e.code}: {e.read()[:500].decode(errors='replace')}"
        ) from e
    except (urllib.error.URLError, TimeoutError) as e:
        raise RuntimeError(f"no local model at {url}: {getattr(e, 'reason', e)}") from e


def parse_list(text: str) -> list:
    """The JSON list in an answer, with or without text around it."""
    text = re.sub(r"<think>.*?</think>", "", text, flags=re.DOTALL)
    a, b = text.find("["), text.rfind("]")
    if a < 0 or b < a:
        raise ValueError(f"No JSON list in the answer: {text[:300]}")
    return json.loads(text[a : b + 1])


def ask_local(cfg: dict, instruction: str, prompt: str) -> tuple[str, dict, str]:
    url = local_url(cfg)
    model = str(cfg["ai"].get("local_model") or "").strip()
    if not model:
        raise ValueError("ai.local_model is not set")
    started = time.monotonic()
    messages = [{"role": "user", "content": f"{prompt}\n\n{instruction}"}]
    total_in = output = 0
    hint = ""
    for attempt in (1, 2):
        body = {"model": model, "messages": messages, "stream": False}
        data = _chat(url, body, cfg.get("claude_timeout_seconds", 900))
        answer = data["choices"][0]["message"].get("content") or ""
        usage = data.get("usage") or {}
        tokens = int(usage.get("prompt_tokens") or 0)
        total_in += tokens
        output += int(usage.get("completion_tokens") or 0)
        # A token is about 3 to 4 characters. Far fewer tokens: the server cut the prompt.
        if attempt == 1 and 0 < tokens < len(prompt) / 8:
            hint = (
                f" The model saw only about {tokens} tokens of the prompt: set its context length "
                "to 32k or more in Ollama or LM Studio."
            )
            log.warning("Local model:%s", hint)
        try:
            parse_list(answer)
            break
        except ValueError as e:
            if attempt == 2:
                raise ValueError(f"{e}{hint}") from e
            log.warning("The local model gave no usable JSON list, asking once more")
            messages += [{"role": "assistant", "content": answer}, {"role": "user", "content": instruction}]
    return answer, _usage(total_in, 0, output, started), f"local {model}"
