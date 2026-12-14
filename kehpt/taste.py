"""
taste.py — Phase 2 learned taste model from photographer review calls.

Learns a transparent, inspectable preference model from the keep/reject calls
and star ratings you make in `kehpt review` (stored in `corrections` and
`selections`). Everything runs locally on your machine:

  - Feature extraction combines IQA sub-scores, EXIF context, and lightweight
    visual descriptors from the preview image (centre-vs-edge sharpness,
    contrast, dynamic range, saturation, warmth, and tonal distribution).
  - When `onnxruntime` and a local ONNX visual embedder model are present
    (`KEHPT_EMBEDDER_ONNX` or `~/.kehpt/models/visual_embedder.onnx`), its
    L2-normalised embedding is appended to the feature vector.
  - Training fits an L2-regularised logistic regression model using
    `scikit-learn` when installed (`pip install 'kehpt[phase2]'`), or a
    mathematically equivalent `scipy` solver otherwise.
  - Because features are standardised and the model is linear in feature
    space, every prediction can be explained in plain English — no black box.
"""

import hashlib
import json
import logging
import math
import os
import threading
import time
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple

import cv2
import numpy as np
from PIL import Image

log = logging.getLogger("kehpt.taste")

MODEL_VERSION = 1
PROJECT_TASTE_FILE = ".kehpt_taste.json"
DEFAULT_TASTE_WEIGHT = 0.30
MIN_HUMAN_CALLS = 6
DEFAULT_ONNX_FILENAME = "visual_embedder.onnx"

# Ordered (name, positive_phrase, negative_phrase) for core features.
CORE_FEATURES: Tuple[Tuple[str, str, str], ...] = (
    ("sharpness", "higher global sharpness", "lower global sharpness"),
    ("exposure", "better overall exposure", "more off-center exposure"),
    ("expression", "stronger smile / expression", "more neutral expression"),
    ("blink_flag", "blinks (rarely preferred)", "clean open eyes (no blink)"),
    ("has_faces", "frames containing people", "frames without faces"),
    ("face_count_norm", "larger group / multi-face shots", "fewer faces in frame"),
    ("mean_luminance_norm", "brighter overall exposures", "darker / moodier exposures"),
    ("highlight_clip_norm", "brighter / clipped highlights", "protected highlights (low clipping)"),
    ("shadow_clip_norm", "deeper crushed shadows", "retained shadow detail"),
    ("min_ear_norm", "wider-open eyes", "softer / narrowed eyes"),
    ("log_iso_norm", "higher-ISO / grainier shots", "cleaner lower-ISO shots"),
    ("focal_norm", "longer telephoto focal lengths", "wider focal lengths"),
    ("aperture_norm", "narrower apertures (deeper focus)", "wider apertures (shallower DoF)"),
    ("center_sharpness_ratio", "sharper center subject vs background", "even sharpness across the frame"),
    ("contrast", "higher tonal contrast", "softer / flatter contrast"),
    ("dynamic_range", "wider tonal dynamic range", "compressed tonal range"),
    ("saturation_mean", "richer colour saturation", "more muted colours"),
    ("saturation_std", "varied / punchy colour accents", "uniform colour palette"),
    ("warmth", "warmer colour balance", "cooler colour balance"),
    ("center_brightness", "brighter frame center", "darker frame center"),
    ("edge_brightness", "brighter outer edges", "darker edges / natural vignette"),
    ("dark_fraction", "moodier dark tones", "fewer deep shadows"),
    ("bright_fraction", "high-key bright areas", "fewer bright highlights"),
    ("aspect_landscape", "horizontal (landscape) framing", "vertical (portrait) framing"),
)
CORE_FEATURE_NAMES: List[str] = [f[0] for f in CORE_FEATURES]
_FEATURE_DESCRIPTIONS: Dict[str, Tuple[str, str]] = {
    name: (pos, neg) for name, pos, neg in CORE_FEATURES
}

_NEUTRAL_VISUAL = {
    "center_sharpness_ratio": 0.5,
    "contrast": 0.35,
    "dynamic_range": 0.5,
    "saturation_mean": 0.35,
    "saturation_std": 0.2,
    "warmth": 0.5,
    "center_brightness": 0.5,
    "edge_brightness": 0.5,
    "dark_fraction": 0.1,
    "bright_fraction": 0.1,
    "aspect_landscape": 1.0,
}

_onnx_lock = threading.Lock()
_onnx_sessions: Dict[str, Any] = {}


class TasteError(ValueError):
    """Taste model is missing, unreadable, incompatible, or lacks data."""


def taste_model_path() -> Path:
    """Return path to the user's global learned taste model."""
    override = os.environ.get("KEHPT_TASTE_MODEL", "").strip()
    return Path(override) if override else Path.home() / ".kehpt" / "taste_model.json"


def project_taste_path(project_dir) -> Path:
    return Path(project_dir) / PROJECT_TASTE_FILE


