from vod2clips_core import learned


def decisions(n_kept: int, n_dropped: int) -> list[dict]:
    kept = [{"title": f"K{i}", "hook": "H", "seconds": 30.0, "kept": True} for i in range(n_kept)]
    dropped = [{"title": f"D{i}", "hook": "H", "seconds": 60.0, "kept": False} for i in range(n_dropped)]
    return kept + dropped


def test_no_section_below_the_minimum_or_when_switched_off():
    assert learned.prompt_lines({"learned": decisions(5, 4)}, "en") == []
    off = {"learned": decisions(10, 10), "prompt": {"learn_from_review": False}}
    assert learned.prompt_lines(off, "en") == []
    assert learned.prompt_lines({}, "de") == []


def test_the_newest_of_each_kind_with_their_average_length():
    lines = learned.prompt_lines({"learned": decisions(14, 3)}, "en")
    assert lines[0].startswith("\n## Earlier decisions")
    assert "Kept (on average 30 s):" in lines
    assert "Discarded (on average 60 s):" in lines
    kept = [line for line in lines if line.startswith('- "K')]
    assert len(kept) == learned.PER_KIND and kept[-1] == '- "K13" / overlay "H", 30 s'
    assert '- "K3" / overlay "H", 30 s' not in lines  # older ones are left out


def test_german_text():
    lines = learned.prompt_lines({"learned": decisions(10, 0)}, "de")
    assert lines[1] == "Behalten (im Schnitt 30 s):"
    assert not any(line.startswith("Verworfen") for line in lines)
