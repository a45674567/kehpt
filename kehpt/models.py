"""
models.py — Model file management for Kehpt.

Downloads and caches ML model files to ~/.kehpt/models/ on explicit setup.
All models are fetched once and reused across sessions.

Current models:
  face_landmarker.task  — MediaPipe FaceLandmarker (468-point landmarks,
                          blendshapes for blink/expression scoring)
                          Size: ~3.8 MB (float16)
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
CLIP_REVISION = "6b7c523703ae26e39be4b03774966f8571c7f523"
CLIP_ROOT = f"https://huggingface.co/Xenova/clip-vit-base-patch32/resolve/{CLIP_REVISION}"
SEARCH_MODELS = ("clip_tokenizer", "clip_text", "clip_vision")
WHISPER_REVISION = "d90ca5fe260221311c53c58e660288d3deb8d356"
WHISPER_ROOT = f"https://huggingface.co/Systran/faster-whisper-tiny/resolve/{WHISPER_REVISION}"
SPEECH_MODELS = ("speech_config", "speech_tokenizer", "speech_vocabulary", "speech_weights")
MODELS = {
    "speech_config": {
        "filename": "whisper-tiny/config.json",
        "url": f"{WHISPER_ROOT}/config.json",
        "size_mb": 0.003,
        "sha256": "a73a28cdfe1c43ccc7202fa333d1f89c202477271407ae9a7f19afa52039cac8",
        "description": "Whisper Tiny configuration",
    },
    "speech_tokenizer": {
        "filename": "whisper-tiny/tokenizer.json",
        "url": f"{WHISPER_ROOT}/tokenizer.json",
        "size_mb": 2.2,
        "sha256": "fb7b63191e9bb045082c79fd742a3106a12c99513ab30df4a0d47fa6cb6fd0ab",
        "description": "Whisper Tiny multilingual tokenizer",
    },
    "speech_vocabulary": {
        "filename": "whisper-tiny/vocabulary.txt",
        "url": f"{WHISPER_ROOT}/vocabulary.txt",
        "size_mb": 0.46,
        "sha256": "34ce3fe1c5041027b3f8d42912270993f986dbc4bb34cf27f951e34a1e453913",
        "description": "Whisper Tiny vocabulary",
    },
    "speech_weights": {
        "filename": "whisper-tiny/model.bin",
        "url": f"{WHISPER_ROOT}/model.bin",
        "size_mb": 75.54,
        "sha256": "dcb76c6586fc06cbdac6dd21f14cfd129cc4cdd9dce19bf4ffa62e59cbe6e6d1",
        "description": "Whisper Tiny multilingual CTranslate2 model",
    },
    "clip_tokenizer": {
        "filename": "clip-tokenizer.json",
        "url": f"{CLIP_ROOT}/tokenizer.json",
        "size_mb": 2.2,
        "sha256": "f7f3b7af117d467b58374797691a6438d3e6b9e9cef800dfd5dced7f697a90cd",
        "description": "CLIP text tokenizer",
    },
    "clip_text": {
        "filename": "clip-text.onnx",
        "url": f"{CLIP_ROOT}/onnx/text_model_quantized.onnx",
        "size_mb": 64.5,
        "sha256": "73baab855d406190da9faa498cfedf65f15cf309f4cc7385b7b032e6d08e5c3a",
        "description": "CLIP ViT-B/32 quantized text encoder",
    },
    "clip_vision": {
        "filename": "clip-vision.onnx",
        "url": f"{CLIP_ROOT}/onnx/vision_model_quantized.onnx",
        "size_mb": 89.1,
        "sha256": "583fd1110a514667812fee7d684952aaf82a99b959760c8d7dca7e0ab9839299",
        "description": "CLIP ViT-B/32 quantized image encoder",
    },
    "face_landmarker": {
        "filename": "face_landmarker.task",
        "url": "https://storage.googleapis.com/mediapipe-models/face_landmarker/face_landmarker/float16/1/face_landmarker.task",
        "size_mb": 3.8,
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
        return p.is_file() and not p.is_symlink() and not p.parent.is_symlink() and sha256_file(p) == MODELS[name]["sha256"]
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

    info = MODELS[name]
    url  = info["url"]
    dest = model_path(name)

    log.info(f"Downloading {name} ({info['size_mb']:.1f} MB) from {url}")

    try:
        if dest.parent.is_symlink():
            raise OSError("Refusing a symlinked model folder")
        dest.parent.mkdir(parents=True,exist_ok=True)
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
                    count += len(chunk)
                    if count > (info["size_mb"] + 1) * 1_000_000:
                        raise ValueError("Excessive model file size")
                    output.write(chunk)
                    if _reporthook:
                        _reporthook(count, 1, int(response.headers.get("Content-Length", 0)))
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
            flag = " --search" if name in SEARCH_MODELS else " --speech" if name in SPEECH_MODELS else ""
            print("     Run: kehpt setup" + flag)
