"""
scoring.py — Image Quality Assessment (IQA) engine.

Phase 2 update: MediaPipe FaceLandmarker replaces OpenCV Haar cascades
as the primary face/eye detector. This fixes the most significant gap
found in Phase 1 production testing — Haar cascades miss faces at
oblique angles, low light, and partial occlusion (common in wedding/
event photography), producing false "no faces" results that silently
disable blink detection.

Detector priority:
  1. MediaPipe FaceLandmarker (468 landmarks + blendshapes) — used if
     the model file is downloaded (~2.9MB, fetched via `kehpt setup`
     or auto-downloaded on first use).
  2. OpenCV Haar cascades — automatic fallback if the model is
     unavailable (offline, blocked network, etc). Always works,
     lower accuracy on difficult faces.

Both paths produce the same output schema, so downstream code
(selection engine, DB, UI) is unaffected by which detector ran.
"""

import numpy as np
import cv2
import logging
import math
import os
import threading
from pathlib import Path
from typing import List, Optional, Tuple
from concurrent.futures import ThreadPoolExecutor, as_completed
from PIL import Image

log = logging.getLogger("kehpt.scoring")

SCORE_SIZE = 512

CLIP_LO       = 5
CLIP_HI       = 250
CLIP_MAX_FRAC = 0.005

FACE_EXPECTED_GENRES = {"wedding", "portrait", "event", "documentary"}

# Eye Aspect Ratio threshold below which we flag a blink (MediaPipe path)
EAR_THRESHOLD = 0.20

GENRE_WEIGHTS = {
    "wedding":     {"sharpness": 0.35, "exposure": 0.25, "blink_penalty": 0.30, "expression": 0.10},
    "portrait":    {"sharpness": 0.40, "exposure": 0.25, "blink_penalty": 0.35, "expression": 0.00},
    "event":       {"sharpness": 0.30, "exposure": 0.30, "blink_penalty": 0.25, "expression": 0.15},
    "sport":       {"sharpness": 0.50, "exposure": 0.25, "blink_penalty": 0.15, "expression": 0.10},
    "landscape":   {"sharpness": 0.50, "exposure": 0.40, "blink_penalty": 0.00, "expression": 0.00},
    "documentary": {"sharpness": 0.25, "exposure": 0.25, "blink_penalty": 0.30, "expression": 0.20},
    "general":     {"sharpness": 0.35, "exposure": 0.30, "blink_penalty": 0.25, "expression": 0.10},
}

# ── Detector backend selection ────────────────────────────────────────────────
_detector_backend = None   # "mediapipe" | "opencv" | None (not yet resolved)
_backend_lock = threading.Lock()


def _resolve_backend() -> str:
    """
    Determine which face detection backend to use. Cached after first call.
    Checks for the MediaPipe model file; falls back to OpenCV if unavailable.
    """
    global _detector_backend
    with _backend_lock:
        if _detector_backend is not None:
            return _detector_backend

        # Explicit override: KEHPT_FACE_BACKEND=opencv|mediapipe. Useful for
        # CI and offline machines where the model download must not be tried.
        forced = os.environ.get("KEHPT_FACE_BACKEND", "").strip().lower()
        if forced in ("opencv", "mediapipe"):
            _detector_backend = forced
            log.info(f"Face detection backend forced to {forced} via KEHPT_FACE_BACKEND")
            return _detector_backend

        try:
            from .models import is_downloaded, ensure_model
            if is_downloaded("face_landmarker"):
                _detector_backend = "mediapipe"
                log.info("Face detection backend: MediaPipe FaceLandmarker")
            else:
                path = ensure_model("face_landmarker", auto_download=True)
                if path:
                    _detector_backend = "mediapipe"
                    log.info("Face detection backend: MediaPipe FaceLandmarker (downloaded)")
                else:
                    _detector_backend = "opencv"
                    log.warning(
                        "MediaPipe model unavailable — falling back to OpenCV Haar "
                        "cascades. Face detection accuracy will be reduced, "
                        "particularly for angled or partially occluded faces. "
                        "Run 'kehpt setup' to download the model when online."
                    )
        except Exception as e:
            _detector_backend = "opencv"
            log.warning(f"MediaPipe unavailable ({e}) — using OpenCV fallback")

        return _detector_backend


