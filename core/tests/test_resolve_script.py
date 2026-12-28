"""Runs the installed import script against a stand-in for Resolve's API (``resolve_stub.lua``)."""

from pathlib import Path

import pytest
from lupa import lua51

from vod2clips_core import resolve_export

STUB = Path(__file__).parent / "resolve_stub.lua"
# What the free Resolve 21.1 and later take away from scripts (#395)
SANDBOX = "io, package, require, dofile, loadfile, os.remove, os.execute = nil"
# Reported for some builds: the functions are there but fail
BLOCKED = "io.open = function() return nil, 'Permission denied' end"


@pytest.fixture
def script(tmp_paths) -> Path:
    resolve_export.install_script()
    return tmp_paths.resolve_scripts / "VOD2Clips Import.lua"


def _package(tmp_paths, name: str, words: list[dict] | None = None, **fields) -> Path:
    pkg = tmp_paths.output / "2026-12-10_1" / "resolve" / name
    pkg.mkdir(parents=True)
    data = {
        "name": name,
        "fps": 60,
        "video": pkg / "video.mp4",
        "video_duration": 8.0,
        "clip_duration": 8.0,
        "pieces": None,
        "music": None,
        "sfx": [],
        "hook": [{"start": 0.0, "end": 8.0, "text": f"HOOK {name}", "y": 0.6}],
        "style": {"subs": {"font": "Impact", "size": 0.1, "y": 0.4}, "hook": {"font": "Impact"}},
        "subs": [{"start": 1.0, "end": 2.0, "text": "ÄH ]==] JA"}],
    }
    data.update(fields)
    if words:
        data["subs"][0]["words"] = words
        data["style"]["highlight"] = [1.0, 0.5, 0.0]
    (pkg / "clip.lua").write_text("return " + resolve_export._lua(data) + "\n", encoding="utf-8")
    return pkg


def _run(script: Path, sandbox: str = ""):
    lua = lua51.LuaRuntime(encoding="utf-8")
    lua.execute(STUB.read_text(encoding="utf-8"))
    lua.execute(sandbox)
    lua.execute(script.read_text(encoding="utf-8"))
    return lua.globals().CALLS


@pytest.mark.parametrize("sandbox", ["", SANDBOX, BLOCKED])
def test_the_script_imports_the_clips_with_and_without_file_access(tmp_paths, script, sandbox):
    packages = [_package(tmp_paths, "01_a"), _package(tmp_paths, "02_b")]
    resolve_export.write_index(packages[0].parent, "1", packages)
    calls = _run(script, sandbox)
    assert list(calls.timelines.values()) == ["01_a", "02_b"], list(calls.log.values())
    assert list(calls.imported.values()) == [str(p / "video.mp4") for p in packages]
    assert list(calls.texts.values()) == ["ÄH ]==] JA", "HOOK 01_a", "ÄH ]==] JA", "HOOK 02_b"]
    assert calls.template == str(resolve_export.TEMPLATE_BIN.resolve())
    assert calls.asked == 0
    # With file access a prepared clip is imported once, then the script asks again
    assert (tmp_paths.output / "resolve_latest.lua").exists() == bool(sandbox)


@pytest.mark.parametrize("sandbox", ["", SANDBOX])
def test_the_spoken_word_gets_a_keyframe_with_its_colour(tmp_paths, script, sandbox):
    """#40: in frames from the title's start, and only the spoken word is coloured."""
    words = [{"at": 1.0, "first": 0, "last": 1}, {"at": 1.5, "first": 8, "last": 9}]
    pkg = _package(tmp_paths, "01_a", words)
    resolve_export.write_index(pkg.parent, "1", [pkg])
    calls = _run(script, sandbox)
    assert list(calls.texts.values()) == ["ÄH ]==] JA", "HOOK 01_a"], list(calls.log.values())
    keys = dict(calls["keys"][1].items())
    assert sorted(keys) == [0, 30]  # half a second at 60 fps
    colours = [(c[1], c[2], c[3], c.Value) for c in keys[30].Value.Array.values()]
    assert colours == [(2401, 8, 9, 1.0), (2402, 8, 9, 0.5), (2403, 8, 9, 0.0)]


def test_cuts_leave_no_gap_on_the_timeline(tmp_paths, script):
    """Resolve does not count ``endFrame`` itself: one frame less was a black frame at every cut."""
    pkg = _package(tmp_paths, "01_a", pieces=[[0.0, 2.0], [3.0, 5.5], [6.0, 8.0]])
    resolve_export.write_index(pkg.parent, "1", [pkg])
    calls = _run(script)
    video = [i for i in calls["items"].values() if i.trackIndex == 1]
    assert [(i.startFrame, i.endFrame) for i in video] == [(0, 120), (180, 330), (360, 480)]
    ends = [i.recordFrame + i.endFrame - i.startFrame for i in video]
    assert [i.recordFrame for i in video] == [0, *ends[:-1]]


def test_a_failing_highlight_keeps_the_subtitle(tmp_paths, script):
    pkg = _package(tmp_paths, "01_a", [{"at": 1.0, "first": 0, "last": 1}])
    resolve_export.write_index(pkg.parent, "1", [pkg])
    text = script.read_text(encoding="utf-8").replace('"StyledTextCLS")', "nil + 1)")
    script.write_text(text, encoding="utf-8")
    calls = _run(script)
    assert "ÄH ]==] JA" in list(calls.texts.values())
    assert any("Wort nicht hervorgehoben" in line for line in calls.log.values())


def test_without_a_prepared_clip_the_script_asks_or_says_so(script):
    assert _run(script).asked == 1
    calls = _run(script, SANDBOX)
    assert calls.asked == 0 and not list(calls.timelines.values())
    assert "Kein Clip vorbereitet" in calls.log[1]


def test_a_new_run_keeps_the_clips_in_the_script(tmp_paths, script):
    pkg = _package(tmp_paths, "01_a")
    resolve_export.write_index(pkg.parent, "1", [pkg])
    filled = script.read_text(encoding="utf-8")
    resolve_export.install_script()
    assert script.read_text(encoding="utf-8") == filled
    resolve_export.write_index(pkg.parent, "1", [pkg])  # replaced, not added again
    assert script.read_text(encoding="utf-8") == filled


def test_a_missing_script_does_not_stop_the_export(tmp_paths):
    pkg = _package(tmp_paths, "01_a")
    resolve_export.write_index(pkg.parent, "1", [pkg])
    assert (tmp_paths.output / "resolve_latest.lua").exists()


def test_a_script_that_is_not_utf8_does_not_stop_the_export(tmp_paths, script):
    script.write_bytes(b"-- \xe4")  # saved as ANSI by an editor
    pkg = _package(tmp_paths, "01_a")
    resolve_export.write_index(pkg.parent, "1", [pkg])
    assert script.read_bytes() == b"-- \xe4"
