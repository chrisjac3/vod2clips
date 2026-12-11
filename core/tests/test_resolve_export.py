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


def test_install_script_uses_own_name_and_output_root(tmp_paths):
    resolve_export.install_script()
    files = list(tmp_paths.resolve_scripts.iterdir())
    assert [f.name for f in files] == ["VOD2Clips Import.lua"]
    text = files[0].read_text(encoding="utf-8")
    assert str(tmp_paths.output.resolve()) in text and "__OUTPUT_ROOT__" not in text


def test_piece_offsets_are_relative_and_keep_the_endcard():
    pieces = [(100.0, 104.5), (107.0, 112.0)]
    assert resolve_export.piece_offsets(pieces, 12.0) == [[0.0, 4.5], [7.0, 12.0]]
    assert resolve_export.piece_offsets(pieces, 15.0) == [[0.0, 4.5], [7.0, 12.0], [12.0, 15.0]]