def reset_backend_cache():
    """Force re-resolution of the detector backend on next call. Used after `kehpt setup`."""
    global _detector_backend
    with _backend_lock:
        _detector_backend = None


# ── MediaPipe FaceLandmarker (thread-local, lazy init) ────────────────────────
_mp_thread_local = threading.local()

_LEFT_EYE  = [33, 160, 158, 133, 153, 144]
_RIGHT_EYE = [362, 385, 387, 263, 373, 380]

_BLINK_LEFT_NAME  = "eyeBlinkLeft"
_BLINK_RIGHT_NAME = "eyeBlinkRight"
_SMILE_LEFT_NAME  = "mouthSmileLeft"
_SMILE_RIGHT_NAME = "mouthSmileRight"


def _get_mp_landmarker():
    """Thread-local MediaPipe FaceLandmarker instance."""
    if not hasattr(_mp_thread_local, "landmarker"):
        from .models import model_path
        import mediapipe as mp
        from mediapipe.tasks.python.core.base_options import BaseOptions
        from mediapipe.tasks.python.vision import (
            FaceLandmarker, FaceLandmarkerOptions
        )
        from mediapipe.tasks.python.vision.core.vision_task_running_mode import (
            VisionTaskRunningMode
        )

        model_file = str(model_path("face_landmarker"))
        options = FaceLandmarkerOptions(
            base_options=BaseOptions(model_asset_path=model_file),
            running_mode=VisionTaskRunningMode.IMAGE,
            num_faces=10,
            min_face_detection_confidence=0.5,
            min_face_presence_confidence=0.5,
            output_face_blendshapes=True,
        )
        _mp_thread_local.landmarker = FaceLandmarker.create_from_options(options)
        _mp_thread_local.mp = mp
    return _mp_thread_local.landmarker, _mp_thread_local.mp


def _eye_aspect_ratio(landmarks, indices, img_w: int, img_h: int) -> float:
    """EAR = (|p2-p6| + |p3-p5|) / (2 * |p1-p4|)."""
    def pt(i):
        lm = landmarks[i]
        return np.array([lm.x * img_w, lm.y * img_h])

    p1, p2, p3, p4, p5, p6 = [pt(indices[i]) for i in range(6)]
    v1 = np.linalg.norm(p2 - p6)
    v2 = np.linalg.norm(p3 - p5)
    h  = np.linalg.norm(p1 - p4)
    return (v1 + v2) / (2.0 * h) if h > 1e-6 else 0.0


