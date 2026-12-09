from pathlib import Path

import pytest

from vod2clips_core import paths
from vod2clips_core.util import load_config

REQUIRED = {"data": "d", "output": "o", "logs": "l", "assets": "a", "models": "m", "prompt": "p.md"}


def test_relative_paths_resolve_against_base(tmp_path):
    p = paths.Paths.from_dict(REQUIRED, tmp_path)
    assert p.data == tmp_path / "d"
    assert p.music == tmp_path / "a" / "music"
    assert p.sfx == tmp_path / "a" / "sfx"
    assert p.fonts == tmp_path / "a" / "fonts"
    assert p.ffmpeg is None and p.resolve_scripts is None


def test_absolute_paths_and_overrides(tmp_path):
    music = tmp_path / "elsewhere" / "musik"
    p = paths.Paths.from_dict({**REQUIRED, "music": str(music), "claude": "C:/x/claude.exe"}, Path("/base"))
    assert p.music == music
    assert p.claude == "C:/x/claude.exe"


def test_missing_required_key(tmp_path):
    with pytest.raises(KeyError, match="paths.models"):
        paths.Paths.from_dict({k: v for k, v in REQUIRED.items() if k != "models"}, tmp_path)


def test_prompt_is_optional(tmp_path):
    p = paths.Paths.from_dict({k: v for k, v in REQUIRED.items() if k != "prompt"}, tmp_path)
    assert p.prompt is None


def test_ffprobe_defaults_to_sibling_of_ffmpeg(tmp_path):
    (tmp_path / "ffmpeg.exe").write_bytes(b"")
    (tmp_path / "ffprobe.exe").write_bytes(b"")
    p = paths.Paths.from_dict({**REQUIRED, "ffmpeg": str(tmp_path / "ffmpeg.exe")}, tmp_path)
    assert p.ffprobe == str(tmp_path / "ffprobe.exe")


def test_asset_resolves_relative_config_values(tmp_path):
    p = paths.Paths.from_dict(REQUIRED, tmp_path)
    assert p.asset("overlay/x.png") == tmp_path / "a" / "overlay" / "x.png"
    assert p.asset(tmp_path / "abs.png") == tmp_path / "abs.png"


def test_load_config_activates_paths_and_strips_them(tmp_path):
    cfg_file = tmp_path / "config.json"
    cfg_file.write_text(
        '{"channel": "x", "paths": ' + str(REQUIRED).replace("'", '"') + "}", encoding="utf-8"
    )
    cfg = load_config(cfg_file)
    assert cfg == {"channel": "x"}
    assert paths.current().data == tmp_path / "d"
