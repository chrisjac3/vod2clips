import shutil
import struct

import pytest

from vod2clips_core import fonts, platform, render


def font_with_names(names: list[tuple[int, int, bytes]]) -> bytes:
    """A font file with only a ``name`` table holding (platform, name id, bytes) records."""
    table = struct.pack(">HHH", 0, len(names), 6 + 12 * len(names))
    offset, strings = 0, b""
    for platform_id, name_id, raw in names:
        table += struct.pack(">HHHHHH", platform_id, 1, 0x409, name_id, len(raw), offset)
        offset += len(raw)
        strings += raw
    table += strings
    head = struct.pack(">IHHHH", 0x10000, 1, 0, 0, 0)
    return head + struct.pack(">4sIII", b"name", 0, 12 + 16, len(table)) + table


def utf16(text: str) -> bytes:
    return text.encode("utf-16-be")


def write(path, data: bytes):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)
    return path


def test_the_family_comes_from_the_name_table(tmp_path):
    f = write(
        tmp_path / "a.ttf",
        font_with_names([(1, 1, b"Mac Name"), (3, 4, utf16("Anton Regular")), (3, 1, utf16("Anton"))]),
    )
    assert fonts.family(f) == "Anton"
    assert fonts.family(write(tmp_path / "m.ttf", font_with_names([(1, 1, b"Impact")]))) == "Impact"
    assert fonts.family(write(tmp_path / "f.ttf", font_with_names([(3, 4, utf16("Full"))]))) is None
    assert fonts.family(write(tmp_path / "x.ttf", b"no font")) is None
    assert fonts.family(tmp_path / "missing.ttf") is None


@pytest.fixture
def system(tmp_path, tmp_paths, monkeypatch):
    """An installed-fonts folder like Windows' with Arial in two styles and a font in a subfolder."""
    sys_dir = tmp_path / "SystemFonts"
    write(sys_dir / "arial.ttf", font_with_names([(3, 1, utf16("Arial"))]))
    write(sys_dir / "arialbd.ttf", font_with_names([(3, 1, utf16("Arial"))]))
    write(sys_dir / "Supplemental" / "Comic.ttf", font_with_names([(3, 1, utf16("Comic Sans MS"))]))
    write(sys_dir / "a" / "b" / "Deep.ttf", font_with_names([(3, 1, utf16("Deep"))]))
    monkeypatch.setattr(platform, "font_dirs", lambda: [sys_dir, tmp_path / "missing"])
    monkeypatch.setattr(platform, "font_depth", lambda: 1)
    fonts.installed.cache_clear()
    return sys_dir


def test_installed_fonts_are_found_by_family(system, tmp_paths):
    assert fonts.find("Arial") == system / "arial.ttf", "the shortest file of the family"
    assert fonts.find("comic sans ms") == system / "Supplemental" / "Comic.ttf"
    assert fonts.find("Deep") is None, "only one level of subfolders"
    assert fonts.find("Missing") is None and fonts.find("") is None
    # An asset font wins, by file name as before #162 or by family
    own = write(tmp_paths.fonts / "MyArial.ttf", font_with_names([(3, 1, utf16("Arial"))]))
    assert fonts.find("Arial") == own
    anton = write(tmp_paths.fonts / "x1.otf", font_with_names([(3, 1, utf16("Anton"))]))
    assert fonts.find("Anton") == anton


def test_fonts_two_folders_deep_are_found_on_linux(system, tmp_paths, monkeypatch):
    monkeypatch.setattr(platform, "font_depth", lambda: 2)
    assert fonts.find("Deep") == system / "a" / "b" / "Deep.ttf"


def test_an_installed_subtitle_font_is_used_and_copied_for_libass(system, tmp_path, cfg):
    assert render._font("comic sans ms") == "Comic Sans MS", "the family as the file names it"
    assert render._font("Nope") == "Impact"
    cfg = {**cfg, "subtitles": {**cfg["subtitles"], "font": "Comic Sans MS"}}
    fdir = tmp_path / "work" / "fonts"
    render.copy_fonts(fdir, cfg)
    assert sorted(p.name for p in fdir.iterdir()) == ["Comic.ttf"]


def test_the_hook_uses_the_chosen_font_then_the_first_asset_font(system, tmp_paths, monkeypatch):
    monkeypatch.setattr(platform, "fallback_font", lambda: None)
    assert render.title_font_file({}) is None
    assert render.title_font_file({"font": "Arial"}) == system / "arial.ttf"
    first = write(tmp_paths.fonts / "A.ttf", font_with_names([(3, 1, utf16("Aaa"))]))
    assert render.title_font_file({}) == first
    assert render.title_font_file({"font": "Unknown"}) == first


def test_a_real_installed_font_is_found_and_copied(tmp_path, tmp_paths, cfg, monkeypatch):
    real = platform.fallback_font()
    if real is None:
        pytest.skip("no Impact on this system")
    sys_dir = tmp_path / "Fonts"
    sys_dir.mkdir()
    shutil.copyfile(real, sys_dir / "zz-renamed.ttf")  # copy2 fails on macOS system file flags
    monkeypatch.setattr(platform, "font_dirs", lambda: [sys_dir])
    fonts.installed.cache_clear()
    assert fonts.family(sys_dir / "zz-renamed.ttf") == "Impact"
    assert fonts.find("Impact") == sys_dir / "zz-renamed.ttf"
    # The real file, not a copy: system fonts may carry flags that cannot be copied
    monkeypatch.setattr(platform, "font_dirs", lambda: [real.parent])
    fonts.installed.cache_clear()
    render.copy_fonts(tmp_path / "work", {**cfg, "subtitles": {**cfg["subtitles"], "font": "Impact"}})
    assert (tmp_path / "work" / real.name).stat().st_size == real.stat().st_size
