import io
import json
from pathlib import Path

import jsonschema
import pytest

from vod2clips_core import events

PROTOCOL = Path(__file__).resolve().parents[2] / "protocol" / "v1"
SCHEMA = json.loads((PROTOCOL / "events.schema.json").read_text(encoding="utf-8"))
VALIDATOR = jsonschema.Draft202012Validator(
    SCHEMA, format_checker=jsonschema.Draft202012Validator.FORMAT_CHECKER
)


def lines(name):
    return [
        json.loads(x) for x in (PROTOCOL / "examples" / name).read_text(encoding="utf-8").splitlines() if x
    ]


def test_schema_is_valid():
    jsonschema.Draft202012Validator.check_schema(SCHEMA)


@pytest.mark.parametrize("event", lines("valid.ndjson"), ids=lambda e: e.get("type"))
def test_valid_examples(event):
    VALIDATOR.validate(event)


@pytest.mark.parametrize("event", lines("invalid.ndjson"), ids=lambda e: e.get("msg", e.get("type")))
def test_invalid_examples(event):
    assert not VALIDATOR.is_valid(event)


def test_examples_cover_every_type():
    assert {e["type"] for e in lines("valid.ndjson")} == set(SCHEMA["properties"]["type"]["enum"])


class FakeClock:
    def __init__(self):
        self.t = 0.0

    def __call__(self):
        return self.t


def emit_all(em: events.Emitter):
    em.hello(cuda=False)
    em.stage("list", "start")
    em.vod = "1234567890"
    em.stage("download", "start")
    em.progress("download", 12.345, eta_s=-3, speed=18.2, unit="MB/s")
    em.progress("transcribe", 0)
    em.log("warning", 'Umlaute äöü und "Quotes"\nzweite Zeile')
    em.usage(model="sonnet", input=1, cache_write=2, cache_read=3, output=4, cost_usd=0.5, duration_s=1.5)
    em.clip_done(index=1, title="t", hook="H", caption="c", start=1.0, end=20.5, files=[Path("C:/x/01.mp4")])
    em.selection_ready(clips=2)
    em.vod_done(clips=1, out_dir="C:/x")
    em.error("claude_timeout", "late", retryable=True)
    em.stage("download", "end")
    em.vod = None
    em.done(0, "1 VOD, 1 clip")


def test_every_emitted_event_matches_the_schema():
    out = io.StringIO()
    emit_all(events.Emitter(out))
    raw = out.getvalue().splitlines()
    assert len(raw) == 13
    parsed = [json.loads(line) for line in raw]  # one object per line, newlines in msg escaped
    for event in parsed:
        VALIDATOR.validate(event)
    assert {e["type"] for e in parsed} == set(SCHEMA["properties"]["type"]["enum"])
    assert "vod" not in parsed[0] and parsed[2]["vod"] == "1234567890" and "vod" not in parsed[-1]
    assert parsed[0]["protocol_version"].split(".")[0] == str(parsed[0]["v"])
    assert parsed[3]["eta_s"] == 0 and parsed[3]["pct"] == 12.35


def test_progress_is_throttled_per_stage():
    out, clock = io.StringIO(), FakeClock()
    em = events.Emitter(out, clock=clock)
    em.progress("render", 10)
    em.progress("render", 11)  # too soon
    em.progress("download", 50)  # other stage
    clock.t = 0.1
    em.progress("render", 100)  # completion always passes
    clock.t = 0.2
    em.progress("render", 12)
    clock.t = 0.5
    em.progress("render", 13)
    pcts = [(e["stage"], e["pct"]) for e in map(json.loads, out.getvalue().splitlines())]
    assert pcts == [("render", 10), ("download", 50), ("render", 100), ("render", 13)]


def test_disabled_emitter_writes_nothing(capsys):
    emit_all(events.Emitter(enabled=False))
    assert capsys.readouterr().out == ""
    assert events.current().enabled is False
