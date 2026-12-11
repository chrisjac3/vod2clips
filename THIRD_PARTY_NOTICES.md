# Third-party notices

VOD2Clips is MIT licensed (see `LICENSE`). It ships or downloads the components below.

## Downloaded at first start (ADR 0008)

These files are not part of the installer. The app downloads them from their publishers into `%LOCALAPPDATA%\VOD2Clips\tools` and checks each one against a pinned SHA-256 hash. They run as separate programs or are read as data files.

| Component | Version | License | Source |
| --- | --- | --- | --- |
| FFmpeg (gyan.dev "essentials" build) | 9.1 | GPL-3.0-or-later (the build includes GPL libraries such as x264) | <https://github.com/GyanD/codexffmpeg/releases/tag/9.1>; FFmpeg sources: <https://ffmpeg.org/download.html> |
| TwitchDownloaderCLI | 1.56.6 | MIT, Copyright (c) lay295; bundled libraries listed in its `THIRD-PARTY-LICENSES.txt` | <https://github.com/lay295/TwitchDownloader> |
| YuNet face detection model (`face_detection_yunet_2023mar.onnx`) | 2023mar | MIT, Copyright (c) 2020 Shiqi Yu | <https://github.com/opencv/opencv_zoo/tree/main/models/face_detection_yunet> |
| RNNoise model "conjoined-burgers" (`cb.rnnn`) | 2018-08-28 | Not subject to copyright according to its README | <https://github.com/GregorR/rnnoise-models> |

FFmpeg is called as an external program and is not linked into VOD2Clips. The archive's `LICENSE` file is unpacked next to `ffmpeg.exe`. Users can replace the build with their own FFmpeg 6 or newer that has the `ass`, `arnndn` and `sidechaincompress` filters.

**Pending:** The res10 SSD face model (`res10_300x300_ssd_iter_140000.caffemodel`, OpenCV DNN sample, fallback when YuNet finds no face) is not included. Its repository has no license file, so it will be added only after the maintainer has confirmed its license.

## Downloaded on first transcription

`faster-whisper` loads the Whisper model from Hugging Face into its own cache:

| Model | License | Source |
| --- | --- | --- |
| `large-v3-turbo` (GPU) | MIT | <https://huggingface.co/mobiuslabsgmbh/faster-whisper-large-v3-turbo> (CTranslate2 conversion of OpenAI Whisper, MIT) |
| `small` (CPU) | MIT | <https://huggingface.co/Systran/faster-whisper-small> |

## Python packages

These are installed from PyPI into the app's own Python environment, at the versions pinned in `core/uv.lock`. Among them:
- yt-dlp (Unlicense)
- faster-whisper (MIT)
- CTranslate2 (MIT)
- OpenCV `opencv-python-headless` (Apache-2.0)
- NumPy (BSD-3-Clause and others)
- Pillow (MIT-CMU)

The NVIDIA CUDA libraries for the GPU path come from PyPI as well, under the NVIDIA license that accompanies those wheels.

## Fonts bundled with the app

- **Cookie** by Ania Kruk, SIL Open Font License 1.1 (Reserved Font Name "Cookie"). Used unmodified for the "Buy me a coffee" button. File: `app/src/assets/fonts/Cookie-Regular.ttf`, licence: `app/src/assets/fonts/Cookie-OFL.txt`. Source: [google/fonts](https://github.com/google/fonts/tree/main/ofl/cookie).

## Libraries built into the app

The Rust crates and npm packages compiled into the app are listed with their licenses by `scripts/licenses.py`. Every CI run generates the full list (Rust, npm, Python) as the `dependency-licenses` artifact. The run fails when a dependency has a license that is neither on the allow list nor offers an allowed alternative.

```powershell
uv run --project core python scripts/licenses.py --out dependency-licenses.md
```

## Not part of the app

Users bring their own music, sound effects, overlay and endcard files; VOD2Clips does not ship any. The Anton font (SIL OFL 1.1) will be listed here once it is bundled.
