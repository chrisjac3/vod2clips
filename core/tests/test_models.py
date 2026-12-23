import json

import pytest
from faster_whisper import utils

from vod2clips_core import __main__, models, transcribe

CFG = {"whisper_model": "large-v3-turbo", "whisper_model_cpu": "small", "whisper_device": "auto"}


@pytest.mark.parametrize(
    ("cuda", "changes", "names"),
    [
        (True, {}, ["large-v3-turbo"]),
        (False, {}, ["small"]),
        (True, {"whisper_device": "cpu"}, ["small"]),
        (False, {"whisper_device": "cuda"}, ["large-v3-turbo"]),
        (False, {"transcribe": {"second_pass": True}}, ["small", "large-v3-turbo"]),
        (False, {"transcribe": {"second_pass": True}, "whisper_model": "small"}, ["small"]),
    ],
)
def test_needed_follows_the_device(monkeypatch, cuda, changes, names):
    monkeypatch.setattr(transcribe, "cuda_available", lambda: cuda)
    assert models.needed({**CFG, **changes}) == names


def test_only_a_missing_model_is_downloaded_with_progress(monkeypatch, tmp_path, capsys):
    monkeypatch.setattr(transcribe, "cuda_available", lambda: False)
    monkeypatch.setattr(utils, "disabled_tqdm", utils.disabled_tqdm)  # put back afterwards
    calls = []

    def download_model(name, local_files_only=False):
        calls.append((name, local_files_only))
        if local_files_only:
            return str(tmp_path)  # a folder without model.bin: stopped half way
        files = utils.disabled_tqdm(total=5, desc="Fetching 5 files")
        size = utils.disabled_tqdm(total=0, initial=0, unit="B", desc="Downloading bytes")
        disk = utils.disabled_tqdm(total=100_001_000, unit="B", desc="Reconstructing")
        disk.update(90_000_000)
        size.total = 1000
        size.update(1000)  # only a small file so far
        files.update(1)
        size.total = 100_001_000
        for _ in range(4):
            size.update(25_000_000)
        size.refresh()
        size.close()
        return str(tmp_path)

    monkeypatch.setattr(utils, "download_model", download_model)
    models.fetch(CFG)
    assert calls == [("small", True), ("small", False)]
    lines = [json.loads(line) for line in capsys.readouterr().out.splitlines()]
    assert [e["pct"] for e in lines] == [25, 50, 75, 100]
    assert {e["model"] for e in lines} == {"small"}

    calls.clear()
    (tmp_path / "model.bin").write_bytes(b"x")
    models.fetch(CFG)
    models.fetch({**CFG, "whisper_model_cpu": str(tmp_path)})  # a model folder of the user's own
    assert calls == [("small", True)]


def test_the_command_reports_a_failed_download(monkeypatch, capsys):
    def fail(cfg):
        raise OSError(f"no network for {cfg['file']}")

    monkeypatch.setattr("vod2clips_core.util.load_config", lambda file: {"file": file.name})
    monkeypatch.setattr(models, "fetch", fail)
    assert __main__.main(["fetch-model", "--config", "c.json"]) == 2
    assert "no network for c.json" in capsys.readouterr().err
    monkeypatch.setattr(models, "fetch", lambda cfg: None)
    assert __main__.main(["fetch-model", "--config", "c.json"]) == 0
