"""
stats.py — Shoot summary from the EXIF data Fixxer already stored.

Answers "what did I shoot this with, and where did my keepers come from?":
camera / lens / focal-length / ISO breakdowns, each with the share of frames
Fixxer kept, so a photographer can spot e.g. that most keepers were shot on
the 70-200 at ISO 1600.
"""

from collections import OrderedDict
from typing import Dict, Optional

FOCAL_BUCKETS = [
    (0,   24,  "ultra-wide (<24mm)"),
    (24,  35,  "wide (24-34mm)"),
    (35,  70,  "standard (35-69mm)"),
    (70,  135, "short tele (70-134mm)"),
    (135, 300, "tele (135-299mm)"),
    (300, 10**6, "super-tele (300mm+)"),
]
ISO_BUCKETS = [
    (0,    401,   "ISO <=400"),
    (401,  1601,  "ISO 401-1600"),
    (1601, 6401,  "ISO 1601-6400"),
    (6401, 10**9, "ISO >6400"),
]


def _bucket(value: Optional[float], buckets) -> Optional[str]:
    if value is None:
        return None
    for lo, hi, label in buckets:
        if lo <= value < hi:
            return label
    return None


def _tally(rows, key_fn, order=None) -> "OrderedDict[str, dict]":
    out: Dict[str, dict] = {}
    for r in rows:
        key = key_fn(r)
        if key is None:
            continue
        slot = out.setdefault(key, {"count": 0, "kept": 0})
        slot["count"] += 1
        slot["kept"] += 1 if r["selected"] else 0
    for slot in out.values():
        slot["keep_rate"] = round(slot["kept"] / slot["count"], 4)
    if order:
        ordered = OrderedDict((k, out[k]) for k in order if k in out)
        return ordered
    return OrderedDict(sorted(out.items(), key=lambda kv: -kv[1]["count"]))


def exif_stats(db) -> Dict:
    """Summarise cameras, lenses, focal lengths and ISO, with keep rates."""
    rows = [dict(r) for r in db.conn.execute("""
        SELECT i.camera, i.lens, i.iso, i.focal_mm,
               COALESCE(sel.selected, 0) AS selected
        FROM images i
        LEFT JOIN selections sel ON sel.image_id = i.id
    """).fetchall()]

    total = len(rows)
    kept = sum(1 for r in rows if r["selected"])

    return {
        "total": total,
        "kept": kept,
        "cameras": _tally(rows, lambda r: r["camera"]),
        "lenses": _tally(rows, lambda r: r["lens"]),
        "focal_lengths": _tally(
            rows, lambda r: _bucket(r["focal_mm"], FOCAL_BUCKETS),
            order=[b[2] for b in FOCAL_BUCKETS]),
        "iso": _tally(
            rows, lambda r: _bucket(r["iso"], ISO_BUCKETS),
            order=[b[2] for b in ISO_BUCKETS]),
        "no_exif": sum(1 for r in rows
                       if not r["camera"] and not r["lens"]
                       and r["iso"] is None and r["focal_mm"] is None),
    }