def resolve_onnx_embedder_path(explicit: Optional[Path] = None) -> Optional[Path]:
    """Locate an optional ONNX visual embedder model if one exists on disk."""
    if explicit is not None:
        p = Path(explicit)
        if not p.exists():
            raise TasteError(f"ONNX embedder not found: {p}")
        return p
    env = os.environ.get("KEHPT_EMBEDDER_ONNX", "").strip()
    if env:
        p = Path(env)
        if not p.exists():
            raise TasteError(f"KEHPT_EMBEDDER_ONNX not found: {p}")
        return p
    from .models import MODEL_DIR
    default = MODEL_DIR / DEFAULT_ONNX_FILENAME
    return default if default.exists() else None


def _get_onnx_session(model_file: Path):
    key = str(model_file.resolve())
    with _onnx_lock:
        if key in _onnx_sessions:
            return _onnx_sessions[key]
        try:
            import onnxruntime as ort
        except ImportError as e:
            raise TasteError(
                "onnxruntime is required for ONNX visual embeddings. "
                "Install it with: pip install 'kehpt[phase2]'"
            ) from e
        sess = ort.InferenceSession(key, providers=["CPUExecutionProvider"])
        _onnx_sessions[key] = sess
        return sess


def extract_onnx_embedding(preview_path: Optional[str],
                           onnx_path: Optional[Path] = None) -> Optional[List[float]]:
    """Run an optional local ONNX visual embedder on `preview_path`."""
    model_file = resolve_onnx_embedder_path(onnx_path)
    if model_file is None or not preview_path:
        return None
    path = Path(preview_path)
    if not path.exists():
        return None

    sess = _get_onnx_session(model_file)
    inp = sess.get_inputs()[0]
    shape = inp.shape

    # Detect NCHW vs NHWC from input shape; default spatial size to 224x224.
    nchw = len(shape) == 4 and (shape[1] == 3 or (shape[3] != 3 and shape[1] in (3, "C", None)))
    if len(shape) == 4:
        h_dim = shape[2] if nchw else shape[1]
        w_dim = shape[3] if nchw else shape[2]
        h = int(h_dim) if isinstance(h_dim, int) and h_dim > 0 else 224
        w = int(w_dim) if isinstance(w_dim, int) and w_dim > 0 else 224
    else:
        h, w = 224, 224

    img = Image.open(str(path)).convert("RGB").resize((w, h), Image.BILINEAR)
    arr = np.asarray(img, dtype=np.float32) / 255.0
    if nchw:
        arr = np.transpose(arr, (2, 0, 1))
    tensor = np.expand_dims(arr, axis=0)

    outputs = sess.run(None, {inp.name: tensor})
    vec = np.asarray(outputs[0], dtype=np.float32).reshape(-1)
    norm = float(np.linalg.norm(vec))
    if norm > 1e-8:
        vec = vec / norm
    return [round(float(v), 6) for v in vec]


def _visual_features(preview_path: Optional[str]) -> Dict[str, float]:
    """Extract fast visual descriptors from `preview_path` (or neutral defaults)."""
    if not preview_path:
        return dict(_NEUTRAL_VISUAL)
    path = Path(preview_path)
    if not path.exists():
        return dict(_NEUTRAL_VISUAL)

    try:
        with Image.open(str(path)) as raw:
            orig_w, orig_h = raw.size
            img = raw.convert("RGB")
            if max(orig_w, orig_h) > 128:
                scale = 128.0 / max(orig_w, orig_h)
                img = img.resize(
                    (max(8, int(orig_w * scale)), max(8, int(orig_h * scale))),
                    Image.BILINEAR,
                )
            rgb = np.asarray(img, dtype=np.uint8)
    except Exception as e:
        log.debug(f"Preview visual feature extraction failed for {path}: {e}")
        return dict(_NEUTRAL_VISUAL)

    h, w = rgb.shape[:2]
    grey = cv2.cvtColor(rgb, cv2.COLOR_RGB2GRAY)
    hsv = cv2.cvtColor(rgb, cv2.COLOR_RGB2HSV)

    y0, y1 = h // 4, max(h // 4 + 1, 3 * h // 4)
    x0, x1 = w // 4, max(w // 4 + 1, 3 * w // 4)
    center_grey = grey[y0:y1, x0:x1]

    lap_full = float(np.var(cv2.Laplacian(grey, cv2.CV_32F)))
    lap_center = float(np.var(cv2.Laplacian(center_grey, cv2.CV_32F)))
    if lap_full <= 1e-6 and lap_center <= 1e-6:
        center_ratio = 0.5
    else:
        raw_ratio = lap_center / (lap_full + 1e-6)
        center_ratio = raw_ratio / (1.0 + raw_ratio)

    mask = np.ones((h, w), dtype=bool)
    mask[y0:y1, x0:x1] = False
    edge_pixels = grey[mask]
    edge_bright = float(np.mean(edge_pixels)) / 255.0 if edge_pixels.size else float(np.mean(grey)) / 255.0

    p05, p95 = np.percentile(grey, [5, 95])
    warmth = (float(np.mean(rgb[:, :, 0])) - float(np.mean(rgb[:, :, 2]))) / 255.0 + 0.5

    return {
        "center_sharpness_ratio": round(float(np.clip(center_ratio, 0.0, 1.0)), 6),
        "contrast": round(min(1.0, float(np.std(grey)) / 128.0), 6),
        "dynamic_range": round(float(np.clip((p95 - p05) / 255.0, 0.0, 1.0)), 6),
        "saturation_mean": round(float(np.mean(hsv[:, :, 1])) / 255.0, 6),
        "saturation_std": round(min(1.0, float(np.std(hsv[:, :, 1])) / 128.0), 6),
        "warmth": round(float(np.clip(warmth, 0.0, 1.0)), 6),
        "center_brightness": round(float(np.mean(center_grey)) / 255.0, 6),
        "edge_brightness": round(float(np.clip(edge_bright, 0.0, 1.0)), 6),
        "dark_fraction": round(float(np.mean(grey < 40)), 6),
        "bright_fraction": round(float(np.mean(grey > 215)), 6),
        "aspect_landscape": 1.0 if orig_w >= orig_h else 0.0,
    }


