import subprocess
import sys

import pytest

from vod2clips_core import platform


def test_lock_is_exclusive_until_released(tmp_path):
    lock = tmp_path / "vod" / "run.lock"
    first = platform.try_lock(lock)
    assert first is not None
    assert platform.try_lock(lock) is None
    first.close()
    again = platform.try_lock(lock)
    assert again is not None
    again.close()


@pytest.mark.parametrize(
    ("system", "parts"),
    [
        ("win32", ("Blackmagic Design", "DaVinci Resolve", "Support", "Fusion", "Scripts", "Utility")),
        ("darwin", ("Blackmagic Design", "DaVinci Resolve", "Fusion", "Scripts", "Utility")),
        ("linux", ("DaVinciResolve", "Fusion", "Scripts", "Utility")),
    ],
)
def test_resolve_scripts_folder_only_when_resolve_is_installed(tmp_path, monkeypatch, system, parts):
    monkeypatch.setattr(sys, "platform", system)
    monkeypatch.setenv("APPDATA", str(tmp_path / "Roaming"))
    monkeypatch.setattr(platform.Path, "home", lambda: tmp_path / "home")
    assert platform.resolve_scripts_dir() is None
    base = {
        "win32": tmp_path / "Roaming",
        "darwin": tmp_path / "home/Library/Application Support",
        "linux": tmp_path / "home/.local/share",
    }[system]
    installed = parts[: parts.index("Fusion")]
    base.joinpath(*installed).mkdir(parents=True)
    assert platform.resolve_scripts_dir() == base.joinpath(*parts)


def test_keep_awake_on_linux_needs_systemd(monkeypatch):
    started = []
    monkeypatch.setattr(sys, "platform", "linux")
    monkeypatch.setattr(platform, "_awake", None)
    monkeypatch.setattr(platform.subprocess, "Popen", lambda cmd, **_: started.append(cmd))
    monkeypatch.setattr(platform.shutil, "which", lambda _: None)
    platform.keep_awake()
    assert started == []
    monkeypatch.setattr(platform.shutil, "which", lambda name: f"/usr/bin/{name}")
    platform.keep_awake()
    assert started[0][0] == "/usr/bin/systemd-inhibit"
    assert f"--pid={platform.os.getpid()}" in started[0]


@pytest.mark.skipif(sys.platform != "darwin", reason="caffeinate is macOS only")
def test_keep_awake_starts_caffeinate_once_on_macos():
    platform.keep_awake()
    first = platform._awake
    assert first is not None and first.poll() is None
    platform.keep_awake()
    assert platform._awake is first
    out = subprocess.run(
        ["/usr/bin/pgrep", "-f", f"caffeinate -i -w {platform.os.getpid()}"], capture_output=True
    )
    assert out.returncode == 0


@pytest.mark.parametrize(
    ("system", "expected"),
    [
        ("win32", "C:/Windows/Fonts/impact.ttf"),
        ("darwin", "/System/Library/Fonts/Supplemental/Impact.ttf"),
        ("linux", None),
    ],
)
def test_fallback_font_is_the_systems_impact(monkeypatch, system, expected):
    monkeypatch.setattr(sys, "platform", system)
    monkeypatch.setattr(platform.Path, "is_file", lambda self: True)
    font = platform.fallback_font()
    assert (font.as_posix() if font else None) == expected
