# 0009 Stay on OpenCV 4 for facecam detection for now

- Status: Accepted
- Date: 2026-12-11

## Context
OpenCV 5 replaces the DNN engine behind `cv2.FaceDetectorYN`, which the facecam detection uses with the YuNet model (#55). The facecam behaviour must stay the same (CLAUDE.md rule 8), so dependabot was told to skip OpenCV majors until a comparison on real video was done.

## Evaluation (2026-12-11, MacBook, arm64)
- **Video:** six sections of 35 s from one real VOD at 1080p60. They are the ranges of six clips the pipeline had chosen, with facecam, chat overlay and game. The videos stay in `.local-fixtures/` and are not committed.
- **Versions:** `opencv-python-headless` 4.14.0.94 (locked) against 5.1.0.95, both with `face_detection_yunet_2023mar.onnx` and the same config (`min_score` 0.7, 2 frames per second).
- **Layout plans** (`facecam.plan_segments`): same segments, layouts and crop rectangles in all six sections (24 of 24 values equal).
- **Raw detections** (`Detector.faces`, 420 frames, 450 faces): same number of faces in every frame. Boxes differ by at most 0.0001 px in the 960×540 analysis frame. Scores are equal.
- **Speed:** 12.8 s (4.14) against 12.2 s (5.1) for all six sections. That is within run-to-run noise.
- **Log:** 5.1 writes `setPreferableTarget Targets are not supported by the new graph engine for now` to stderr twice per run. It is harmless, but it ends up in the logs.
- **Wheels:** 5.1 has macOS wheels only for macOS 15 and later (`macosx_15_0_arm64`, `macosx_15_0_x86_64`). 4.14 has `macosx_13_0_arm64` and `macosx_14_0_x86_64`. Windows (`win_amd64`) is available for both.

## Decision
Stay on OpenCV 4 (`>=4.8,<5`). Detection is the same, so the upgrade gains nothing. It would drop the macOS preview on macOS 13 and 14 and add a warning to every log. Dependabot keeps ignoring OpenCV majors, and the ignore entry now points to this ADR.

## Revisit when
- OpenCV 4 gets no more releases or security fixes, or
- a later 5.x brings faster or better detection, or macOS wheels below 15.

The comparison is repeatable with `docs/adr/0009-compare.py` on the same kind of local sections.
