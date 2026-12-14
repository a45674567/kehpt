"""
ingestion.py — File ingestion pipeline.

Scans a directory for RAW/JPEG files, extracts EXIF metadata
without full RAW decode, and extracts the embedded JPEG preview
for downstream analysis.

Key design decision: we NEVER do a full RAW decode in the culling
pipeline. Every modern RAW container (CR3, ARW, NEF, RAF, DNG, ORF)
embeds a full-resolution JPEG preview. We extract that and work
exclusively with it. This gives 10-50x throughput vs full decode.

Improvements:
  - Filename-sequence fallback timestamps for images missing EXIF.
    IMG_0001.jpg, DSC_0002.ARW etc. are sorted numerically and
    assigned synthetic timestamps so burst clustering still works.
  - Re-runs skip the exiftool call for already-ingested files,
    reusing EXIF from the DB.
  - Excludes Kehpt's own working directories from scanning
    (.kehpt_previews etc.) to prevent re-ingesting cached previews.
"""

import rawpy
import piexif
import subprocess
import json
import hashlib
import re
import logging
from datetime import datetime
from pathlib import Path
from typing import List, Optional
from concurrent.futures import ThreadPoolExecutor, as_completed
from PIL import Image, ImageOps
from .storage import staged
import os
import io

log = logging.getLogger("kehpt.ingestion")

RAW_EXTENSIONS = {
    ".cr2", ".cr3",
    ".nef", ".nrw",
    ".arw", ".srf", ".sr2",
    ".raf",
    ".orf",
    ".rw2",
    ".pef", ".ptx",
    ".dng",
    ".3fr",
    ".iiq",
    ".erf",
    ".mrw",
    ".x3f",
}
JPEG_EXTENSIONS      = {".jpg", ".jpeg"}
RASTER_EXTENSIONS = JPEG_EXTENSIONS | {".tif", ".tiff"}
SUPPORTED_EXTENSIONS = RAW_EXTENSIONS | RASTER_EXTENSIONS
PREVIEW_DIR          = ".kehpt_previews"
EXCLUDED_DIRS        = {PREVIEW_DIR, ".kehpt_cache", "__pycache__", ".git"}

# Regex to extract a sequence number from typical camera filenames
_SEQ_RE = re.compile(r"(\d{4,})")


def scan_directory(directory: Path, recursive: bool = True) -> List[Path]:
    """Walk directory, skip Kehpt's own working dirs and dot-dirs."""
    directory = Path(directory)
    files     = []

    def fail(error):
        raise error

    for root, dirs, names in os.walk(directory, onerror=fail):
        dirs[:] = [d for d in dirs if recursive and d not in EXCLUDED_DIRS
                   and not d.startswith(".") and not (Path(root) / d).is_symlink()]
        for name in names:
            path = Path(root) / name
            if (not name.startswith(".") and path.suffix.lower() in SUPPORTED_EXTENSIONS
                    and not path.is_symlink() and path.is_file()):
                files.append(path)
    return sorted(files, key=lambda p: (p.name.casefold(), str(p)))


def _filename_sequence_ts(path: Path, base_ts: float = 1_700_000_000.0) -> Optional[float]:
    """
    Derive a synthetic timestamp from the numeric sequence in a filename
    when EXIF timestamp is absent. Preserves shot order for burst grouping.
    """
    m = _SEQ_RE.search(path.stem)
    if m:
        seq = int(m.group(1))
        return base_ts + seq
    return None


