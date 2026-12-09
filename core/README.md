# vod2clips-core

Python pipeline core of VOD2Clips. The desktop app runs it as a sidecar process
(see `docs/adr/0002-sidecar-protocol.md`); it can also be run by hand.

```powershell
uv sync                      # add --extra cuda on NVIDIA machines
uv run vod2clips-core --version
uv run ruff check
uv run ruff format --check
uv run pytest
```