def _score_faces_mediapipe(img_rgb: np.ndarray) -> dict:
    """Face/eye/expression scoring via MediaPipe FaceLandmarker."""
    result = {"face_count": 0, "blink_flag": 0, "min_ear": None, "expression": 0.0}

    try:
        landmarker, mp = _get_mp_landmarker()
        h, w = img_rgb.shape[:2]

        mp_image  = mp.Image(image_format=mp.ImageFormat.SRGB, data=img_rgb)
        detection = landmarker.detect(mp_image)

        if not detection.face_landmarks:
            return result

        result["face_count"] = len(detection.face_landmarks)
        any_blink   = False
        min_ear     = float("inf")
        smile_vals  = []

        has_blendshapes = bool(detection.face_blendshapes)

        for i, face_lm in enumerate(detection.face_landmarks):
            try:
                left_ear  = _eye_aspect_ratio(face_lm, _LEFT_EYE, w, h)
                right_ear = _eye_aspect_ratio(face_lm, _RIGHT_EYE, w, h)
                face_ear  = min(left_ear, right_ear)
                min_ear   = min(min_ear, face_ear)
            except Exception:
                face_ear = None

            blink_detected = False
            smile_score    = 0.0

            if has_blendshapes and i < len(detection.face_blendshapes):
                shapes  = {s.category_name: s.score for s in detection.face_blendshapes[i]}
                blink_l = shapes.get(_BLINK_LEFT_NAME, 0.0)
                blink_r = shapes.get(_BLINK_RIGHT_NAME, 0.0)
                if blink_l > 0.5 or blink_r > 0.5:
                    blink_detected = True
                smile_l = shapes.get(_SMILE_LEFT_NAME, 0.0)
                smile_r = shapes.get(_SMILE_RIGHT_NAME, 0.0)
                smile_score = (smile_l + smile_r) / 2.0
            elif face_ear is not None and face_ear < EAR_THRESHOLD:
                blink_detected = True

            if blink_detected:
                any_blink = True
            smile_vals.append(smile_score)

        result["blink_flag"] = 1 if any_blink else 0
        result["min_ear"]    = min_ear if min_ear != float("inf") else None
        result["expression"] = float(np.mean(smile_vals)) if smile_vals else 0.0

    except Exception as e:
        log.debug(f"MediaPipe face scoring error: {e}")

    return result


# ── OpenCV fallback (thread-local cascades) ───────────────────────────────────
_cv_thread_local = threading.local()
_cv_warn_lock = threading.Lock()
_cv_warned = False

_CASCADE_FILES = (
    "haarcascade_frontalface_default.xml",
    "haarcascade_eye.xml",
    "haarcascade_smile.xml",
)


def _load_cv_cascades():
    """Return (face, eye, smile) classifiers, or None if this OpenCV build
    can't provide them (OpenCV 5 wheels may lack the class or the XML files)."""
    global _cv_warned
    try:
        cascades = tuple(
            cv2.CascadeClassifier(cv2.data.haarcascades + name)
            for name in _CASCADE_FILES
        )
        if not any(c.empty() for c in cascades):
            return cascades
    except (AttributeError, cv2.error):
        pass

    with _cv_warn_lock:
        if not _cv_warned:
            _cv_warned = True
            log.warning(
                f"OpenCV {cv2.__version__} has no usable Haar cascades, so OpenCV "
                f"face and blink detection is off. Run 'kehpt setup' to use "
                f"MediaPipe, or install OpenCV 4.x."
            )
    return None


def _get_cv_cascades():
    if not hasattr(_cv_thread_local, "cascades"):
        _cv_thread_local.cascades = _load_cv_cascades()
    return _cv_thread_local.cascades


