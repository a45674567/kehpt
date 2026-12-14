"""
models.py — Model file management for Kehpt.

Downloads and caches ML model files to ~/.kehpt/models/ on explicit setup.
All models are fetched once and reused across sessions.

Current models:
  face_landmarker.task  — MediaPipe FaceLandmarker (468-point landmarks,
                          blendshapes for blink/expression scoring)
                          Size: ~2.9 MB (float16)
                          Source: Google MediaPipe model garden

Setup pins the model digest. Culling uses OpenCV when no verified file is present.
"""

from .storage import staged
from .delivery import sha256_file
import os
import logging
import urllib.request
from pathlib import Path
from typing import Optional

log = logging.getLogger("kehpt.models")

# ── Model directory ───────────────────────────────────────────────────────────
MODEL_DIR = Path.home() / ".kehpt" / "models"

# ── Model registry ────────────────────────────────────────────────────────────
MODELS = {
    "face_landmarker": {
        "filename": "face_landmarker.task",
        "url": "https://storage.googleapis.com/mediapipe-models/face_landmarker/face_landmarker/float16/1/face_landmarker.task",
        "size_mb": 2.9,
        "sha256": "64184e229b263107bc2b804c6625db1341ff2bb731874b0bcc2fe6544e0bc9ff",
        "description": "MediaPipe FaceLandmarker — 468-point face mesh with blendshapes",
    },
}


def model_path(name: str) -> Path:
    """Return the expected path for a named model."""
    return MODEL_DIR / MODELS[name]["filename"]


def is_downloaded(name: str) -> bool:
    """Check if a model is already cached locally."""
    p = model_path(name)
    try:
        return p.is_file() and not p.is_symlink() and sha256_file(p) == MODELS[name]["sha256"]
    except OSError:
        return False


def download_model(name: str, progress: bool = True) -> Optional[Path]:
    """
    Download a model to the local cache directory.
    Shows a progress bar if progress=True and running in a terminal.
    Returns the path on success, None on failure.
    """
    if name not in MODELS:
        log.error(f"Unknown model: {name}")
        return None

    MODEL_DIR.mkdir(parents=True, exist_ok=True)
    info = MODELS[name]
    url  = info["url"]
    dest = model_path(name)

    log.info(f"Downloading {name} ({info['size_mb']:.1f} MB) from {url}")

    try:
        if progress and os.isatty(1):
            def _reporthook(block_num, block_size, total_size):
                downloaded = block_num * block_size
                if total_size > 0:
                    pct     = min(100, int(downloaded / total_size * 100))
                    bar_w   = 24
                    filled  = int(bar_w * pct / 100)
                    bar     = "█" * filled + "░" * (bar_w - filled)
                    mb_done = downloaded / 1_048_576
                    mb_tot  = total_size / 1_048_576
                    print(
                        f"\r  Downloading {name}: [{bar}] {pct}%  "
                        f"{mb_done:.1f}/{mb_tot:.1f} MB",
                        end="", flush=True
                    )

        else:
            _reporthook = None

        with staged(dest) as temp:
            with urllib.request.urlopen(url, timeout=30) as response, temp.open("wb") as output:
                count = 0
                while chunk := response.read(65536):
                    count += 1
                    if count > 64:
                        raise ValueError("Excessive model file size")
                    output.write(chunk)
                    if _reporthook:
                        _reporthook(count, 65536, int(response.headers.get("Content-Length", 0)))
            if sha256_file(temp) != info["sha256"]:
                raise ValueError("Model SHA-256 verification failed")
            os.replace(temp, dest)
        log.info("Model saved to %s", dest)
        return dest
    except Exception as e:
        log.error(f"Failed to download {name}: {e}")
        return None


def ensure_model(name: str, auto_download: bool = False) -> Optional[Path]:
    """
    Ensure a model is available. Downloads if not present (when auto_download=True).
    Returns the model path if available, None if unavailable.
    """
    if is_downloaded(name):
        return model_path(name)

    if not auto_download:
        log.debug(f"Model {name} not downloaded. Skipping (auto_download=False).")
        return None

    log.info(f"Model '{name}' not found in cache. Downloading...")
    return download_model(name, progress=True)


def model_status() -> dict:
    """Return download status for all models."""
    return {
        name: {
            "downloaded": is_downloaded(name),
            "path": str(model_path(name)),
            "size_mb": info["size_mb"],
            "description": info["description"],
        }
        for name, info in MODELS.items()
    }


def print_model_status():
    """Print a human-readable model status table."""
    for name, status in model_status().items():
        icon = "✓" if status["downloaded"] else "✗"
        print(
            f"  {icon}  {name:<22} "
            f"({status['size_mb']:.1f} MB)  "
            f"{'cached' if status['downloaded'] else 'not downloaded'}"
        )
        if not status["downloaded"]:
            print(f"     Run: kehpt setup")
