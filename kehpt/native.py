"""Versioned RGB8 pipe to the optional Rust renderer. Never pass source filenames."""

import os
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from threading import Timer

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
INSTALL = "Install kehpt-render with cargo install --locked --path crates/lib/kehpt-render."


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
        return _stream(args, image, curve)
    except (OSError, subprocess.SubprocessError) as exc:
        raise ValueError(
            "Rust renderer failed. Check the installed version and image size."
        ) from exc


def _strips(width, height):
    # Keep each payload close to 1 MiB even on large panoramas.
    rows = max(1, (1024 * 1024) // (3 * width))
    for top in range(0, height, rows):
        yield top, min(rows, height - top)


def _write_pixels(stream, image):
    with stream:
        for top, count in _strips(*image.size):
            tile = image.crop((0, top, image.width, top + count))
            stream.write(tile.tobytes())


def _read_pixels(stream, size):
    width, height = size
    header = stream.read(261)
    if len(header) != 261 or header[:5] != b"KRGB1":
        raise ValueError("Unexpected response from the Rust renderer.")
    result = Image.new("RGB", size)
    for top, count in _strips(width, height):
        data = stream.read(3 * width * count)
        if len(data) != 3 * width * count:
            raise ValueError("Incomplete response from the Rust renderer.")
        result.paste(Image.frombytes("RGB", (width, count), data), (0, top))
    if stream.read(1):
        raise ValueError("Unexpected trailing bytes from the Rust renderer.")
    return result, header[5:]


def _stream(args, image, curve, timeout=120):
    # Feed stdin concurrently with reading stdout so neither pipe can fill and
    # stall the other. Kill the child before waiting for a blocked writer.
    with (
        subprocess.Popen(
            args,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
        ) as child,
        ThreadPoolExecutor(max_workers=1) as pool,
    ):
        watchdog = Timer(timeout, child.kill)
        watchdog.start()
        try:
            writer = pool.submit(_write_pixels, child.stdin, image)
            result, lut = _read_pixels(child.stdout, image.size)
            writer.result()
            if child.wait():
                raise ValueError("Rust renderer exited unsuccessfully.")
        finally:
            watchdog.cancel()
            if child.poll() is None:
                child.kill()
            watchdog.join()
    if curve is not None:
        curve.extend(lut)
    return result
