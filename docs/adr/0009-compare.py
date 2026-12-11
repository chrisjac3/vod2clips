"""Raw face detections per frame with the installed OpenCV (ADR 0009, #55).

Usage, once per OpenCV version (a separate venv for the other version, with core/src on
PYTHONPATH), then compare the two JSON files:
    python docs/adr/0009-compare.py <folder with s_*.mp4> <models folder> <out.json>
"""

import json
import sys
from pathlib import Path

import cv2

from vod2clips_core import facecam, paths

sections, models, out = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
tmp = out.parent / "paths"
paths.use(
    paths.Paths.from_dict(
        {k: str(tmp / k) for k in ("data", "output", "logs", "assets")} | {"models": str(models)}, base=tmp
    )
)
det = facecam.Detector(0.7)
res = {"opencv": cv2.__version__}
for video in sorted(sections.glob("s_*.mp4")):
    res[video.name] = [det.faces(img) for _, img in facecam._frames(video, 2.0, 37.0, 2)]
out.write_text(json.dumps(res))