def _safe_float(val, default: float) -> float:
    if val is None:
        return default
    try:
        f = float(val)
        return f if math.isfinite(f) else default
    except (TypeError, ValueError):
        return default


def extract_features(row: Any, preview_path: Optional[str] = None,
                     onnx_path: Optional[Path] = None,
                     include_onnx: bool = True) -> List[float]:
    """Build the fixed-order feature vector for a scored image row.

    `row` may be a `sqlite3.Row` or dict containing score and optional EXIF
    fields (`sharpness`, `exposure`, `expression`, `blink_flag`, `face_count`,
    `mean_luminance`, `highlight_clip`, `shadow_clip`, `min_ear`, `iso`,
    `focal_mm`, `aperture`, `preview_path`).
    """
    r = dict(row)
    p_path = preview_path if preview_path is not None else r.get("preview_path")
    vis = _visual_features(p_path)

    face_count = _safe_float(r.get("face_count"), 0.0)
    iso = _safe_float(r.get("iso"), 0.0)
    focal = _safe_float(r.get("focal_mm"), 0.0)
    aperture = _safe_float(r.get("aperture"), 0.0)
    min_ear = r.get("min_ear")

    log_iso = (
        min(1.0, max(0.0, math.log2(max(iso, 50.0) / 50.0) / 10.0))
        if iso > 0 else 0.3
    )

    core = [
        float(np.clip(_safe_float(r.get("sharpness"), 0.5), 0.0, 1.0)),
        float(np.clip(_safe_float(r.get("exposure"), 0.5), 0.0, 1.0)),
        float(np.clip(_safe_float(r.get("expression"), 0.0), 0.0, 1.0)),
        1.0 if r.get("blink_flag") else 0.0,
        1.0 if face_count > 0 else 0.0,
        min(1.0, max(0.0, face_count / 5.0)),
        float(np.clip(_safe_float(r.get("mean_luminance"), 128.0) / 255.0, 0.0, 1.0)),
        min(1.0, max(0.0, _safe_float(r.get("highlight_clip"), 0.0) * 20.0)),
        min(1.0, max(0.0, _safe_float(r.get("shadow_clip"), 0.0) * 20.0)),
        min(1.0, max(0.0, _safe_float(min_ear, 0.25) / 0.5)) if min_ear is not None else 0.5,
        round(log_iso, 6),
        min(1.0, max(0.0, focal / 200.0)) if focal > 0 else 0.25,
        min(1.0, max(0.0, aperture / 16.0)) if aperture > 0 else 0.25,
        vis["center_sharpness_ratio"],
        vis["contrast"],
        vis["dynamic_range"],
        vis["saturation_mean"],
        vis["saturation_std"],
        vis["warmth"],
        vis["center_brightness"],
        vis["edge_brightness"],
        vis["dark_fraction"],
        vis["bright_fraction"],
        vis["aspect_landscape"],
    ]

    if include_onnx:
        onnx_vec = extract_onnx_embedding(p_path, onnx_path=onnx_path)
        if onnx_vec:
            core.extend(onnx_vec)

    return [round(float(v), 6) for v in core]


def extract_features_for_image(db, image_id: int,
                               onnx_path: Optional[Path] = None) -> Optional[List[float]]:
    """Fetch image + score row from `db` and return its feature vector."""
    row = db.conn.execute("""
        SELECT i.id, i.path, i.preview_path, i.iso, i.focal_mm, i.aperture,
               sc.sharpness, sc.exposure, sc.expression, sc.blink_flag,
               sc.face_count, sc.mean_luminance, sc.highlight_clip,
               sc.shadow_clip, sc.min_ear
        FROM images i
        LEFT JOIN scores sc ON sc.image_id = i.id
        WHERE i.id = ?
    """, (image_id,)).fetchone()
    if not row:
        return None
    return extract_features(row, onnx_path=onnx_path)


# ── Training data collection ──────────────────────────────────────────────────

