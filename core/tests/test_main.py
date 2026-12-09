import json

from vod2clips_core.__main__ import main as cli


def write_config(tmp_path, cfg):
    cfg = dict(
        cfg,
        paths={
            "data": "data",
            "output": "output",
            "logs": "logs",
            "assets": "assets",
            "models": "models",
            "prompt": "prompt.md",
            "resolve_scripts": "resolve-scripts",
        },
    )
    f = tmp_path / "config.json"
    f.write_text(json.dumps(cfg), encoding="utf-8")
    return f


def test_run_dry_run_for_one_vod(tmp_path, cfg):
    config = write_config(tmp_path, cfg)
    assert cli(["run", "--config", str(config), "--vod", "123", "--dry-run"]) == 0
    log = (tmp_path / "logs" / "pipeline.log").read_text(encoding="utf-8")
    assert "Zu verarbeiten: 123" in log
    assert (tmp_path / "resolve-scripts" / "VOD2Clips Import.lua").exists()
    assert not (tmp_path / "data" / "state.json").exists()
