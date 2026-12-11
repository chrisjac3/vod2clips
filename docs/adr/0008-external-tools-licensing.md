# 0008 External tools are downloaded, not bundled

- Status: Accepted
- Date: 2026-12-09

## Decision
- Downloaded at first start into `%LOCALAPPDATA%\VOD2Clips\tools|models`, with a progress bar, SHA-256 checks where the publisher provides them (otherwise pinned hashes in the app), and an update check against GitHub Releases:
  - ffmpeg (GPL build; a system ffmpeg ≥ 6 with `libass`, `arnndn`, `sidechaincompress` may be used instead)
    - macOS (#37, maintainer decision 2026-12-10): no ffmpeg is downloaded, because there is no GitHub-Releases build. The installed ffmpeg is used; the app adds Homebrew's folders to its `PATH`, with the keg-only `ffmpeg-full` first (Homebrew's plain `ffmpeg` lacks `libass`). The setup wizard asks for `brew install ffmpeg-full` when no usable ffmpeg is found.
  - TwitchDownloaderCLI (MIT, GitHub Releases, Windows x64 zip)
  - Face model: YuNet `face_detection_yunet_2023mar.onnx`; without it the OpenCV Haar cascade. The res10 SSD fallback was dropped on 2026-12-11 (maintainer decision): its repository has no license file, and with YuNet always installed it was never used.
  - RNNoise model for `denoise.mode = strong`
  - Whisper models via faster-whisper / Hugging Face on first transcription
- Python packages (yt-dlp, faster-whisper, numpy, opencv-python-headless, pillow) come from PyPI through `uv.lock`.
- Bundled in the installer: only our own code, the Anton font (SIL OFL 1.1, with its license file) for subtitle rendering and preview.
- Every component gets an entry in `THIRD_PARTY_NOTICES.md` before it is wired in. Unclear license → ask the maintainer before adding.
