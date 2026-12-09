"""Erkennt pro Clip, wo die Kamera ist: Overlay, Vollbild-Kamera oder keine.

Ergebnis ist eine Liste von Abschnitten mit eigenem Layout, damit ein Clip auch
einen Wechsel zwischen Vollbild-Kamera und Overlay sauber mitnimmt.
"""

import json
import math
import subprocess
from functools import lru_cache
from pathlib import Path

import numpy as np

from . import paths
from .util import ffmpeg, ffprobe, log, run

DW, DH = 960, 540  # Analyse-Aufloesung
YUNET = "face_detection_yunet_2023mar.onnx"
RES10 = "res10_300x300_ssd_iter_140000.caffemodel"
RES10_CFG = "deploy.prototxt"


@lru_cache(maxsize=4)
def probe_size(video: str) -> tuple[int, int]:
    res = run(
        [
            ffprobe(),
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "json",
            video,
        ]
    )
    s = json.loads(res.stdout)["streams"][0]
    return int(s["width"]), int(s["height"])


class Detector:
    def __init__(self, min_score: float):
        import cv2

        self.cv2, self.min_score = cv2, min_score
        self.yunet = self.res10 = self.haar = None
        models = paths.current().models
        yunet, res10, res10_cfg = models / YUNET, models / RES10, models / RES10_CFG
        if yunet.exists():
            self.yunet = cv2.FaceDetectorYN.create(str(yunet), "", (DW, DH), min_score, 0.3, 50)
        elif res10.exists() and res10_cfg.exists():
            self.res10 = cv2.dnn.readNetFromCaffe(str(res10_cfg), str(res10))
        else:
            log.warning("Kein Gesichtsmodell in %s, nutze Haar-Kaskade (unzuverlaessig)", models)
            self.haar = cv2.CascadeClassifier(cv2.data.haarcascades + "haarcascade_frontalface_default.xml")

    def faces(self, img: np.ndarray) -> list[tuple[float, float, float, float, float]]:
        """(x, y, w, h, score) in Analyse-Koordinaten."""
        if self.yunet is not None:
            _, det = self.yunet.detect(img)
            if det is None:
                return []
            return [(float(d[0]), float(d[1]), float(d[2]), float(d[3]), float(d[-1])) for d in det]
        if self.res10 is not None:
            # Volle Analyse-Aufloesung als Netz-Eingabe, damit kleine Overlay-Gesichter erkannt werden
            self.res10.setInput(self.cv2.dnn.blobFromImage(img, 1.0, (DW, DH), (104, 177, 123)))
            out = []
            for d in self.res10.forward()[0, 0]:
                if d[2] < max(0.5, self.min_score - 0.2):
                    continue
                x0, y0, x1, y1 = d[3] * DW, d[4] * DH, d[5] * DW, d[6] * DH
                if x1 - x0 > 8 and y1 - y0 > 8:
                    out.append((float(x0), float(y0), float(x1 - x0), float(y1 - y0), float(d[2])))
            return out
        gray = self.cv2.cvtColor(img, self.cv2.COLOR_BGR2GRAY)
        found = self.haar.detectMultiScale(gray, scaleFactor=1.1, minNeighbors=6, minSize=(24, 24))
        return [(float(x), float(y), float(w), float(h), 1.0) for x, y, w, h in found]


def _frames(video: Path, start: float, end: float, fps: float):
    cmd = [
        ffmpeg(),
        "-v",
        "error",
        "-ss",
        f"{start:.2f}",
        "-to",
        f"{end:.2f}",
        "-i",
        str(video),
        "-vf",
        f"fps={fps},scale={DW}:{DH}",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "bgr24",
        "-",
    ]
    size = DW * DH * 3
    with subprocess.Popen(
        cmd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL
    ) as p:
        i = 0
        while True:
            buf = p.stdout.read(size)
            if len(buf) < size:
                break
            yield i / fps, np.frombuffer(buf, np.uint8).reshape(DH, DW, 3)
            i += 1


def _runs(labels: list[str]) -> list[list]:
    runs = []
    for i, lab in enumerate(labels):
        if runs and runs[-1][0] == lab:
            runs[-1][2] = i + 1
        else:
            runs.append([lab, i, i + 1])
    return runs


def _join(runs: list[list]) -> list[list]:
    merged = []
    for r in runs:
        if merged and merged[-1][0] == r[0]:
            merged[-1][2] = r[2]
        else:
            merged.append(list(r))
    return merged


def _merge(runs: list[list], cond) -> list[list]:
    """Abschnitte, auf die cond zutrifft, dem Nachbarn zuschlagen."""
    changed = True
    while changed and len(runs) > 1:
        changed = False
        for k, r in enumerate(runs):
            if cond(r):
                tgt = runs[k - 1] if k > 0 else runs[k + 1]
                tgt[1], tgt[2] = min(tgt[1], r[1]), max(tgt[2], r[2])
                runs.pop(k)
                changed = True
                break
        merged = []
        for r in runs:
            if merged and merged[-1][0] == r[0]:
                merged[-1][2] = r[2]
            else:
                merged.append(r)
        runs = merged
    return runs


