"""
clustering.py — Duplicate detection and burst grouping.

Two-pass algorithm:
  Pass 1 (temporal): Images within TIMESTAMP_WINDOW seconds of each other
                     are candidate duplicates.
  Pass 2 (perceptual): pHash Hamming distance confirms visual similarity.
                       Only runs within candidate windows.

Result: a group graph where each "group" is a burst or duplicate set,
with one elected candidate (highest priority for IQA scoring) per group.
"""

import imagehash
import logging
from pathlib import Path
from typing import Dict, Optional
from PIL import Image

log = logging.getLogger("kehpt.clustering")

TIMESTAMP_WINDOW = 3.0
PHASH_THRESHOLD  = 12


# ── Camera clock offsets ─────────────────────────────────────────────────────
#
# Two bodies on one shoot rarely agree on the time. An offset (seconds, added
# to that camera's timestamps) lines their clocks up so a burst shot on both
# is grouped together. Offsets are used for grouping ONLY: stored capture
# times, XMP files, renaming and scene folders keep the camera's own clock.

def parse_time_offsets(specs) -> Dict[str, float]:
    """Turn ["R5=+2.5", "Sony A7=-3600"] into {"R5": 2.5, "Sony A7": -3600.0}.

    The split is on the LAST "=", so camera names may contain "=" themselves.
    Raises ValueError with a message fit to show the user.
    """
    offsets: Dict[str, float] = {}
    for spec in specs or ():
        name, sep, value = str(spec).rpartition("=")
        name = name.strip()
        if not sep or not name:
            raise ValueError(f"{spec!r}: expected CAMERA=SECONDS, e.g. \"R5=+2.5\"")
        try:
            seconds = float(value.strip())
        except ValueError:
            raise ValueError(f"{spec!r}: {value.strip()!r} is not a number of seconds")
        if seconds != seconds or seconds in (float("inf"), float("-inf")):
            raise ValueError(f"{spec!r}: offset must be a finite number")
        key = name.casefold()
        if key in {k.casefold() for k in offsets}:
            raise ValueError(f"{name!r} given more than once")
        offsets[name] = seconds
    return offsets


def _camera_of(img) -> Optional[str]:
    """Camera name from a DB row or dict; None if the field is absent."""
    try:
        return img["camera"]
    except (KeyError, IndexError):
        return None


def resolve_offset(camera: Optional[str], offsets: Dict[str, float]) -> float:
    """Offset (seconds) for one camera name; 0.0 if none applies.

    Each key matches case-insensitively, either as the whole camera name or
    as part of it ("R5" matches "Canon EOS R5"). A whole-name match wins over
    a partial one. If several keys match only partially, that is ambiguous
    and raises ValueError rather than guessing.
    """
    if not offsets or not camera:
        return 0.0
    cam = camera.casefold()
    partial = []
    for key, seconds in offsets.items():
        k = key.casefold()
        if k == cam:
            return float(seconds)
        if k in cam:
            partial.append((key, seconds))
    if len(partial) > 1:
        names = ", ".join(repr(k) for k, _ in partial)
        raise ValueError(f"camera {camera!r} matches more than one offset: {names}")
    return float(partial[0][1]) if partial else 0.0


def offset_report(images, offsets: Dict[str, float]):
    """How the offsets land on this shoot.

    Returns (applied, unmatched): applied maps each key to the number of
    frames it shifts; unmatched lists keys that matched no camera at all
    (almost always a typo).
    """
    applied = {k: 0 for k in offsets}
    for img in images:
        cam = _camera_of(img)
        if not cam:
            continue
        resolve_offset(cam, offsets)            # surfaces ambiguity early
        cf = cam.casefold()
        exact = [k for k in offsets if k.casefold() == cf]
        hits = exact or [k for k in offsets if k.casefold() in cf]
        for k in hits[:1]:
            applied[k] += 1
    return applied, [k for k, n in applied.items() if n == 0]


def cluster_settings(phash_threshold: int, timestamp_window: float,
                     time_offsets: Optional[Dict[str, float]] = None) -> dict:
    """Everything that changes what clustering produces, as plain JSON.

    The pipeline stores this and rebuilds groups whenever it differs.
    """
    return {
        "phash_threshold":  int(phash_threshold),
        "timestamp_window": float(timestamp_window),
        "time_offsets": {k.casefold(): float(v)
                         for k, v in sorted((time_offsets or {}).items(),
                                            key=lambda kv: kv[0].casefold())},
    }


def compute_phash(preview_path: str) -> Optional[str]:
    """Compute 64-bit perceptual hash from the JPEG preview."""
    if not preview_path:
        return None
    try:
        img = Image.open(preview_path).convert("L")
        return str(imagehash.phash(img, hash_size=8))
    except Exception as e:
        log.debug(f"pHash failed for {preview_path}: {e}")
        return None


def hamming_distance(h1: str, h2: str) -> int:
    """Compute Hamming distance between two hex pHash strings."""
    try:
        a = imagehash.hex_to_hash(h1)
        b = imagehash.hex_to_hash(h2)
        return a - b
    except Exception:
        return 999


