import shutil
import subprocess

import pytest

from vod2clips_core import assets

pytestmark = pytest.mark.skipif(shutil.which("ffmpeg") is None, reason="ffmpeg not on PATH")


def _sine(file, seconds):
    cmd = ["ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "sine=d=1", "-t", str(seconds), str(file)]
    subprocess.run(cmd, check=True)
    return file


def test_playable_accepts_audio(tmp_paths):
    assert assets.playable(_sine(tmp_paths.music / "Täst [1].wav", 1))


def test_playable_rejects_damaged_empty_and_missing_files(tmp_paths, caplog):
    page = tmp_paths.music / "page.mp3"
    page.write_text("<html>not an mp3</html>", encoding="utf-8")
    assert not assets.playable(page)
    assert "page.mp3" in caplog.text
    assert not assets.playable(_sine(tmp_paths.music / "silent.wav", 0))
    assert not assets.playable(tmp_paths.music / "gone.mp3")


def test_a_replaced_file_is_checked_again(tmp_paths):
    file = tmp_paths.music / "track.wav"
    file.write_bytes(b"broken")
    assert not assets.playable(file)
    assert assets.playable(_sine(file, 1))