def _median_box(boxes: list) -> tuple[float, float, float, float]:
    arr = np.array([b[:4] for b in boxes])
    med = np.median(arr, axis=0)
    # Ausreisser (Gesichter im Spiel, Fehldetektionen) verwerfen und neu mitteln
    cx, cy = arr[:, 0] + arr[:, 2] / 2, arr[:, 1] + arr[:, 3] / 2
    mcx, mcy = med[0] + med[2] / 2, med[1] + med[3] / 2
    keep = np.hypot(cx - mcx, cy - mcy) < 1.5 * med[2]
    if keep.sum() >= 2:
        med = np.median(arr[keep], axis=0)
    return tuple(float(v) for v in med)


def _even(v: float) -> int:
    return max(2, int(v) // 2 * 2)


def cam_rect(face, src_w: int, src_h: int, zoom: float, aspect: float) -> dict:
    """Ausschnitt um das Gesicht im Zielseitenverhaeltnis, in Quellpixeln."""
    sx, sy = src_w / DW, src_h / DH
    fx, fy, fw, fh = face[0] * sx, face[1] * sy, face[2] * sx, face[3] * sy
    w = min(src_w, fw * zoom)
    h = w / aspect
    if h > src_h:
        h, w = src_h, src_h * aspect
    cx, cy = fx + fw / 2, fy + fh * 0.65
    x = min(max(cx - w / 2, 0), src_w - w)
    y = min(max(cy - h / 2, 0), src_h - h)
    return {"x": _even(x), "y": _even(y), "w": _even(w), "h": _even(h)}


def fullcam_x(face, src_w: int, src_h: int, out_aspect: float) -> dict:
    cw = _even(src_h * out_aspect)
    cx = (face[0] + face[2] / 2) * src_w / DW
    return {"x": _even(min(max(cx - cw / 2, 0), src_w - cw)), "w": cw}


def activity_map(grays: list[np.ndarray]) -> np.ndarray:
    """Mittlere Bildaenderung pro Pixel. Spiel bewegt sich stark, die Kamera-Kachel kaum."""
    import cv2

    arr = np.stack(grays).astype(np.float32)
    act = np.mean(np.abs(np.diff(arr, axis=0)), axis=0)
    return cv2.blur(act, (3, 3))


def find_overlay(act: np.ndarray, face) -> tuple[float, float, float, float] | None:
    """Sucht die Kanten der Kamera-Kachel: innen ruhig, aussen viel Bewegung.

    face in Analyse-Koordinaten (DW x DH), act in halber Aufloesung. Rueckgabe (x0, y0, x1, y1)
    in Analyse-Koordinaten oder None, wenn das Spiel zu ruhig fuer eine sichere Erkennung ist.
    """
    h2, w2 = act.shape
    fx, fy, fw, fh = (v / 2 for v in face[:4])
    k = max(3, int(fw * 0.3))
    min_outer = 2.0

    def search(prof, lo, hi, outer_before, size):
        lo, hi = max(k, int(lo)), min(size - k, int(hi))
        best, best_score = None, 0.0
        for x in range(lo, hi):
            before, after = prof[x - k : x].mean(), prof[x : x + k].mean()
            outer, inner = (before, after) if outer_before else (after, before)
            if outer < min_outer or outer < 2.5 * (inner + 0.3):
                continue
            if outer - inner > best_score:
                best, best_score = x, outer - inner
        if best is None:
            return None
        # Grobe Position auf die steilste Stelle des Profils verfeinern (die eigentliche Kante)
        a, b = max(1, best - k), min(size - 1, best + k)
        slope = np.abs(prof[a + 1 : b + 1] - prof[a - 1 : b - 1])
        return a + int(np.argmax(slope)) if len(slope) else best

    r0, r1 = max(0, int(fy - 0.5 * fh)), min(h2, int(fy + 2 * fh))
    col = act[r0:r1].mean(axis=0)
    left = search(col, fx - 8 * fw, fx - 0.3 * fw, True, w2)
    right = search(col, fx + 1.3 * fw, fx + 9 * fw, False, w2)
    if left is None:
        left = 0 if fx - 8 * fw <= k else None
    if right is None:
        right = w2 if fx + 9 * fw >= w2 - k else None
    if left is None or right is None:
        return None

    row = act[:, left:right].mean(axis=1)
    top = search(row, fy - 4 * fh, fy - 0.2 * fh, True, h2)
    bottom = search(row, fy + 1.2 * fh, fy + 6 * fh, False, h2)
    if top is None:
        top = 0 if fy - 4 * fh <= k else None
    if bottom is None:
        bottom = h2 if fy + 6 * fh >= h2 - k else None
    if top is None or bottom is None:
        return None

    w, h = right - left, bottom - top
    if w < 1.5 * fw or h < 1.5 * fh or not 0.6 < w / h < 3.0:
        return None
    return left * 2.0, top * 2.0, right * 2.0, bottom * 2.0


def fit_rect(overlay, face, src_w: int, src_h: int, aspect: float, inset: float = 0.03) -> dict:
    """Groesster Ausschnitt im Zielformat innerhalb der Kachel, horizontal/vertikal ums Gesicht.

    An Kanten, die nicht am Bildrand liegen, wird die Kachel um `inset` verkleinert, damit kein
    Streifen Spielbild mit in den Ausschnitt rutscht, wenn die erkannte Kante ein paar Pixel daneben liegt.
    """
    sx, sy = src_w / DW, src_h / DH
    x0, y0, x1, y1 = overlay[0] * sx, overlay[1] * sy, overlay[2] * sx, overlay[3] * sy
    ow, oh = x1 - x0, y1 - y0
    edge = 2
    if x0 > edge:
        x0 += ow * inset
    if x1 < src_w - edge:
        x1 -= ow * inset
    if y0 > edge:
        y0 += oh * inset
    if y1 < src_h - edge:
        y1 -= oh * inset
    ow, oh = x1 - x0, y1 - y0
    if ow / oh > aspect:
        h, w = oh, oh * aspect
    else:
        w, h = ow, ow / aspect
    w, h = math.floor(w / 2) * 2, math.floor(h / 2) * 2
    cx = (face[0] + face[2] / 2) * sx
    cy = (face[1] + face[3] * 0.65) * sy
    # Auf gerade Werte nach innen runden, damit der Ausschnitt die Kachel nie verlaesst
    x = math.ceil(min(max(cx - w / 2, x0), x1 - w) / 2) * 2
    y = math.ceil(min(max(cy - h / 2, y0), y1 - h) / 2) * 2
    x, y = min(x, math.floor((x1 - w) / 2) * 2), min(y, math.floor((y1 - h) / 2) * 2)
    return {"x": int(x), "y": int(y), "w": int(w), "h": int(h)}


def plan_segments(
    video: Path, start: float, end: float, cfg: dict, out_w: int, out_h: int, cam_h: int
) -> list[dict]:
    """[{start, end, layout, params}] mit Zeiten relativ zum Clip-Start."""
    fc = cfg.get("facecam_detect", {})
    fps = fc.get("sample_fps", 2)
    src_w, src_h = probe_size(str(video))
    det = Detector(fc.get("min_score", 0.7))

    import cv2

    labels, boxes, grays = [], [], []
    for _, img in _frames(video, start, end, fps):
        grays.append(
            cv2.cvtColor(
                cv2.resize(img, (DW // 2, DH // 2), interpolation=cv2.INTER_AREA), cv2.COLOR_BGR2GRAY
            )
        )
        faces = det.faces(img)
        if not faces:
            labels.append("none")
            boxes.append(None)
            continue
        best = max(faces, key=lambda f: f[4] * f[2])
        labels.append("fullcam" if best[3] / DH >= fc.get("fullcam_face_height", 0.2) else "split")
        boxes.append(best)

    dur = end - start
    if not labels:
        return [{"start": 0.0, "end": dur, "layout": "blur", "params": {}}]

    gap = fc.get("max_gap_seconds", 8) * fps
    min_seg = fc.get("min_segment_seconds", 3) * fps
    runs = _runs(labels)
    # Luecken ohne Gesicht (Blick nach unten, Hand vorm Gesicht) gehoeren zum Nachbarabschnitt,
    # zwischen zwei gleichen Abschnitten unabhaengig von der Laenge
    for k in range(1, len(runs) - 1):
        if runs[k][0] == "none" and runs[k - 1][0] == runs[k + 1][0] != "none":
            runs[k][0] = runs[k - 1][0]
    runs = _merge(_join(runs), lambda r: r[0] == "none" and r[2] - r[1] < gap)
    runs = _merge(runs, lambda r: r[2] - r[1] < min_seg)

    segs = []
    for k, (lab, a, b) in enumerate(runs):
        seg_boxes = [boxes[i] for i in range(a, b) if boxes[i] is not None and labels[i] == lab]
        t0 = 0.0 if k == 0 else a / fps
        t1 = dur if k == len(runs) - 1 else b / fps
        if lab == "none" or len(seg_boxes) < 2:
            segs.append({"start": t0, "end": t1, "layout": "blur", "params": {}})
            continue
        face = _median_box(seg_boxes)
        if lab == "fullcam":
            params = fullcam_x(face, src_w, src_h, out_w / out_h)
        else:
            aspect = out_w / cam_h
            overlay = None
            if b - a >= 4:
                act = activity_map([grays[i] for i in range(a, b)])
                overlay = find_overlay(act, face)
            if overlay:
                params = fit_rect(overlay, face, src_w, src_h, aspect, fc.get("inset", 0.03))
            else:
                log.info("Overlay-Rand nicht gefunden, nutze Ausschnitt um das Gesicht")
                params = cam_rect(face, src_w, src_h, fc.get("cam_zoom", 5.0), aspect)
        segs.append({"start": t0, "end": t1, "layout": lab, "params": params})
    log.info("Kamera-Layout: %s", ", ".join(f"{s['layout']} {s['start']:.0f}-{s['end']:.0f}s" for s in segs))
    return segs
