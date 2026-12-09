import subprocess
import sys

import pytest

import vod2clips_core
from vod2clips_core.__main__ import main


def test_version_is_set():
    assert vod2clips_core.__version__ != "0.0.0"


def test_version_flag(capsys):
    with pytest.raises(SystemExit) as exc:
        main(["--version"])
    assert exc.value.code == 0
    assert vod2clips_core.__version__ in capsys.readouterr().out


def test_module_runs_as_subprocess():
    res = subprocess.run(
        [sys.executable, "-m", "vod2clips_core", "--version"], capture_output=True, text=True
    )
    assert res.returncode == 0
    assert "vod2clips-core" in res.stdout