_TRAIN_SQL = """
    SELECT i.id, i.path, i.filename, i.preview_path, i.iso, i.focal_mm, i.aperture,
           sel.selected, sel.human_override, sel.star,
           sc.sharpness, sc.exposure, sc.expression, sc.blink_flag,
           sc.face_count, sc.mean_luminance, sc.highlight_clip,
           sc.shadow_clip, sc.min_ear, sc.composite,
           (SELECT c.embedding_json FROM corrections c
             WHERE c.image_id = i.id AND c.embedding_json IS NOT NULL
             ORDER BY c.id DESC LIMIT 1) AS saved_embedding
    FROM images i
    JOIN selections sel ON sel.image_id = i.id
    JOIN scores sc ON sc.image_id = i.id
    ORDER BY i.id ASC
"""


def _parse_saved_embedding(raw: Optional[str], expected_len: int) -> Optional[List[float]]:
    if not raw:
        return None
    try:
        vec = json.loads(raw)
        if (isinstance(vec, list) and len(vec) == expected_len
                and all(isinstance(v, (int, float)) and not isinstance(v, bool)
                        and math.isfinite(float(v)) for v in vec)):
            return [float(v) for v in vec]
    except (ValueError, TypeError):
        pass
    return None


def collect_training_samples(db, project_dir: Optional[Path] = None,
                             onnx_path: Optional[Path] = None
                             ) -> Tuple[List[Dict], Dict[str, int]]:
    """Collect labeled samples from a project database.

    Human review decisions (`human_override = 1`) carry weight 1.0 (or 1.2 for
    4-5 star keeps). If all human calls fall into a single class (for example,
    only rejecting poor AI picks), untouched opposite-class frames from the
    same shoot are added at reduced weight (0.4) so binary training still works.
    """
    proj_tag = str(Path(project_dir).resolve()) if project_dir else str(db.project_dir.resolve())
    rows = db.conn.execute(_TRAIN_SQL).fetchall()

    # Determine expected feature dimension (24 core + optional ONNX dim).
    expected_len = len(CORE_FEATURE_NAMES)
    onnx_file = resolve_onnx_embedder_path(onnx_path)
    if onnx_file is not None:
        for r in rows:
            if r["preview_path"] and Path(r["preview_path"]).exists():
                probe = extract_onnx_embedding(r["preview_path"], onnx_path=onnx_file)
                if probe:
                    expected_len += len(probe)
                break

    human_samples: List[Dict] = []
    untouched_keeps: List[Dict] = []
    untouched_rejects: List[Dict] = []

    def _row_sample(r, weight: float) -> Dict:
        feats = _parse_saved_embedding(r["saved_embedding"], expected_len)
        if feats is None:
            feats = extract_features(r, onnx_path=onnx_file, include_onnx=onnx_file is not None)
        return {
            "key": f"{proj_tag}::{r['path']}",
            "label": 1 if r["selected"] else 0,
            "weight": weight,
            "features": feats,
            "composite": float(r["composite"] or 0.0),
        }

    for r in rows:
        if r["human_override"]:
            star = r["star"] or 0
            w = 1.2 if (r["selected"] and star >= 4) else 1.0
            human_samples.append(_row_sample(r, w))
        elif r["selected"]:
            untouched_keeps.append(r)
        else:
            untouched_rejects.append(r)

    n_human = len(human_samples)
    pos_human = sum(1 for s in human_samples if s["label"] == 1)
    neg_human = n_human - pos_human

    baseline_samples: List[Dict] = []
    if n_human > 0 and (pos_human == 0 or neg_human == 0):
        cap = min(max(n_human, 4), 10)
        if pos_human == 0 and untouched_keeps:
            # Highest-scoring untouched AI keeps serve as weak positive priors.
            pool = sorted(untouched_keeps, key=lambda r: float(r["composite"] or 0.0), reverse=True)
            baseline_samples = [_row_sample(r, 0.4) for r in pool[:cap]]
        elif neg_human == 0 and untouched_rejects:
            # Lowest-scoring untouched AI rejects serve as weak negative priors.
            pool = sorted(untouched_rejects, key=lambda r: float(r["composite"] or 0.0))
            baseline_samples = [_row_sample(r, 0.4) for r in pool[:cap]]

    for s in human_samples + baseline_samples:
        s.pop("composite", None)

    samples = human_samples + baseline_samples
    meta = {
        "human_samples": n_human,
        "baseline_samples": len(baseline_samples),
        "onnx_dim": max(0, expected_len - len(CORE_FEATURE_NAMES)),
    }
    return samples, meta


# ── Model fitting & persistence ───────────────────────────────────────────────

def _try_sklearn():
    try:
        from sklearn.linear_model import LogisticRegression
        return LogisticRegression
    except ImportError:
        return None


