"""
delivery.py — Copy a project's kept frames into a delivery folder, safely.

Fixxer never moves or modifies originals. This module COPIES the keepers
(and their XMP sidecars) to a destination such as a "Picks" folder or an
external drive, and proves each copy is bit-identical:

  1. SHA-256 of the source is computed before copying.
  2. The file is copied to a temporary `.part` name.
  3. SHA-256 of the copy is computed and compared with the source hash.
  4. Only on a match is the copy renamed into place.

A hash mismatch aborts the whole run immediately (a flaky card reader or
drive is worth stopping for). Every file handled is recorded in a JSON
manifest written to the destination.
"""

import hashlib
import json
import logging
import os
import shutil
import time
from pathlib import Path
from typing import Dict, List, Optional, Tuple

from . import __version__

log = logging.getLogger("fixxer.delivery")

MANIFEST_NAME = "fixxer_delivery.json"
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


def _unique_target(target: Path, src_hash: str) -> Tuple[Path, bool]:
    """Pick a destination path. Returns (path, already_present).

    If the target exists with identical content the file is already
    delivered. If it exists with different content, a numeric suffix is used
    so nothing is ever overwritten.
    """
    if not target.exists():
        return target, False
    try:
        if sha256_file(target) == src_hash:
            return target, True
    except OSError:
        pass
    n = 1
    while True:
        candidate = target.with_name(f"{target.stem}_{n}{target.suffix}")
        if not candidate.exists():
            return candidate, False
        try:
            if sha256_file(candidate) == src_hash:
                return candidate, True
        except OSError:
            pass
        n += 1


def plan_delivery(db, dest, tiers: bool = False, include_xmp: bool = True) -> List[Dict]:
    """List the files a delivery would copy, without touching anything."""
    dest = Path(dest)
    plan = []
    for sel in db.get_selections():
        if not sel["selected"]:
            continue
        src = Path(sel["path"])
        tier = tier_for_star(sel["star"])
        folder = dest / f"Tier_{tier}" if tiers else dest
        plan.append({"source": src, "dest": folder / src.name,
                     "tier": tier, "kind": "image"})
        if include_xmp:
            xmp = src.with_suffix(".xmp")
            if xmp.exists():
                plan.append({"source": xmp, "dest": folder / xmp.name,
                             "tier": tier, "kind": "sidecar"})
    return plan


def _copy_verified(src: Path, dst: Path, src_hash: str) -> None:
    dst.parent.mkdir(parents=True, exist_ok=True)
    part = dst.with_name(dst.name + ".part")
    try:
        shutil.copy2(str(src), str(part))
        copy_hash = sha256_file(part)
        if copy_hash != src_hash:
            raise IntegrityError(
                f"Hash mismatch copying {src.name}: "
                f"source {src_hash[:12]}… != copy {copy_hash[:12]}…"
            )
        os.replace(str(part), str(dst))
    finally:
        if part.exists():
            try:
                part.unlink()
            except OSError:
                pass


def deliver_picks(db, dest, tiers: bool = False, include_xmp: bool = True,
                  dry_run: bool = False, progress_callback=None) -> Dict:
    """Copy kept frames to `dest` with SHA-256 verification.

    Returns a summary dict. Raises IntegrityError on a hash mismatch (after
    writing the manifest so the partial run is documented).
    """
    dest = Path(dest)
    plan = plan_delivery(db, dest, tiers=tiers, include_xmp=include_xmp)

    summary = {"planned": len(plan), "copied": 0, "already_present": 0,
               "missing": 0, "bytes": 0, "dry_run": dry_run,
               "dest": str(dest), "aborted": False, "entries": []}

    if dry_run:
        for item in plan:
            summary["entries"].append({
                "source": str(item["source"]), "dest": str(item["dest"]),
                "tier": item["tier"], "kind": item["kind"],
                "status": "would-copy" if item["source"].exists() else "missing",
            })
            if not item["source"].exists():
                summary["missing"] += 1
        return summary

    dest.mkdir(parents=True, exist_ok=True)
    error: Optional[IntegrityError] = None

    for n, item in enumerate(plan, 1):
        src: Path = item["source"]
        entry = {"source": str(src), "tier": item["tier"], "kind": item["kind"]}

        if not src.exists():
            entry.update(status="missing", dest=None)
            summary["missing"] += 1
            summary["entries"].append(entry)
            log.warning(f"Source missing, skipped: {src}")
            continue

        try:
            src_hash = sha256_file(src)
            target, present = _unique_target(item["dest"], src_hash)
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
            progress_callback(n, len(plan))

    manifest = {
        "fixxer_version": __version__,
        "created": time.strftime("%Y-%m-%dT%H:%M:%S"),
        "algorithm": "sha256",
        "tiers": tiers,
        "aborted": summary["aborted"],
        "entries": summary["entries"],
    }
    try:
        (dest / MANIFEST_NAME).write_text(
            json.dumps(manifest, indent=2), encoding="utf-8"
        )
    except OSError as e:
        log.warning(f"Could not write delivery manifest: {e}")

    if error is not None:
        raise error
    return summary
