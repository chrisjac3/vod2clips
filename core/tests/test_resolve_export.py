import re
import zipfile

from vod2clips_core import resolve_export


def test_lua_strings_survive_closing_brackets():
    assert resolve_export._lua_str("a]==]b") == "[===[a]==]b]===]"


def test_lua_tables():
    out = resolve_export._lua({"a": [1, 2.5, True, None], "b": "x"})
    assert (
        '["a"] = {' in out and "2.5" in out and "true" in out and "nil" in out and '["b"] = [==[x]==]' in out
    )


def test_subtitle_chunks_are_relative_and_do_not_overlap(cfg):
    words = [{"start": 10.0 + i * 0.3, "end": 10.25 + i * 0.3, "word": f"w{i}"} for i in range(5)]
    chunks = resolve_export._subtitle_chunks(words, {"start": 9.0, "end": 20.0}, cfg)
    assert [c["text"] for c in chunks] == ["W0 W1", "W2 W3", "W4"]
    assert chunks[0]["start"] == 1.0
    assert all(a["end"] <= b["start"] for a, b in zip(chunks, chunks[1:], strict=False))


def test_word_highlight_adds_when_and_where_each_word_stands(cfg, tmp_paths):
    """#40: off by default; the ranges count characters, so umlauts are one."""
    words = [
        {"start": 10.0, "end": 10.2, "word": " äh"},
        {"start": 10.3, "end": 10.6, "word": "Baum"},
        {"start": 11.0, "end": 11.2, "word": "ja"},
    ]
    clip = {"start": 9.5, "end": 20.0}
    assert all("words" not in c for c in resolve_export._subtitle_chunks(words, clip, cfg))
    assert "highlight" not in resolve_export._style(cfg)

    cfg = {**cfg, "resolve_export": {"enabled": True, "word_highlight": True}}
    first, second = resolve_export._subtitle_chunks(words, clip, cfg)
    assert first["text"] == "ÄH BAUM"
    assert [(w["first"], w["last"]) for w in first["words"]] == [(0, 1), (3, 6)]
    assert [round(w["at"], 3) for w in first["words"]] == [0.5, 0.8]
    assert [(w["first"], w["last"]) for w in second["words"]] == [(0, 1)]
    cfg["subtitles"] = {**cfg["subtitles"], "highlight_color": "&H00D84FFF"}
    assert resolve_export._style(cfg)["highlight"] == [1.0, 0.31, 0.847]


def test_install_script_uses_own_name_and_output_root(tmp_paths):
    resolve_export.install_script()
    files = list(tmp_paths.resolve_scripts.iterdir())
    assert [f.name for f in files] == ["VOD2Clips Import.lua"]
    text = files[0].read_text(encoding="utf-8")
    assert str(tmp_paths.output.resolve()) in text and "__OUTPUT_ROOT__" not in text
    # The template bin for projects without own templates (#224)
    assert str(resolve_export.TEMPLATE_BIN.resolve()) in text and "__TEMPLATE_BIN__" not in text


def test_the_template_bin_holds_the_title_and_no_machine_ids():
    """#224: a Resolve export, cleaned of the IDs of the computer it was made on."""
    with zipfile.ZipFile(resolve_export.TEMPLATE_BIN) as z:
        xml = {n: z.read(n).decode("utf-8") for n in z.namelist()}
    project = xml["project.xml"]
    assert "<SysId/>" in project and "<User/>" in project
    names = [bytes.fromhex(h) for text in xml.values() for h in re.findall(r">([0-9a-f]{40,})<", text)]
    assert any(b"VOD2Clips Text" in blob for blob in names)


def test_titles_get_the_look_of_the_rendered_clip(tmp_paths, cfg):
    """#224: font, size and height for the app's own Text+ template, from the subtitle settings."""
    cfg = {**cfg, "subtitles": {**cfg["subtitles"], "font": "NoSuchFont", "size": 140, "y": 1152}}
    style = resolve_export._style(cfg)
    assert style["subs"]["font"] == "Impact"  # a font that is not there falls back like the render
    assert style["subs"]["size"] == round(140 / 1080 * resolve_export.TEXT_PLUS_SCALE, 4)
    assert style["subs"]["y"] == 0.4  # Fusion counts from the bottom
    assert style["hook"]["size"] < style["subs"]["size"]