def _fit_logistic(Xs: np.ndarray, y: np.ndarray, weights: np.ndarray
                  ) -> Tuple[np.ndarray, float, str]:
    """Fit L2-regularised logistic regression with balanced class weights."""
    LogisticRegression = _try_sklearn()
    if LogisticRegression is not None:
        clf = LogisticRegression(
            class_weight="balanced", max_iter=1000, random_state=42
        )
        clf.fit(Xs, y, sample_weight=weights)
        return clf.coef_[0].astype(float), float(clf.intercept_[0]), "sklearn"

    # Scipy fallback when `scikit-learn` (phase2 extra) is not installed.
    from scipy.optimize import minimize

    n, d = Xs.shape
    n_pos = float(np.sum(weights[y == 1]))
    n_neg = float(np.sum(weights[y == 0]))
    total_w = n_pos + n_neg
    bal = np.where(y == 1, total_w / (2.0 * max(n_pos, 1e-6)),
                   total_w / (2.0 * max(n_neg, 1e-6)))
    sw = weights * bal

    C = 1.0
    reg = 1.0 / (2.0 * C)

    def _loss_and_grad(params):
        w_vec = params[:d]
        b = params[d]
        z = np.clip(Xs @ w_vec + b, -30.0, 30.0)
        p = 1.0 / (1.0 + np.exp(-z))
        loss = -np.sum(sw * (y * np.log(p + 1e-12) + (1.0 - y) * np.log(1.0 - p + 1e-12)))
        loss += reg * float(np.dot(w_vec, w_vec))
        err = sw * (p - y)
        grad_w = Xs.T @ err + (2.0 * reg) * w_vec
        grad_b = float(np.sum(err))
        return float(loss), np.concatenate([grad_w, [grad_b]])

    res = minimize(_loss_and_grad, np.zeros(d + 1, dtype=float),
                   jac=True, method="L-BFGS-B", options={"maxiter": 500})
    return res.x[:d].astype(float), float(res.x[d]), "scipy"


def _standardise_and_fit(X: np.ndarray, y: np.ndarray, w: np.ndarray):
    mean = np.mean(X, axis=0)
    scale = np.std(X, axis=0)
    scale = np.where(scale < 1e-6, 1.0, scale)
    Xs = (X - mean) / scale
    coef, intercept, backend = _fit_logistic(Xs, y, w)
    return mean, scale, coef, intercept, backend


def _predict_probs_matrix(X: np.ndarray, mean: np.ndarray, scale: np.ndarray,
                          coef: np.ndarray, intercept: float) -> np.ndarray:
    Xs = (X - mean) / scale
    z = np.clip(Xs @ coef + intercept, -30.0, 30.0)
    return 1.0 / (1.0 + np.exp(-z))


def _cross_val_accuracy(X: np.ndarray, y: np.ndarray, w: np.ndarray) -> Optional[float]:
    pos_idx = np.where(y == 1)[0]
    neg_idx = np.where(y == 0)[0]
    k = min(5, len(pos_idx), len(neg_idx))
    if k < 2 or len(y) < 6:
        return None

    folds = np.zeros(len(y), dtype=int)
    for rank, idx in enumerate(pos_idx):
        folds[idx] = rank % k
    for rank, idx in enumerate(neg_idx):
        folds[idx] = rank % k

    correct = 0
    for fold in range(k):
        train_mask = folds != fold
        test_mask = folds == fold
        mean, scale, coef, intercept, _ = _standardise_and_fit(
            X[train_mask], y[train_mask], w[train_mask]
        )
        probs = _predict_probs_matrix(X[test_mask], mean, scale, coef, intercept)
        preds = (probs >= 0.5).astype(int)
        correct += int(np.sum(preds == y[test_mask]))
    return round(correct / len(y), 4)


def train_model(samples: List[Dict], human_count: int, baseline_count: int = 0,
                onnx_dim: int = 0, existing: Optional[Dict] = None,
                fresh: bool = False) -> Dict:
    """Fit a taste model from `samples` (optionally merging with `existing`)."""
    merged_by_key: Dict[str, Dict] = {}
    if existing and not fresh:
        existing_onnx = int(existing.get("onnx_dim", 0))
        if existing_onnx != onnx_dim:
            raise TasteError(
                f"Existing model has onnx_dim={existing_onnx}, current data has "
                f"onnx_dim={onnx_dim}. Re-run with --fresh to rebuild."
            )
        for s in existing.get("samples", []):
            merged_by_key[s["key"]] = s
    for s in samples:
        merged_by_key[s["key"]] = s

    merged = list(merged_by_key.values())
    if not merged:
        raise TasteError(
            f"No review calls found yet. Review at least {MIN_HUMAN_CALLS} frames "
            f"in `kehpt review` first."
        )

    # Count distinct human samples if merging with an existing model.
    total_human = sum(1 for s in merged if float(s.get("weight", 1.0)) >= 0.9)
    total_human = max(total_human, human_count)
    if total_human < MIN_HUMAN_CALLS:
        raise TasteError(
            f"Need at least {MIN_HUMAN_CALLS} review calls to train a reliable "
            f"taste model (found {total_human}). Review more frames in `kehpt review`."
        )

    X = np.array([s["features"] for s in merged], dtype=float)
    y = np.array([1 if s["label"] else 0 for s in merged], dtype=int)
    w = np.array([float(s.get("weight", 1.0)) for s in merged], dtype=float)

    positives = int(np.sum(y == 1))
    negatives = int(np.sum(y == 0))
    if positives == 0 or negatives == 0:
        raise TasteError(
            "Need both kept and rejected frames to train a taste model "
            f"(found {positives} kept, {negatives} rejected)."
        )

    mean, scale, coef, intercept, backend = _standardise_and_fit(X, y, w)
    probs = _predict_probs_matrix(X, mean, scale, coef, intercept)
    train_acc = round(float(np.mean((probs >= 0.5).astype(int) == y)), 4)
    cv_acc = _cross_val_accuracy(X, y, w)

    feature_names = list(CORE_FEATURE_NAMES) + [f"onnx_{i}" for i in range(onnx_dim)]
    shoots = len({s["key"].split("::", 1)[0] for s in merged})

    return {
        "version": MODEL_VERSION,
        "trained_at": round(time.time(), 3),
        "backend": backend,
        "feature_names": feature_names,
        "onnx_dim": onnx_dim,
        "scaler_mean": [round(float(v), 6) for v in mean],
        "scaler_scale": [round(float(v), 6) for v in scale],
        "coef": [round(float(v), 6) for v in coef],
        "intercept": round(float(intercept), 6),
        "stats": {
            "samples": len(merged),
            "human_samples": total_human,
            "baseline_samples": len(merged) - total_human,
            "positives": positives,
            "negatives": negatives,
            "shoots": shoots,
            "train_accuracy": train_acc,
            "cv_accuracy": cv_acc,
        },
        "samples": merged,
    }


