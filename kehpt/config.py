"""
config.py — Optional user config with environment-variable overrides.

Defaults for `kehpt cull` can be stored in ~/.kehpt/config.json:

    {
      "genre": "wedding",
      "target": 20,
      "workers": 8,
      "score_workers": 8,
      "phash_threshold": 12,
      "timestamp_window": 3.0,
      "maybe_margin": 0.05
    }

Precedence (highest first):  command-line flag  >  environment variable
>  config file  >  built-in default.

Environment variables use the KEHPT_ prefix, e.g. KEHPT_GENRE=portrait,
KEHPT_TARGET=30. KEHPT_CONFIG points at an alternative config file.
"""

import json
import logging
import os
from pathlib import Path
from typing import Any, Dict

log = logging.getLogger("kehpt.config")

# key -> (python type, valid choices or None)
SCHEMA = {
    "genre":            (str,   {"general", "wedding", "portrait", "event",
                                 "sport", "landscape", "documentary"}),
    "target":           (float, None),
    "count":            (int,   None),
    "workers":          (int,   None),
    "score_workers":    (int,   None),
    "phash_threshold":  (int,   None),
    "timestamp_window": (float, None),
    "maybe_margin":     (float, None),
    "taste_weight":     (float, None),
}


def config_path() -> Path:
    override = os.environ.get("KEHPT_CONFIG")
    return Path(override) if override else Path.home() / ".kehpt" / "config.json"


def _coerce(key: str, value: Any):
    typ, choices = SCHEMA[key]
    coerced = typ(value)
    if choices is not None and coerced not in choices:
        raise ValueError(f"{key} must be one of {sorted(choices)}, got {coerced!r}")
    return coerced


def load_config() -> Dict[str, Any]:
    """Return the effective settings from file + environment (no CLI flags).

    Invalid or unknown entries are skipped with a warning rather than
    stopping the run.
    """
    merged: Dict[str, Any] = {}

    path = config_path()
    if path.exists():
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
            if not isinstance(data, dict):
                raise ValueError("top level must be a JSON object")
        except (OSError, ValueError) as e:
            log.warning(f"Ignoring unreadable config {path}: {e}")
            data = {}
        for key, value in data.items():
            if key not in SCHEMA:
                log.warning(f"Unknown config key ignored: {key}")
                continue
            try:
                merged[key] = _coerce(key, value)
            except (TypeError, ValueError) as e:
                log.warning(f"Bad config value for {key}: {e}")

    for key in SCHEMA:
        raw = os.environ.get(f"KEHPT_{key.upper()}")
        if raw is None or raw == "":
            continue
        try:
            merged[key] = _coerce(key, raw)
        except (TypeError, ValueError) as e:
            log.warning(f"Bad KEHPT_{key.upper()} value ignored: {e}")

    return merged


def cull_default_map() -> Dict[str, Any]:
    """Settings shaped for click's `default_map` on the `cull` command."""
    cfg = load_config()
    mapping = {}
    for key in ("genre", "target", "count", "workers", "score_workers",
                "phash_threshold", "timestamp_window", "maybe_margin",
                "taste_weight"):
        if key in cfg:
            mapping[key] = cfg[key]
    return mapping