def _score_faces_opencv(img_grey: np.ndarray) -> dict:
    """Fallback face/eye/expression scoring via OpenCV Haar cascades."""
    result = {"face_count": 0, "blink_flag": 0, "min_ear": None, "expression": 0.0}

    cascades = _get_cv_cascades()
    if cascades is None:
        return result

    face_casc, eye_casc, smile_casc = cascades
    eq   = cv2.equalizeHist(img_grey)
    h, w = eq.shape

    faces = face_casc.detectMultiScale(
        eq, scaleFactor=1.1, minNeighbors=5,
        minSize=(max(20, w // 20), max(20, h // 20)),
    )

    if len(faces) == 0:
        return result

    result["face_count"] = len(faces)
    any_blink    = False
    smile_scores = []

    for (fx, fy, fw, fh) in faces:
        eye_roi = eq[fy:fy + int(fh * 0.6), fx:fx + fw]
        eyes    = eye_casc.detectMultiScale(
            eye_roi, scaleFactor=1.1, minNeighbors=3,
            minSize=(max(10, fw // 10), max(10, fh // 10)),
        )
        if len(eyes) < 2:
            any_blink = True

        smile_roi = eq[fy + fh // 2: fy + fh, fx:fx + fw]
        smiles    = smile_casc.detectMultiScale(
            smile_roi, scaleFactor=1.7, minNeighbors=20,
            minSize=(max(15, fw // 5), max(10, fh // 10)),
        )
        smile_scores.append(1.0 if len(smiles) > 0 else 0.0)

    result["blink_flag"] = 1 if any_blink else 0
    result["expression"] = float(np.mean(smile_scores)) if smile_scores else 0.0
    return result


def score_faces(img_grey: np.ndarray, img_rgb: np.ndarray) -> dict:
    """
    Detect faces and compute eye state / expression.
    Routes to MediaPipe or OpenCV based on resolved backend.
    """
    backend = _resolve_backend()
    if backend == "mediapipe":
        result = _score_faces_mediapipe(img_rgb)
        # Safety net: if MediaPipe found nothing, double-check with OpenCV
        # (handles rare cases where one detector misses but the other catches)
        if result["face_count"] == 0:
            cv_result = _score_faces_opencv(img_grey)
            if cv_result["face_count"] > 0:
                return cv_result
        return result
    else:
        return _score_faces_opencv(img_grey)


# ── Sharpness (noise-aware) ────────────────────────────────────────────────────

def score_sharpness(img_grey: np.ndarray) -> Tuple[float, float]:
    """Noise-aware sharpness score using Laplacian variance minus noise floor."""
    from scipy.ndimage import convolve, median_filter

    f = img_grey.astype(np.float32)
    kernel = np.array([[0, 1, 0], [1, -4, 1], [0, 1, 0]], dtype=np.float32)
    lap = convolve(f, kernel)
    lap_var = float(np.var(lap))

    denoised  = median_filter(f, size=3)
    noise_var = float(np.var(f - denoised))

    noise_ratio   = noise_var / (lap_var + 1e-6)
    effective_var = lap_var * max(0.0, 1.0 - noise_ratio * 2.0)

    SHARPNESS_REF = 800.0
    normalised = min(1.0, math.sqrt(max(0.0, effective_var) / SHARPNESS_REF))
    return round(normalised, 4), lap_var


# ── Exposure ───────────────────────────────────────────────────────────────────

def score_exposure(img_grey: np.ndarray) -> Tuple[float, float, float, float]:
    total          = img_grey.size
    hist, _        = np.histogram(img_grey, bins=256, range=(0, 256))
    mean_lum       = float(np.mean(img_grey))
    shadow_clip    = float(np.sum(hist[:CLIP_LO])) / total
    highlight_clip = float(np.sum(hist[CLIP_HI:])) / total

    if 90 <= mean_lum <= 210:
        lum_score = 1.0 - abs(mean_lum - 150) / 150
    elif mean_lum < 90:
        lum_score = (mean_lum / 90) * 0.6
    else:
        lum_score = max(0.0, 1.0 - (mean_lum - 210) / 45 * 0.6)

    lum_score      = max(0.0, min(1.0, lum_score))
    clip_penalty   = min(1.0, (highlight_clip + shadow_clip) / (CLIP_MAX_FRAC * 10)) * 0.4
    exposure_score = max(0.0, lum_score - clip_penalty)
    return round(exposure_score, 4), mean_lum, highlight_clip, shadow_clip


# ── Composite ──────────────────────────────────────────────────────────────────

def compute_composite(sharpness: float, exposure: float,
                       blink_flag: int, expression: float,
                       genre: str = "general",
                       weights: Optional[dict] = None) -> float:
    """Weighted quality score. `weights` (a full set, see weights.py) beats
    the genre's defaults when given."""
    w           = weights or GENRE_WEIGHTS.get(genre, GENRE_WEIGHTS["general"])
    base_weight = w["sharpness"] + w["exposure"] + w["expression"]
    raw         = (sharpness * w["sharpness"] +
                   exposure  * w["exposure"]  +
                   expression * w["expression"])
    score       = raw / base_weight if base_weight > 0 else 0.0
    if blink_flag:
        score = max(0.0, score - w["blink_penalty"])
    return round(min(1.0, max(0.0, score)), 4)


# ── Per-image scorer ───────────────────────────────────────────────────────────

def score_image(preview_path: str, genre: str = "general",
                weights: Optional[dict] = None) -> Optional[dict]:
    if not preview_path:
        return None
    path = Path(preview_path)
    if not path.exists():
        log.warning(f"Preview not found: {preview_path}")
        return None

    try:
        img_pil  = Image.open(str(path)).convert("RGB")
        w, h     = img_pil.size
        if max(w, h) > SCORE_SIZE:
            scale   = SCORE_SIZE / max(w, h)
            img_pil = img_pil.resize((int(w * scale), int(h * scale)), Image.LANCZOS)

        img_rgb  = np.array(img_pil, dtype=np.uint8)
        img_grey = cv2.cvtColor(img_rgb, cv2.COLOR_RGB2GRAY)

        sharpness, lap_var                 = score_sharpness(img_grey)
        exposure, mean_lum, h_clip, s_clip = score_exposure(img_grey)

        # Fail-soft: a face-detector failure (missing cascade file, corrupt
        # model, etc.) must never drop the whole image from the cull. Treat
        # it as "no faces found" and keep the sharpness/exposure scores.
        try:
            face_data = score_faces(img_grey, img_rgb)
        except Exception as e:
            log.warning(
                f"Face detection failed for {path.name} ({e}); "
                f"scoring on sharpness and exposure only"
            )
            face_data = {"face_count": 0, "blink_flag": 0,
                         "min_ear": None, "expression": 0.0}

        composite = compute_composite(
            sharpness  = sharpness,
            exposure   = exposure,
            blink_flag = face_data["blink_flag"],
            expression = face_data["expression"],
            genre      = genre,
            weights    = weights,
        )

        return {
            "sharpness":      sharpness,
            "lap_variance":   lap_var,
            "exposure":       exposure,
            "mean_luminance": mean_lum,
            "highlight_clip": h_clip,
            "shadow_clip":    s_clip,
            "face_count":     face_data["face_count"],
            "blink_flag":     face_data["blink_flag"],
            "min_ear":        face_data["min_ear"],
            "expression":     face_data["expression"],
            "composite":      composite,
        }

    except Exception as e:
        log.error(f"Scoring failed for {preview_path}: {e}", exc_info=True)
        return None


# ── Parallel batch scorer ──────────────────────────────────────────────────────

def run_scoring(db, genre: str = "general", workers: int = None,
                progress_callback=None, weights: Optional[dict] = None) -> int:
    unscored = db.unscored_images()
    if not unscored:
        log.info("All images already scored")
        return 0

    # Resolve the detector backend once, up front, before spawning workers —
    # avoids every thread racing to download the model simultaneously.
    backend = _resolve_backend()

    if workers is None:
        workers = max(1, (os.cpu_count() or 4))

    log.info(f"Scoring {len(unscored)} images (genre={genre}, workers={workers}, face_backend={backend})")
    scored      = 0
    total_faces = 0
    lock        = threading.Lock()

    def _score_one(img_row):
        return img_row, score_image(img_row["preview_path"], genre=genre,
                                    weights=weights)

    with ThreadPoolExecutor(max_workers=workers) as pool:
        futures = {pool.submit(_score_one, img): img for img in unscored}
        for future in as_completed(futures):
            try:
                img_row, result = future.result()
                if result:
                    with lock:
                        db.upsert_score(img_row["id"], result)
                        scored      += 1
                        total_faces += result.get("face_count", 0)
                    if progress_callback:
                        progress_callback(scored, len(unscored), img_row["filename"])
            except Exception as e:
                log.error(f"Score worker failed: {e}")

    if genre in FACE_EXPECTED_GENRES and total_faces == 0:
        log.warning(
            f"No faces detected across {scored} images (genre='{genre}'). "
            f"Backend used: {backend}. If this is unexpected, check that "
            f"images contain visible faces and consider running "
            f"'kehpt setup' to ensure the MediaPipe model is downloaded."
        )

    return scored