def validate_model(data: Any) -> Dict:
    """Validate a loaded taste model dict. Raises TasteError on invalid files."""
    if not isinstance(data, dict):
        raise TasteError("Taste model must be a JSON object")
    if data.get("version") != MODEL_VERSION:
        raise TasteError(f"Unsupported taste model version: {data.get('version')!r}")

    required_lists = ("feature_names", "scaler_mean", "scaler_scale", "coef")
    for key in required_lists:
        val = data.get(key)
        if not isinstance(val, list) or not val:
            raise TasteError(f"Taste model missing or empty '{key}'")

    dim = len(data["feature_names"])
    for key in ("scaler_mean", "scaler_scale", "coef"):
        vec = data[key]
        if len(vec) != dim:
            raise TasteError(f"Taste model '{key}' length ({len(vec)}) != feature count ({dim})")
        if not all(isinstance(v, (int, float)) and not isinstance(v, bool)
                   and math.isfinite(float(v)) for v in vec):
            raise TasteError(f"Taste model '{key}' contains invalid values")

    if any(float(s) <= 0 for s in data["scaler_scale"]):
        raise TasteError("Taste model 'scaler_scale' values must be > 0")

    intercept = data.get("intercept")
    if isinstance(intercept, bool) or not isinstance(intercept, (int, float)) or not math.isfinite(float(intercept)):
        raise TasteError("Taste model 'intercept' must be a finite number")

    return data


def load_model(path: Path) -> Dict:
    """Load and validate a taste model JSON file."""
    p = Path(path)
    if not p.exists():
        raise TasteError(f"Taste model not found: {p}")
    try:
        data = json.loads(p.read_text(encoding="utf-8"))
    except (OSError, ValueError) as e:
        raise TasteError(f"Taste model {p.name} can't be read: {e}") from e
    return validate_model(data)


def save_model(model: Dict, path: Path) -> Path:
    validate_model(model)
    p = Path(path)
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(json.dumps(model, indent=2) + "\n", encoding="utf-8")
    return p


def remove_model(path: Path) -> bool:
    p = Path(path)
    if p.exists():
        p.unlink()
        return True
    return False


# ── Prediction, blending & explanation ────────────────────────────────────────

def predict_proba(model: Dict, features: List[float]) -> float:
    """Return learned keep probability in [0, 1] for one feature vector."""
    dim = len(model["feature_names"])
    if len(features) != dim:
        raise TasteError(
            f"Feature dimension mismatch: model expects {dim}, got {len(features)}."
        )
    x = np.asarray(features, dtype=float)
    mean = np.asarray(model["scaler_mean"], dtype=float)
    scale = np.asarray(model["scaler_scale"], dtype=float)
    coef = np.asarray(model["coef"], dtype=float)
    z = float(np.clip(np.dot((x - mean) / scale, coef) + float(model["intercept"]), -30.0, 30.0))
    return round(1.0 / (1.0 + math.exp(-z)), 4)


def blend_composite(iqa_composite: float, taste_prob: float,
                    taste_weight: float = DEFAULT_TASTE_WEIGHT) -> float:
    """Blend rule-based IQA composite with the learned taste probability."""
    w = min(1.0, max(0.0, float(taste_weight)))
    blended = (1.0 - w) * float(iqa_composite) + w * float(taste_prob)
    return round(min(1.0, max(0.0, blended)), 4)