def test_piece_offsets_are_relative_and_keep_the_endcard():
    pieces = [(100.0, 104.5), (107.0, 112.0)]
    assert resolve_export.piece_offsets(pieces, 12.0) == [[0.0, 4.5], [7.0, 12.0]]
    # The container's rounded length is no endcard
    assert resolve_export.piece_offsets(pieces, 12.1) == [[0.0, 4.5], [7.0, 12.0]]
    assert resolve_export.piece_offsets(pieces, 15.0) == [[0.0, 4.5], [7.0, 12.0], [12.0, 15.0]]


def test_heights_moved_by_hand_go_to_resolve(tmp_paths, cfg):
    """#225: the clip's own hook and subtitle heights, in Fusion coordinates."""
    segs = [{"start": 0.0, "end": 4.0, "layout": "split"}, {"start": 4.0, "end": 8.0, "layout": "blur"}]
    items = resolve_export._hook_items({"hook": "Hi", "hook_y": 480}, segs, cfg)
    assert [i["y"] for i in items] == [0.75, 0.75]
    assert resolve_export._style(cfg, {"subtitle_y": 960})["subs"]["y"] == 0.5


def test_the_hook_keeps_its_times_in_the_package(cfg, tmp_paths):
    """#313: the hook's Text+ title shows only from ``hook_start`` to ``hook_end``."""
    segs = [{"start": 0.0, "end": 10.0, "layout": "blur", "params": {}}]
    items = resolve_export._hook_items({"hook": "Hi", "hook_start": 1, "hook_end": 3}, segs, cfg)
    assert [(i["start"], i["end"]) for i in items] == [(1.0, 3.0)]


def test_a_hook_that_is_switched_off_is_not_in_the_package(cfg, tmp_paths, tmp_path, monkeypatch):
    """#432: as in the rendered clip and the Premiere timeline."""
    monkeypatch.setattr(resolve_export.render, "render_clip", lambda *_, **__: None)
    monkeypatch.setattr(resolve_export, "_probe", lambda _: (60, 10.0))
    clip = {"start": 0.0, "end": 10.0, "overlay": "MY HOOK"}
    segs = [{"start": 0.0, "end": 10.0, "layout": "blur", "params": {}}]
    for on in (True, False):
        own = {**cfg, "title_overlay": {**cfg.get("title_overlay", {}), "enabled": on}}
        pkg = resolve_export.export_clip(tmp_path / "v.mp4", clip, [], segs, tmp_path / "pkg", tmp_path, own)
        assert ("MY HOOK" in (pkg / "clip.lua").read_text(encoding="utf-8")) is on


def test_an_effect_ends_with_the_clip(cfg, tmp_paths, tmp_path, monkeypatch):
    """As in the finished video; a longer one made the timeline longer than the clip."""
    monkeypatch.setattr(resolve_export.render, "render_clip", lambda *_, **__: None)
    monkeypatch.setattr(resolve_export, "_probe", lambda _: (30, 12.0))
    monkeypatch.setattr(resolve_export, "run", lambda *_, **__: None)
    monkeypatch.setattr(resolve_export, "ffmpeg", lambda: "ffmpeg")
    monkeypatch.setattr(resolve_export, "_audio_duration", lambda _: 4.0)
    seen = []
    monkeypatch.setattr(resolve_export.premiere_export, "write", lambda _, data, *__: seen.append(data))
    fx = [{"path": "boom.wav", "file": "boom.wav", "at": at} for at in (1.0, 7.0, 11.0, 12.5)]
    clip = {"start": 100.0, "end": 110.0, "overlay": "", "sfx_paths": fx}
    segs = [{"start": 0.0, "end": 10.0, "layout": "blur", "params": {}}]
    # Without cuts the two seconds after the clip's end are the endcard; 9 s are left with cuts
    for pieces in (None, [(100.0, 104.0), (107.0, 110.0)]):
        resolve_export.export_clip(
            tmp_path / "v.mp4", clip, [], segs, tmp_path / "pkg", tmp_path, cfg, pieces=pieces
        )
    lengths = [[(x["at"], x["duration"]) for x in data["sfx"]] for data in seen]
    assert lengths == [[(1.0, 4.0), (7.0, 4.0), (11.0, 1.0)], [(1.0, 4.0), (7.0, 2.0)]]
