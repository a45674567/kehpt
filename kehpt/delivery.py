"""
delivery.py — Copy a project's kept frames into a delivery folder, safely.

Kehpt never moves or modifies originals. This module COPIES the keepers
(and their XMP sidecars) to a destination such as a "Picks" folder or an
external drive, and proves each copy is bit-identical:

  1. SHA-256 of the source is computed before copying.
  2. The file is copied to a temporary `.part` name.
  3. SHA-256 of the copy is computed and compared with the source hash.
  4. Only on a match is the copy renamed into place.

A hash mismatch aborts the whole run immediately (a flaky card reader or
drive is worth stopping for). Every file handled is recorded in a JSON
manifest written to the destination.

Layout options (all apply to the COPIES only; originals are never renamed):
  tiers          Tier_A / Tier_B / Tier_C folders by star rating
  min_stars      only copy frames rated at least this many stars (0-5)
  by_scene       Scene_001, Scene_002 ... folders; a new scene starts when the
                 gap between consecutive frames exceeds `scene_gap` seconds
  rename         filename template, e.g. "{date}_{seq}_{name}"
  include_maybes also copy borderline Maybe frames, into a separate Maybe/
                 folder so they never mix with the keepers

A frame's XMP sidecar always follows it, taking the same final name.
"""

import hashlib
import json
import logging
import os
import re
import shutil
import stat
import time
from pathlib import Path
from typing import Dict, List, Optional, Tuple

from . import __version__
from .storage import atomic_text, confined, publish_new, staged

log = logging.getLogger("kehpt.delivery")

MANIFEST_NAME = "kehpt_delivery.json"
_CHUNK = 1024 * 1024


class IntegrityError(RuntimeError):
    """Raised when a copied file's hash does not match its source."""