def explain_model(model: Dict, top_n: int = 5) -> List[Dict]:
    """Return the strongest learned feature signals in plain English."""
    names = model["feature_names"]
    coefs = model["coef"]
    ranked = sorted(zip(names, coefs), key=lambda pair: abs(pair[1]), reverse=True)
    signals = []
    for name, c in ranked[:top_n]:
        if abs(c) < 1e-4:
            continue
        pos, neg = _FEATURE_DESCRIPTIONS.get(
            name, (f"higher {name}", f"lower {name}")
        )
        signals.append({
            "feature": name,
            "coef": round(float(c), 4),
            "direction": "keep" if c > 0 else "reject",
            "summary": pos if c > 0 else neg,
        })
    return signals


# ── Pipeline resolution & DB re-scoring ───────────────────────────────────────

def validate_taste_weight(weight: Optional[float]) -> Optional[float]:
    if weight is None:
        return None
    if isinstance(weight, bool) or not isinstance(weight, (int, float)):
        raise TasteError(f"taste_weight must be a number, got {weight!r}")
    w = float(weight)
    if not 0.0 <= w <= 1.0:
        raise TasteError(f"taste_weight must be between 0 and 1, got {weight}")
    return round(w, 4)


def resolve_taste_model(project_dir: Path, use_taste: Optional[bool] = None,
                        taste_weight: Optional[float] = None,
                        model_path: Optional[Path] = None
                        ) -> Tuple[Optional[Dict], float, str]:
    """Resolve which taste model (if any) and weight apply to `project_dir`.

    Returns `(model_or_None, effective_weight, source_label)`.
    - `use_taste=False` or `taste_weight == 0` disables taste even if `.kehpt_taste.json` exists.
    - Otherwise `.kehpt_taste.json` in `project_dir` activates automatically.
    - `use_taste=True` (or `taste_weight > 0`) uses `model_path` or the global model.
    """
    w = validate_taste_weight(taste_weight)
    if use_taste is False or w == 0.0:
        return None, 0.0, "disabled"

    proj_file = project_taste_path(project_dir)
    if model_path is not None:
        model = load_model(Path(model_path))
        eff_w = w if w is not None else float(model.get("taste_weight", DEFAULT_TASTE_WEIGHT))
        return model, eff_w, str(model_path)

    if proj_file.exists():
        model = load_model(proj_file)
        eff_w = w if w is not None else float(model.get("taste_weight", DEFAULT_TASTE_WEIGHT))
        return model, eff_w, PROJECT_TASTE_FILE

    if use_taste or (w is not None and w > 0.0):
        g_path = taste_model_path()
        if not g_path.exists():
            raise TasteError(
                f"No trained taste model found at {g_path}. "
                f"Review frames in `kehpt review` and run `kehpt taste train <shoot>` first."
            )
        model = load_model(g_path)
        eff_w = w if w is not None else float(model.get("taste_weight", DEFAULT_TASTE_WEIGHT))
        return model, eff_w, "global"

    return None, 0.0, "none"


def taste_signature(model: Optional[Dict], taste_weight: float) -> str:
    """Stable hash representing the active taste model and blend weight."""
    if model is None or taste_weight <= 0.0:
        return ""
    payload = json.dumps({
        "version": model["version"],
        "trained_at": model.get("trained_at"),
        "coef": model["coef"],
        "intercept": model["intercept"],
        "onnx_dim": model.get("onnx_dim", 0),
        "weight": round(float(taste_weight), 4),
    }, sort_keys=True)
    return hashlib.sha256(payload.encode("utf-8")).hexdigest()[:16]


def apply_taste_to_db(db, model: Optional[Dict], genre: str,
                      overrides: Optional[Dict[str, float]],
                      taste_weight: float) -> int:
    """Compute/update `taste_score` and blended `composite` for all scored frames.

    If `model` is None (or `taste_weight == 0`), clears `taste_score` and
    restores pure rule-based IQA composites.
    """
    from .scoring import compute_composite
    from .weights import effective_weights

    weights = effective_weights(genre, overrides)
    rows = db.conn.execute("""
        SELECT i.id, i.path, i.preview_path, i.iso, i.focal_mm, i.aperture,
               sc.sharpness, sc.exposure, sc.expression, sc.blink_flag,
               sc.face_count, sc.mean_luminance, sc.highlight_clip,
               sc.shadow_clip, sc.min_ear, sc.composite, sc.taste_score
        FROM images i
        JOIN scores sc ON sc.image_id = i.id
    """).fetchall()

    onnx_file = None
    if model and int(model.get("onnx_dim", 0)) > 0:
        onnx_file = resolve_onnx_embedder_path()
        if onnx_file is None:
            raise TasteError(
                "This taste model was trained with ONNX visual embeddings, "
                "but no ONNX embedder was found (set KEHPT_EMBEDDER_ONNX)."
            )

    changed = 0
    for r in rows:
        if r["sharpness"] is None or r["exposure"] is None:
            continue
        base = compute_composite(
            r["sharpness"], r["exposure"], r["blink_flag"] or 0,
            r["expression"] or 0.0, weights=weights,
        )
        if model is not None and taste_weight > 0.0:
            feats = extract_features(r, onnx_path=onnx_file,
                                     include_onnx=bool(model.get("onnx_dim", 0)))
            t_prob = predict_proba(model, feats)
            new_comp = blend_composite(base, t_prob, taste_weight)
        else:
            t_prob = None
            new_comp = base

        old_comp = r["composite"]
        old_t = r["taste_score"]
        comp_changed = old_comp is None or abs(new_comp - old_comp) > 1e-9
        taste_changed = (t_prob is None) != (old_t is None) or (
            t_prob is not None and old_t is not None and abs(t_prob - old_t) > 1e-9
        )
        if comp_changed or taste_changed:
            db.conn.execute(
                "UPDATE scores SET taste_score=?, composite=? WHERE image_id=?",
                (t_prob, new_comp, r["id"]),
            )
            changed += 1

    db.conn.commit()
    return changed


