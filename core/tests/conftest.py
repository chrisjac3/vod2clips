import json
from pathlib import Path

import pytest

from vod2clips_core import fonts, paths, platform, proxy

FIXTURES = Path(__file__).parent / "fixtures"
REPO = Path(__file__).resolve().parents[2]
LOCAL_FIXTURES = REPO / ".local-fixtures"


@pytest.fixture(autouse=True)
def proxies(monkeypatch) -> list:
    """Editor proxies the pipeline asked for (#299), as (clip number, video or None); none is made."""
    made: list = []
    monkeypatch.setattr(proxy, "make", lambda vod_id, d, i, c, video, cfg: made.append((i, video)))
    return made


@pytest.fixture
def cfg() -> dict:
    """Pipeline settings with the keys and defaults of the original config.json."""
    return json.loads((FIXTURES / "pipeline_config.json").read_text(encoding="utf-8"))


@pytest.fixture
def tmp_paths(tmp_path: Path) -> paths.Paths:
    """Activate a complete set of paths inside a temp folder."""
    assets = tmp_path / "assets"
    for sub in ("music", "sfx", "fonts", "overlay"):
        (assets / sub).mkdir(parents=True)
    prompt = tmp_path / "prompt.md"
    prompt.write_text(
        "Kanal {channel}: {clips} bis {clips_max} Clips, {min}-{max} s, max {max_sfx} Effekte.\n",
        encoding="utf-8",
    )
    p = paths.Paths.from_dict(
        {
            "data": "data",
            "output": "output",
            "logs": "logs",
            "assets": "assets",
            "models": "models",
            "prompt": "prompt.md",
            "resolve_scripts": "resolve-scripts",
        },
        tmp_path,
    )
    paths.use(p)
    return p


@pytest.fixture(autouse=True)
def no_real_resolve_folder(request, monkeypatch):
    """Tests never write into the Resolve folder of the machine they run on (#240).

    ``test_platform.py`` tests the lookup itself and fakes the folders on its own.
    """
    if request.node.path.name != "test_platform.py":
        monkeypatch.setattr(platform, "resolve_scripts_dir", lambda: None)


@pytest.fixture(autouse=True)
def no_installed_fonts(monkeypatch):
    """Tests do not depend on the fonts of the machine they run on (#162)."""
    monkeypatch.setattr(platform, "font_dirs", lambda: [])
    fonts.installed.cache_clear()
    yield
    fonts.installed.cache_clear()