def extract_exif_exiftool(path: Path) -> dict:
    """Extract EXIF via exiftool. Returns normalised dict."""
    try:
        result = subprocess.run(
            ["exiftool", "-json", "-fast2",
             "-DateTimeOriginal", "-CreateDate",
             "-Make", "-Model", "-LensModel", "-LensInfo",
             "-ISO", "-ExposureTime", "-FNumber", "-FocalLength",
             str(path)],
            capture_output=True, text=True, timeout=10,
        )
        if result.returncode != 0 or not result.stdout.strip():
            return {}
        data = json.loads(result.stdout)
        if not data:
            return {}
        raw = data[0]

        ts = None
        for key in ["DateTimeOriginal", "CreateDate"]:
            val = raw.get(key, "")
            if val:
                try:
                    ts = datetime.strptime(
                        val.split("+")[0].strip(), "%Y:%m:%d %H:%M:%S"
                    ).timestamp()
                    break
                except Exception:
                    pass

        shutter = None
        raw_sh  = raw.get("ExposureTime", "")
        if raw_sh:
            try:
                if "/" in str(raw_sh):
                    n, d = str(raw_sh).split("/")
                    shutter = float(n) / float(d)
                else:
                    shutter = float(raw_sh)
            except Exception:
                pass

        return {
            "capture_ts": ts,
            "camera":     f"{raw.get('Make', '')} {raw.get('Model', '')}".strip() or None,
            "lens":       raw.get("LensModel") or raw.get("LensInfo") or None,
            "iso":        int(raw.get("ISO", 0)) or None,
            "shutter":    shutter,
            "aperture":   float(raw.get("FNumber", 0)) or None,
            "focal_mm":   float(str(raw.get("FocalLength", "0")).replace(" mm", "") or 0) or None,
        }
    except Exception as e:
        log.debug(f"exiftool failed for {path.name}: {e}")
        return {}


def extract_exif_piexif(path: Path) -> dict:
    """Fallback EXIF extraction for JPEG via piexif."""
    try:
        exif      = piexif.load(str(path))
        exif_data = exif.get("Exif", {})
        ifd0      = exif.get("0th", {})

        ts = None
        dv = exif_data.get(piexif.ExifIFD.DateTimeOriginal, b"")
        if dv:
            try:
                ts = datetime.strptime(dv.decode("ascii"), "%Y:%m:%d %H:%M:%S").timestamp()
            except Exception:
                pass

        shutter = None
        exp     = exif_data.get(piexif.ExifIFD.ExposureTime)
        if exp and exp[1]:
            shutter = exp[0] / exp[1]

        aperture = None
        fn       = exif_data.get(piexif.ExifIFD.FNumber)
        if fn and fn[1]:
            aperture = fn[0] / fn[1]

        iso      = exif_data.get(piexif.ExifIFD.ISOSpeedRatings)
        focal_mm = None
        fl       = exif_data.get(piexif.ExifIFD.FocalLength)
        if fl and fl[1]:
            focal_mm = fl[0] / fl[1]

        make  = ifd0.get(piexif.ImageIFD.Make,  b"").decode("ascii", errors="ignore").strip("\x00").strip()
        model = ifd0.get(piexif.ImageIFD.Model, b"").decode("ascii", errors="ignore").strip("\x00").strip()

        return {
            "capture_ts": ts,
            "camera":     f"{make} {model}".strip() or None,
            "lens":       None,
            "iso":        int(iso) if iso else None,
            "shutter":    shutter,
            "aperture":   aperture,
            "focal_mm":   focal_mm,
        }
    except Exception as e:
        log.debug(f"piexif failed for {path.name}: {e}")
        return {}


def _preview_file(path: Path, preview_dir: Path, max_dimension: int = 1024):
    st = path.stat()
    key = f"{path}:{st.st_mtime_ns}:{st.st_size}:{max_dimension}"
    return preview_dir / (hashlib.sha256(key.encode()).hexdigest() + ".jpg")


def extract_preview(path: Path, preview_dir: Path,
                    max_dimension: int = 1024) -> Optional[Path]:
    """Extract or cache the JPEG preview for a RAW/JPEG file."""
    if preview_dir.is_symlink():
        raise OSError("Refusing symlinked preview directory")
    preview_dir.mkdir(parents=True, exist_ok=True)
    preview_path = _preview_file(path, preview_dir, max_dimension)

    if preview_path.is_file() and not preview_path.is_symlink():
        return preview_path

    def cache(img):
        with staged(preview_path) as temp:
            img.save(temp, "JPEG", quality=85)
            os.replace(temp, preview_path)
        return preview_path

    ext = path.suffix.lower()

    if ext in RASTER_EXTENSIONS:
        try:
            with Image.open(path) as source:
                img = ImageOps.exif_transpose(source)
                if img.mode.startswith("I;16"):
                    import numpy as np
                    img = Image.fromarray((np.asarray(img) >> 8).astype("uint8"))
                return cache(_resize_to_max(img.convert("RGB"), max_dimension))
        except Exception as e:
            log.warning(f"Image preview failed for {path.name}: {e}")
            return None

    try:
        with rawpy.imread(str(path)) as raw:
            thumb = raw.extract_thumb()
            if thumb.format == rawpy.ThumbFormat.JPEG:
                img = Image.open(io.BytesIO(thumb.data))
            elif thumb.format == rawpy.ThumbFormat.BITMAP:
                img = Image.fromarray(thumb.data)
            else:
                raise ValueError(f"Unknown thumb format: {thumb.format}")
            img = _resize_to_max(img, max_dimension).convert("RGB")
            return cache(img)
    except Exception as e:
        log.debug(f"Preview extract failed for {path.name}, trying postprocess: {e}")
        try:
            with rawpy.imread(str(path)) as raw:
                rgb = raw.postprocess(half_size=True, use_camera_wb=True,
                                      output_bps=8, no_auto_bright=True)
                img = _resize_to_max(Image.fromarray(rgb), max_dimension)
                return cache(img)
        except Exception as e2:
            log.warning(f"All preview methods failed for {path.name}: {e2}")
            return None


