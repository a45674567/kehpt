"""Versioned RGB8 pipe to the optional Rust renderer. Never pass source filenames."""

import os
import subprocess
from pathlib import Path

from PIL import Image

# The order is the rgb8-v1 wire format. Labels, minima and defaults are shared by the UI and CLI.
CONTROLS = {
    "shadows": ("Shadows", -100, 0),
    "darks": ("Darks", -100, 0),
    "lights": ("Lights", -100, 0),
    "highlights": ("Highlights", -100, 0),
    "vignette": ("Vignette amount", -100, 0),
    "midpoint": ("Midpoint", 0, 50),
    "feather": ("Feather", 0, 50),
    "roundness": ("Roundness", -100, 0),
    "protect": ("Protect highlights", 0, 0),
    "grain": ("Grain amount", 0, 0),
    "grain_size": ("Size", 0, 25),
    "roughness": ("Roughness", 0, 50),
}
GROUPS = {
    "Tone curve": list(CONTROLS)[:4],
    "Vignette": list(CONTROLS)[4:9],
    "Film grain": list(CONTROLS)[9:],
}
DEFAULTS = {key: item[2] for key, item in CONTROLS.items()}
INSTALL = "Install kehpt-render with cargo install --locked --path crates/kehpt-render."


def executable():
    configured = os.environ.get("KEHPT_RENDERER")
    name = "kehpt-render.exe" if os.name == "nt" else "kehpt-render"
    cargo = Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo")
    path = Path(configured).expanduser() if configured else cargo / "bin" / name
    # Never discover a program inside a shoot via the working directory or PATH.
    if path.is_absolute() and path.is_file() and os.access(path, os.X_OK):
        return path
    return None


def active(settings):
    return any(
        settings.get(k, 0)
        for k in ("shadows", "darks", "lights", "highlights", "vignette", "grain")
    )


def finish(image, settings, curve=None):
    if not active(settings):
        return image
    path = executable()
    if not path:
        raise ValueError(INSTALL)
    args = [str(path), "rgb8-v1", str(image.width), str(image.height)]
    args.extend(str(settings.get(k, value)) for k, value in DEFAULTS.items())
    try:
        result = subprocess.run(
            args, input=image.tobytes(), capture_output=True, timeout=120, check=True
        )
    except (OSError, subprocess.SubprocessError) as exc:
        raise ValueError(
            "Rust renderer failed. Check the installed version and image size."
        ) from exc
    data = result.stdout
    if len(data) != 261 + image.width * image.height * 3 or data[:5] != b"KRGB1":
        raise ValueError("Unexpected response from the Rust renderer.")
    if curve is not None:
        curve.extend(data[5:261])
    return Image.frombytes("RGB", image.size, data[261:])