def train_from_directories(directories: List[Path], fresh: bool = False,
                           project_local: bool = False,
                           out_path: Optional[Path] = None,
                           onnx_path: Optional[Path] = None,
                           taste_weight: Optional[float] = None) -> Tuple[Dict, Path]:
    """Collect review calls from `directories`, fit the model, and save it."""
    from .db import ProjectDB

    all_samples: List[Dict] = []
    human_total = 0
    baseline_total = 0
    onnx_dim = 0

    for d in directories:
        db = ProjectDB(Path(d))
        with db.connect():
            if db.image_count() == 0:
                raise TasteError(f"No Kehpt project found in {d}. Run `kehpt cull` first.")
            samples, meta = collect_training_samples(db, project_dir=Path(d), onnx_path=onnx_path)
            if all_samples and meta["onnx_dim"] != onnx_dim:
                raise TasteError("Cannot mix projects with different ONNX embedding dimensions.")
            onnx_dim = meta["onnx_dim"]
            human_total += meta["human_samples"]
            baseline_total += meta["baseline_samples"]
            all_samples.extend(samples)

    if out_path is not None:
        target = Path(out_path)
    elif project_local:
        if len(directories) != 1:
            raise TasteError("--project can only be used with a single shoot directory.")
        target = project_taste_path(directories[0])
    else:
        target = taste_model_path()

    existing = None
    if not fresh and not project_local and target.exists():
        existing = load_model(target)

    model = train_model(
        all_samples, human_count=human_total, baseline_count=baseline_total,
        onnx_dim=onnx_dim, existing=existing, fresh=fresh,
    )
    if taste_weight is not None:
        w = validate_taste_weight(taste_weight)
        model["taste_weight"] = w

    save_model(model, target)
    return model, target


def preview_predictions(db, model: Dict, taste_weight: float = DEFAULT_TASTE_WEIGHT,
                        top_n: int = 10) -> Dict:
    """Non-mutating preview of taste probabilities vs stored IQA composites."""
    rows = db.conn.execute("""
        SELECT i.id, i.path, i.filename, i.preview_path, i.iso, i.focal_mm, i.aperture,
               sc.sharpness, sc.exposure, sc.expression, sc.blink_flag,
               sc.face_count, sc.mean_luminance, sc.highlight_clip,
               sc.shadow_clip, sc.min_ear, sc.composite,
               sel.selected, sel.human_override
        FROM images i
        JOIN scores sc ON sc.image_id = i.id
        LEFT JOIN selections sel ON sel.image_id = i.id
        ORDER BY sc.composite DESC, i.id ASC
    """).fetchall()

    onnx_file = None
    if int(model.get("onnx_dim", 0)) > 0:
        onnx_file = resolve_onnx_embedder_path()
        if onnx_file is None:
            raise TasteError("Model requires ONNX embedder (set KEHPT_EMBEDDER_ONNX).")

    scored_rows = []
    for r in rows:
        feats = extract_features(r, onnx_path=onnx_file,
                                 include_onnx=bool(model.get("onnx_dim", 0)))
        t_prob = predict_proba(model, feats)
        base = float(r["composite"] or 0.0)
        blended = blend_composite(base, t_prob, taste_weight)
        scored_rows.append({
            "id": r["id"],
            "filename": r["filename"],
            "composite": round(base, 4),
            "taste_score": t_prob,
            "blended": blended,
            "delta": round(blended - base, 4),
            "selected": bool(r["selected"]) if r["selected"] is not None else None,
            "human_override": bool(r["human_override"]) if r["human_override"] is not None else False,
        })

    by_taste = sorted(scored_rows, key=lambda x: x["taste_score"], reverse=True)
    by_lift = sorted(scored_rows, key=lambda x: x["delta"], reverse=True)
    by_drop = sorted(scored_rows, key=lambda x: x["delta"])

    return {
        "total": len(scored_rows),
        "taste_weight": taste_weight,
        "mean_taste": round(sum(x["taste_score"] for x in scored_rows) / len(scored_rows), 4) if scored_rows else None,
        "top_preferred": by_taste[:top_n],
        "biggest_lifts": by_lift[:top_n],
        "biggest_drops": by_drop[:top_n],
        "frames": scored_rows,
    }