def _resize_to_max(img: Image.Image, max_dim: int) -> Image.Image:
    w, h = img.size
    if max(w, h) <= max_dim:
        return img
    scale = max_dim / max(w, h)
    return img.resize((max(1, int(w * scale)), max(1, int(h * scale))), Image.LANCZOS)


def ingest_file(path: Path, preview_dir: Path,
                existing_exif: Optional[dict] = None) -> dict:
    """Ingest a single file. Reuses cached EXIF if provided."""
    path = Path(path)
    ext  = path.suffix.lower()

    if existing_exif is not None:
        exif = existing_exif
    else:
        exif = extract_exif_exiftool(path)
        if not exif.get("capture_ts") and ext in RASTER_EXTENSIONS:
            exif = extract_exif_piexif(path)

    # Fall back to filename-sequence timestamp if EXIF has none
    if not exif.get("capture_ts"):
        seq_ts = _filename_sequence_ts(path)
        if seq_ts is not None:
            exif["capture_ts"] = seq_ts
            log.debug(f"Using filename-sequence timestamp for {path.name}: {seq_ts}")

    preview = extract_preview(path, preview_dir)

    return {
        "path":         str(path),
        "filename":     path.name,
        "ext":          ext,
        "size_bytes":   path.stat().st_size,
        "capture_ts":   exif.get("capture_ts"),
        "camera":       exif.get("camera"),
        "lens":         exif.get("lens"),
        "iso":          exif.get("iso"),
        "shutter":      exif.get("shutter"),
        "aperture":     exif.get("aperture"),
        "focal_mm":     exif.get("focal_mm"),
        "preview_path": str(preview) if preview else None,
    }


def ingest_directory(directory: Path, db, recursive: bool = True,
                     workers: int = 4, progress_callback=None) -> int:
    """Scan directory, ingest new files in parallel, persist to DB."""
    directory   = Path(directory)
    preview_dir = directory / PREVIEW_DIR
    files       = scan_directory(directory, recursive=recursive)

    if not files:
        log.warning(f"No supported image files found in {directory}")
        return 0

    log.info(f"Found {len(files)} files")

    cached = {row["path"]: row for row in db.get_images()}
    new_files = []
    for path in files:
        row = cached.get(str(path))
        expected = _preview_file(path, preview_dir)
        if (not row or row["preview_path"] != str(expected)
                or not expected.is_file() or expected.is_symlink()):
            new_files.append(path)
    log.info(f"{len(new_files)} new or changed / {len(files) - len(new_files)} cached")

    if not new_files:
        return 0

    ingested = 0
    failed = []
    with ThreadPoolExecutor(max_workers=workers) as pool:
        futures = {
            pool.submit(ingest_file, f, preview_dir, None): f
            for f in new_files
        }
        for future in as_completed(futures):
            path = futures[future]
            try:
                data = future.result()
                if not data["preview_path"]:
                    raise ValueError("No readable preview")
                with db.transaction():
                    image_id = db.upsert_image(data)
                    if str(path) in cached:
                        db.conn.execute("DELETE FROM scores WHERE image_id=?", (image_id,))
                        db.set_meta("last_clustered_image_count", -1)
                ingested += 1
                if progress_callback:
                    progress_callback(ingested, len(new_files), path.name)
            except Exception as e:
                failed.append(path.name)
                log.error(f"Ingestion failed for {path.name}: {e}")

    if failed:
        raise RuntimeError(f"Could not ingest {len(failed)} files, including {failed[0]}. "
                           "Correct the files or permissions and rerun.")
    return ingested
