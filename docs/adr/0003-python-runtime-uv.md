# 0003 Python runtime installed by uv on first start

- Status: Accepted
- Date: 2026-12-09

## Context
The installer must stay below 15 MB, so Python, faster-whisper, OpenCV and the CUDA libraries cannot ship inside it. Users should not need a system Python.

## Decision
- The app downloads a pinned `uv` release (GitHub Releases, SHA-256 checked) into `%LOCALAPPDATA%\VOD2Clips\runtime\uv`.
- `uv python install 3.12` with `UV_PYTHON_INSTALL_DIR` inside the runtime folder, then `uv sync --frozen` against `core/uv.lock` into `runtime\venv`. The core package and lockfile ship inside the installer (small text files).
- NVIDIA GPU detected (DXGI adapter vendor 0x10DE or `nvidia-smi`): install the optional extra `cuda` (`nvidia-cublas-cu12`, `nvidia-cudnn-cu12>=9,<10`), as `setup.ps1` does today.
- Environment for every core run: `UV_NO_CONFIG=1`, `PYTHONNOUSERSITE=1`, `PYTHONUTF8=1`, `PYTHONIOENCODING=utf-8`. Nothing touches the system Python or PATH.
- Runtime state is recorded in `runtime\manifest.json` (uv version, python version, lock hash). A lock hash mismatch after an app update triggers `uv sync`. "Repair runtime" deletes and rebuilds the folder.

## Consequences
- First start needs network and roughly 1–3 GB (CUDA libs, Whisper model). The wizard shows sizes before downloading.
- Offline use works after the first setup.
