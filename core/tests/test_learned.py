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


def test_reasons_and_changed_times_are_named():
    all_ = decisions(9, 3)
    all_[0]["moved"] = [-4.0, 0.4]
    all_[1]["moved"] = [2.0, -6.2]
    all_[-1]["reason"] = "no_context"
    all_[-2]["reason"] = "from a newer version"
    lines = learned.prompt_lines({"learned": all_}, "en")
    assert '- "K0" / overlay "H", 30 s, the user moved the start by -4 s' in lines
    assert '- "K1" / overlay "H", 30 s, the user moved the start by +2 s and the end by -6 s' in lines
    assert lines[-1].endswith("60 s, reason: not clear without knowing what came before")
    assert lines[-2].endswith("60 s")
    assert sum(line == learned.PROMPT_TEXT["en"]["times"] for line in lines) == 1
    assert learned.PROMPT_TEXT["de"]["reasons"].keys() == learned.PROMPT_TEXT["en"]["reasons"].keys()