def cluster_images(images: list, phash_threshold: int = PHASH_THRESHOLD,
                   timestamp_window: float = TIMESTAMP_WINDOW,
                   time_offsets: Optional[Dict[str, float]] = None,
                   moment_model: Optional[Path] = None, similarity: float = 0.96) -> dict:
    """
    Cluster images into duplicate/burst groups.
    images: list of sqlite3.Row with fields: id, capture_ts, preview_path
            (and camera, when time_offsets is used)
    time_offsets: optional {camera: seconds} clock corrections, applied to
            the timestamps used for grouping only.
    Returns: dict mapping group_id -> list of {image_id, phash, is_candidate}
    """
    if not images:
        return {}

    hashes = {}
    for img in images:
        h = compute_phash(img["preview_path"])
        hashes[img["id"]] = h

    with_ts    = [i for i in images if i["capture_ts"] is not None]
    without_ts = [i for i in images if i["capture_ts"] is None]

    # Grouping clock: the camera's timestamp plus its offset (0 if none).
    eff_ts = {
        i["id"]: i["capture_ts"] + (
            resolve_offset(_camera_of(i), time_offsets) if time_offsets else 0.0)
        for i in with_ts
    }

    with_ts_sorted = sorted(with_ts, key=lambda i: (eff_ts[i["id"]], i["id"]))

    vectors = {}

    def matches(img, member):
        left, right = img["id"], member["id"]
        if abs(eff_ts[left] - eff_ts[right]) > timestamp_window:
            return False
        if moment_model:
            from .taste import extract_onnx_embedding
            for frame in (img, member):
                if frame["id"] not in vectors:
                    vectors[frame["id"]] = extract_onnx_embedding(frame["preview_path"], moment_model)
            a, b = vectors[left], vectors[right]
            if a and b:
                if len(a) != len(b):
                    raise ValueError("Inconsistent embedding dimensions")
                return sum(x * y for x, y in zip(a, b)) >= similarity
        return (hashes[left] and hashes[right]
                and hamming_distance(hashes[left], hashes[right]) <= phash_threshold)

    temporal_groups = []
    current_group   = []

    for img in with_ts_sorted:
        if not current_group:
            current_group = [img]
        elif eff_ts[img["id"]] - eff_ts[current_group[-1]["id"]] <= timestamp_window:
            current_group.append(img)
        else:
            temporal_groups.append(current_group)
            current_group = [img]
    if current_group:
        temporal_groups.append(current_group)

    final_groups = []

    for temp_group in temporal_groups:
        if len(temp_group) == 1:
            final_groups.append(temp_group)
            continue

        subgroups = []
        for img in temp_group:
            placed = False
            for sg in subgroups:
                # Compare against the anchor in embedding mode so that a
                # sequence of gradual changes cannot swallow a new pose.
                for member in (sg[:1] if moment_model else reversed(sg)):
                    if eff_ts[img["id"]] - eff_ts[member["id"]] > timestamp_window:
                        break
                    if matches(img, member):
                        sg.append(img)
                        placed = True
                        break
                if placed:
                    break
            if not placed:
                subgroups.append([img])

        final_groups.extend(subgroups)

    for img in without_ts:
        final_groups.append([img])

    result = {}
    for gid, group in enumerate(final_groups):
        members = []
        for img in group:
            members.append({
                "image_id": img["id"],
                "phash": hashes.get(img["id"]),
                "is_candidate": False,
            })
        if members:
            members[0]["is_candidate"] = True
        result[gid] = members

    log.info(
        f"Clustering: {len(images)} images -> {len(result)} groups "
        f"(avg {len(images)/max(len(result),1):.1f} per group)"
    )
    return result


def run_clustering(db, phash_threshold: int = PHASH_THRESHOLD,
                   timestamp_window: float = TIMESTAMP_WINDOW,
                   progress_callback=None,
                   time_offsets: Optional[Dict[str, float]] = None,
                   moment_model: Optional[Path] = None, similarity: float = 0.96) -> int:
    """Run clustering on all images in db and persist group assignments."""
    images = db.get_images()
    if not images:
        log.warning("No images in DB to cluster")
        return 0

    groups = cluster_images(
        images,
        phash_threshold=phash_threshold,
        timestamp_window=timestamp_window,
        time_offsets=time_offsets,
        moment_model=moment_model, similarity=similarity,
    )

    # Clear existing groups - clustering is always a full rebuild for idempotency
    with db.transaction():
        db.clear_groups()
        log.info(f"Clustering: {len(images)} images -> {len(groups)} groups")

        total = 0
        for gid, members in groups.items():
            for m in members:
                db.upsert_group_membership(
                    group_id=gid,
                    image_id=m["image_id"],
                    phash=m["phash"] or "",
                    is_candidate=m["is_candidate"],
                )
            total += 1
            if progress_callback:
                progress_callback(total, len(groups))

    return total