def sha256_file(path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        while True:
            chunk = fh.read(_CHUNK)
            if not chunk:
                break
            h.update(chunk)
    return h.hexdigest()


def tier_for_star(star: Optional[int]) -> str:
    """Map a star rating to a delivery tier: 4-5 stars -> A, 3 -> B, else C."""
    s = star or 0
    if s >= 4:
        return "A"
    if s == 3:
        return "B"
    return "C"


# ── Naming and scenes ────────────────────────────────────────────────────────

RENAME_TOKENS = {
    "name":   "original filename without its extension",
    "seq":    "running number in capture order (0001, 0002 ...)",
    "scene":  "scene number (001, 002 ...)",
    "date":   "capture date, YYYYMMDD",
    "time":   "capture time, HHMMSS",
    "camera": "camera model from EXIF",
    "star":   "star rating (0-5)",
    "tier":   "A, B, C or Maybe",
}
DEFAULT_SCENE_GAP = 300.0   # seconds of silence that starts a new scene
MAYBE_FOLDER = "Maybe"

_TOKEN_RE = re.compile(r"\{([^{}]*)\}")
_UNSAFE_RE = re.compile(r'[<>:"/\\|?*\x00-\x1f]')


def validate_template(template: str) -> None:
    """Raise ValueError if a rename template is unusable."""
    if not template or not template.strip():
        raise ValueError("rename template is empty")
    if "/" in template or "\\" in template:
        raise ValueError("rename template must not contain path separators")
    leftover = _TOKEN_RE.sub("", template)
    if "{" in leftover or "}" in leftover:
        raise ValueError("rename template has unbalanced braces")
    unknown = sorted({t for t in _TOKEN_RE.findall(template)
                      if t not in RENAME_TOKENS})
    if unknown:
        raise ValueError(
            f"unknown rename token(s): {', '.join('{' + t + '}' for t in unknown)}. "
            f"Available: {', '.join('{' + t + '}' for t in RENAME_TOKENS)}"
        )


def _clean_part(value) -> str:
    text = _UNSAFE_RE.sub("_", str(value)).strip().strip(".")
    return re.sub(r"\s+", "_", text)


def render_name(template: str, ctx: Dict) -> str:
    """Fill a template from ctx. Returns a filesystem-safe stem."""
    rendered = _TOKEN_RE.sub(lambda m: _clean_part(ctx.get(m.group(1), "")),
                             template)
    rendered = _UNSAFE_RE.sub("_", rendered).strip().strip(".")
    return rendered or _clean_part(ctx.get("name", "")) or "image"


def assign_scenes(frames: List[Dict], scene_gap: float = DEFAULT_SCENE_GAP) -> None:
    """Number frames into scenes (adds "scene" to each dict, in place).

    Frames are walked in capture order. A gap larger than scene_gap seconds
    starts a new scene. Frames without a capture time join the scene before
    them (the first scene if they come first).
    """
    ordered = sorted(
        frames,
        key=lambda f: (f["capture_ts"] is None, f["capture_ts"] or 0.0,
                       f["source"].name),
    )
    scene, last_ts = 1, None
    for f in ordered:
        ts = f["capture_ts"]
        if ts is not None:
            if last_ts is not None and (ts - last_ts) > scene_gap:
                scene += 1
            last_ts = ts
        f["scene"] = scene


def _format_ts(ts, fmt: str) -> str:
    if ts is None:
        return "undated" if fmt == "%Y%m%d" else "000000"
    return time.strftime(fmt, time.localtime(ts))


def _unique_target(target: Path, src_hash: str) -> Tuple[Path, bool]:
    """Pick a destination path. Returns (path, already_present).

    If the target exists with identical content the file is already
    delivered. If it exists with different content, a numeric suffix is used
    so nothing is ever overwritten.
    """
    n = 0
    while True:
        candidate = target if not n else target.with_name(f"{target.stem}_{n}{target.suffix}")
        if not candidate.is_symlink():
            if not candidate.exists():
                return candidate, False
            if candidate.is_file() and sha256_file(candidate) == src_hash:
                return candidate, True
        n += 1


def plan_delivery(db, dest, tiers: bool = False, include_xmp: bool = True,
                  by_scene: bool = False, scene_gap: float = DEFAULT_SCENE_GAP,
                  rename: Optional[str] = None,
                  include_maybes: bool = False,
                  min_stars: int = 0) -> List[Dict]:
    """List the files a delivery would copy, without touching anything.

    Each image item has "kind": "image"; its XMP sidecar (if any) follows as
    "kind": "sidecar" with "parent" set to the image item's index.
    """
    from .selection import is_maybe

    if rename is not None:
        validate_template(rename)
    if not 0 <= min_stars <= 5:
        raise ValueError("min_stars must be between 0 and 5")
    dest = Path(dest)

    frames = []
    for sel in db.get_selections():
        maybe = (not sel["selected"]) and include_maybes and is_maybe(sel)
        if not sel["selected"] and not maybe:
            continue
        if (sel["star"] or 0) < min_stars:
            continue
        keys = sel.keys()
        frames.append({
            "source": Path(sel["path"]),
            "capture_ts": sel["capture_ts"],
            "camera": sel["camera"] if "camera" in keys else None,
            "star": sel["star"] or 0,
            "tier": MAYBE_FOLDER if maybe else tier_for_star(sel["star"]),
            "is_maybe": maybe,
        })

    assign_scenes(frames, scene_gap)
    ordered = sorted(
        frames,
        key=lambda f: (f["capture_ts"] is None, f["capture_ts"] or 0.0,
                       f["source"].name),
    )
    width = max(4, len(str(len(ordered))))
    for n, f in enumerate(ordered, 1):
        f["seq"] = n

    plan: List[Dict] = []
    used = set()
    for f in ordered:
        src: Path = f["source"]
        folder = dest
        if f["is_maybe"]:
            folder = folder / MAYBE_FOLDER
        elif tiers:
            folder = folder / f"Tier_{f['tier']}"
        if by_scene:
            folder = folder / f"Scene_{f['scene']:03d}"

        if rename:
            stem = render_name(rename, {
                "name": src.stem,
                "seq": str(f["seq"]).zfill(width),
                "scene": f"{f['scene']:03d}",
                "date": _format_ts(f["capture_ts"], "%Y%m%d"),
                "time": _format_ts(f["capture_ts"], "%H%M%S"),
                "camera": f["camera"] or "unknown",
                "star": f["star"],
                "tier": f["tier"],
            })
        else:
            stem = src.stem

        # Keep names unique inside the plan so an image and its sidecar can
        # share one final stem.
        final_stem, k = stem, 1
        while (folder, (final_stem + src.suffix).lower()) in used:
            k += 1
            final_stem = f"{stem}_{k}"
        used.add((folder, (final_stem + src.suffix).lower()))

        parent = len(plan)
        plan.append({"source": src, "dest": folder / (final_stem + src.suffix),
                     "tier": f["tier"], "kind": "image", "scene": f["scene"],
                     "original_name": src.name})
        if include_xmp:
            xmp = src.with_suffix(".xmp")
            if xmp.exists():
                plan.append({"source": xmp, "dest": folder / (final_stem + ".xmp"),
                             "tier": f["tier"], "kind": "sidecar",
                             "scene": f["scene"], "parent": parent,
                             "original_name": xmp.name})
    return plan


def _copy_verified(src: Path, dst: Path, src_hash: str) -> None:
    dst.parent.mkdir(parents=True, exist_ok=True)
    with staged(dst) as part:
        shutil.copy2(str(src), str(part))
        # Windows needs a writable handle for fsync. Only relax permissions
        # on our temporary file, then restore the source mode before placement.
        mode = stat.S_IMODE(part.stat().st_mode)
        if not mode & stat.S_IWUSR:
            part.chmod(mode | stat.S_IWUSR)
        with part.open("r+b") as stream:
            os.fsync(stream.fileno())
        copy_hash = sha256_file(part)
        if copy_hash != src_hash:
            raise IntegrityError(
                f"Hash mismatch copying {src.name}: "
                f"source {src_hash[:12]}… != copy {copy_hash[:12]}…"
            )
        if not mode & stat.S_IWUSR:
            part.chmod(mode)
        publish_new(part, dst)


def deliver_picks(db, dest, tiers: bool = False, include_xmp: bool = True,
                  dry_run: bool = False, progress_callback=None,
                  by_scene: bool = False, scene_gap: float = DEFAULT_SCENE_GAP,
                  rename: Optional[str] = None,
                  include_maybes: bool = False,
                  min_stars: int = 0) -> Dict:
    """Copy kept frames to `dest` with SHA-256 verification.

    Returns a summary dict. Raises IntegrityError on a hash mismatch (after
    writing the manifest so the partial run is documented), and ValueError
    for an invalid rename template (before anything is touched).
    """
    dest = Path(dest)
    plan = plan_delivery(db, dest, tiers=tiers, include_xmp=include_xmp,
                         by_scene=by_scene, scene_gap=scene_gap,
                         rename=rename, include_maybes=include_maybes,
                         min_stars=min_stars)

    maybe_n = sum(1 for i in plan if i["kind"] == "image" and i["tier"] == MAYBE_FOLDER)
    summary = {"planned": len(plan), "copied": 0, "already_present": 0,
               "missing": 0, "bytes": 0, "dry_run": dry_run,
               "dest": str(dest), "aborted": False, "maybes": maybe_n,
               "entries": []}

    def _entry(item, **extra):
        e = {"source": str(item["source"]),
             "original_name": item["original_name"],
             "tier": item["tier"], "kind": item["kind"],
             "scene": item["scene"]}
        e.update(extra)
        return e

    if dry_run:
        for item in plan:
            exists = item["source"].exists()
            summary["entries"].append(_entry(
                item, dest=str(item["dest"]),
                status="would-copy" if exists else "missing"))
            if not exists:
                summary["missing"] += 1
        return summary

    dest.mkdir(parents=True, exist_ok=True)
    error: Optional[IntegrityError] = None
    resolved: Dict[int, Path] = {}   # plan index -> final image target

    for n, item in enumerate(plan):
        src: Path = item["source"]
        entry = _entry(item)

        if not src.exists():
            entry.update(status="missing", dest=None)
            summary["missing"] += 1
            summary["entries"].append(entry)
            log.warning(f"Source missing, skipped: {src}")
            continue

        planned_dest: Path = item["dest"]
        if item["kind"] == "sidecar" and item["parent"] in resolved:
            # The sidecar always takes whatever final name its image got.
            planned_dest = resolved[item["parent"]].with_suffix(".xmp")

        try:
            confined(dest, planned_dest)
            confined(db.project_dir, src)
            src_hash = sha256_file(src)
            target, present = _unique_target(planned_dest, src_hash)
            entry.update(dest=str(target), sha256=src_hash,
                         size=src.stat().st_size)
            if present:
                entry["status"] = "already-present"
                summary["already_present"] += 1
            else:
                _copy_verified(src, target, src_hash)
                entry["status"] = "copied"
                summary["copied"] += 1
                summary["bytes"] += entry["size"]
            if item["kind"] == "image":
                resolved[n] = target
        except IntegrityError as e:
            entry["status"] = "hash-mismatch"
            summary["entries"].append(entry)
            summary["aborted"] = True
            error = e
            log.error(str(e))
            break
        except OSError as e:
            entry.update(status="error", error=str(e))
            summary["entries"].append(entry)
            summary["aborted"] = True
            error = IntegrityError(f"I/O error copying {src.name}: {e}")
            log.error(str(error))
            break

        summary["entries"].append(entry)
        if progress_callback:
            progress_callback(n + 1, len(plan))

    manifest = {
        "kehpt_version": __version__,
        "created": time.strftime("%Y-%m-%dT%H:%M:%S"),
        "algorithm": "sha256",
        "tiers": tiers,
        "by_scene": by_scene,
        "scene_gap_seconds": scene_gap if by_scene or rename else None,
        "rename": rename,
        "include_maybes": include_maybes,
        "aborted": summary["aborted"],
        "entries": summary["entries"],
    }
    try:
        atomic_text(dest / MANIFEST_NAME, json.dumps(manifest, indent=2))
    except OSError as e:
        raise IntegrityError(f"Could not write delivery manifest: {e}") from e

    if error is not None:
        raise error
    return summary
