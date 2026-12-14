"""
weights.py — Per-project scoring weight overrides.

The genre decides the default weights (`GENRE_WEIGHTS` in scoring.py). A
project can override any of them with a `.kehpt_weights.json` file in the
shoot folder:

    {"sharpness": 0.30, "exposure": 0.30, "expression": 0.10,
     "blink_penalty": 0.20, "applied_at": 1765674000.0}

Every key is optional; a missing key keeps the genre's value. `applied_at`
is written by `kehpt insights --apply` and is only used to ignore calls you
made before the change when judging the next one.

Overrides change how frames are scored, never which files exist or what you
decided: your keep/reject calls and ratings are untouched.
"""

import json
import time
from pathlib import Path
from typing import Dict, Optional, Tuple

OVERRIDE_FILE = ".kehpt_weights.json"
WEIGHT_KEYS = ("sharpness", "exposure", "expression", "blink_penalty")
SCORE_KEYS = ("sharpness", "exposure", "expression")
STEP = 0.05          # how far one `--apply` moves a weight


class WeightsError(ValueError):
    """The override file is unreadable or holds an unusable value."""


def genre_weights(genre: str) -> Dict[str, float]:
    from .scoring import GENRE_WEIGHTS
    return dict(GENRE_WEIGHTS.get(genre, GENRE_WEIGHTS["general"]))


def validate(overrides: Dict[str, float], genre: str = "general") -> Dict[str, float]:
    """Check an override dict and return it cleaned. Raises WeightsError."""
    clean: Dict[str, float] = {}
    for key, value in overrides.items():
        if key not in WEIGHT_KEYS:
            raise WeightsError(
                f"unknown weight '{key}' (use: {', '.join(WEIGHT_KEYS)})")
        if isinstance(value, bool) or not isinstance(value, (int, float)):
            raise WeightsError(f"'{key}' must be a number, got {value!r}")
        if not 0.0 <= float(value) <= 1.0:
            raise WeightsError(f"'{key}' must be between 0 and 1, got {value}")
        clean[key] = round(float(value), 4)
    merged = {**genre_weights(genre), **clean}
    if sum(merged[k] for k in SCORE_KEYS) <= 0:
        raise WeightsError("sharpness, exposure and expression can't all be 0")
    return clean


def load_overrides(project_dir, genre: str = "general"
                   ) -> Tuple[Dict[str, float], Optional[float]]:
    """Read `.kehpt_weights.json`. Returns ({}, None) when there isn't one."""
    path = Path(project_dir) / OVERRIDE_FILE
    if not path.exists():
        return {}, None
    try:
        data = json.loads(path.read_text())
    except (OSError, ValueError) as e:
        raise WeightsError(f"{OVERRIDE_FILE} can't be read: {e}")
    if not isinstance(data, dict):
        raise WeightsError(f"{OVERRIDE_FILE} must hold a JSON object")
    applied_at = data.pop("applied_at", None)
    if applied_at is not None and (isinstance(applied_at, bool)
                                   or not isinstance(applied_at, (int, float))):
        raise WeightsError("'applied_at' must be a number")
    data.pop("based_on_genre", None)
    return validate(data, genre), applied_at


def effective_weights(genre: str, overrides: Optional[Dict[str, float]] = None
                      ) -> Dict[str, float]:
    return {**genre_weights(genre), **(overrides or {})}


def save_overrides(project_dir, weights: Dict[str, float], genre: str = "general"
                   ) -> float:
    """Write the override file. Returns the `applied_at` timestamp."""
    clean = validate({k: weights[k] for k in WEIGHT_KEYS if k in weights}, genre)
    applied_at = time.time()
    payload = {**clean, "based_on_genre": genre, "applied_at": applied_at}
    (Path(project_dir) / OVERRIDE_FILE).write_text(
        json.dumps(payload, indent=2) + "\n")
    return applied_at


def clear_overrides(project_dir) -> bool:
    """Delete the override file. Returns True if there was one."""
    path = Path(project_dir) / OVERRIDE_FILE
    if path.exists():
        path.unlink()
        return True
    return False


def signature(overrides: Dict[str, float]) -> str:
    """Stable text for 'which overrides were the scores computed with'."""
    return json.dumps(overrides, sort_keys=True) if overrides else ""


def recompute_composites(db, genre: str, overrides: Optional[Dict[str, float]]
                         ) -> int:
    """Recalculate every stored composite from the stored sub-scores.

    No image is reopened, so this is instant. Returns how many frames got a
    different composite than before.
    """
    from .scoring import compute_composite
    weights = effective_weights(genre, overrides)
    changed = 0
    rows = db.conn.execute(
        "SELECT image_id, sharpness, exposure, expression, blink_flag, composite "
        "FROM scores").fetchall()
    for r in rows:
        if r["sharpness"] is None or r["exposure"] is None:
            continue
        new = compute_composite(r["sharpness"], r["exposure"],
                                r["blink_flag"] or 0, r["expression"] or 0.0,
                                weights=weights)
        if r["composite"] is None or abs(new - r["composite"]) > 1e-9:
            db.conn.execute("UPDATE scores SET composite=? WHERE image_id=?",
                            (new, r["image_id"]))
            changed += 1
    db.conn.commit()
    return changed
