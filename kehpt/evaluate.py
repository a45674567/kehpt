"""
evaluate.py — Measure how well Kehpt's picks match a photographer's own.

Given a culled project and a "ground truth" of the frames the photographer
actually kept, report precision / recall / F1, plus a burst-aware recall
(a miss does not count if Kehpt kept another frame from the same burst,
since near-duplicates are often interchangeable).

Ground truth can be any of:
  * a folder of exported picks (e.g. the final JPEGs you delivered) —
    matched by filename stem, so IMG_0042.jpg matches IMG_0042.CR3
  * a CSV with a `filename` column and an optional keep/selected/pick column
  * a plain text file with one filename per line (# comments allowed)
"""

import csv
from pathlib import Path
from typing import Dict, List, Set

_TRUTHY = {"1", "true", "yes", "y", "keep", "kept", "pick", "picked"}
_KEEP_COLUMNS = ("keep", "selected", "pick", "kept")
_NAME_COLUMNS = ("filename", "file", "name")
_IGNORED_SUFFIXES = {".xmp", ".csv", ".json", ".txt", ".db", ".md"}


def normalise(name: str) -> str:
    """Filename -> lowercase stem, so a JPEG export matches its RAW original."""
    return Path(str(name).strip()).stem.lower()


def load_truth(path) -> Set[str]:
    """Load ground-truth keeper stems from a folder, CSV or text file."""
    p = Path(path)
    if not p.exists():
        raise FileNotFoundError(f"Ground truth not found: {p}")

    if p.is_dir():
        return {
            normalise(f.name)
            for f in p.rglob("*")
            if f.is_file()
            and not f.name.startswith(".")
            and f.suffix.lower() not in _IGNORED_SUFFIXES
        }

    if p.suffix.lower() == ".csv":
        with open(p, newline="", encoding="utf-8-sig") as fh:
            reader = csv.DictReader(fh)
            fields = {(c or "").strip().lower(): c for c in (reader.fieldnames or [])}
            name_col = next((fields[c] for c in _NAME_COLUMNS if c in fields), None)
            if name_col is None:
                raise ValueError(
                    "CSV ground truth needs a 'filename' column "
                    f"(found: {', '.join(fields) or 'none'})"
                )
            keep_col = next((fields[c] for c in _KEEP_COLUMNS if c in fields), None)
            out = set()
            for row in reader:
                if keep_col is not None:
                    if (row.get(keep_col) or "").strip().lower() not in _TRUTHY:
                        continue
                value = (row.get(name_col) or "").strip()
                if value:
                    out.add(normalise(value))
            return out

    lines = p.read_text(encoding="utf-8").splitlines()
    return {
        normalise(line) for line in lines
        if line.strip() and not line.strip().startswith("#")
    }


def evaluate(db, truth: Set[str], min_stars: int = 0,
             max_listed: int = 10) -> Dict:
    """Compare Kehpt's current selections against the ground-truth stems.

    min_stars (0-5, inclusive) restricts Kehpt's side of the comparison to
    picks rated at least that many stars, the same filter `copy-picks`
    uses. Unrated frames count as 0 stars.
    """
    if not 0 <= min_stars <= 5:
        raise ValueError("min_stars must be between 0 and 5")
    rows = [dict(r) for r in db.get_selections()]
    if not rows:
        raise ValueError("No selections in project — run `kehpt cull` first.")

    by_stem: Dict[str, List[dict]] = {}
    for r in rows:
        by_stem.setdefault(normalise(r["filename"]), []).append(r)

    project_stems = set(by_stem)
    matched_truth = truth & project_stems
    unmatched_truth = sorted(truth - project_stems)

    kept_stems = {
        s for s, rs in by_stem.items()
        if any(r["selected"] and (r["star"] or 0) >= min_stars for r in rs)
    }

    tp = matched_truth & kept_stems
    fn = matched_truth - kept_stems
    fp = kept_stems - truth

    precision = len(tp) / len(kept_stems) if kept_stems else 0.0
    recall = len(tp) / len(matched_truth) if matched_truth else 0.0
    f1 = (2 * precision * recall / (precision + recall)) if (precision + recall) else 0.0

    # Burst-aware recall: a truth frame counts as covered if Kehpt kept it,
    # or kept ANY frame from the same duplicate group.
    kept_groups = {r["group_id"] for r in rows
                   if r["selected"] and r["group_id"] is not None}
    covered = 0
    for stem in matched_truth:
        if stem in kept_stems:
            covered += 1
            continue
        gids = {r["group_id"] for r in by_stem[stem] if r["group_id"] is not None}
        if gids & kept_groups:
            covered += 1
    group_recall = covered / len(matched_truth) if matched_truth else 0.0

    def describe(stem: str) -> dict:
        best = max(by_stem[stem], key=lambda r: r["composite"] or 0.0)
        return {
            "filename": best["filename"],
            "composite": best["composite"],
            "reason": best["reason"],
        }

    missed = sorted((describe(s) for s in fn),
                    key=lambda d: -(d["composite"] or 0.0))
    extra = sorted((describe(s) for s in fp),
                   key=lambda d: -(d["composite"] or 0.0))

    return {
        "project_images": len(project_stems),
        "min_stars": min_stars,
        "kehpt_kept": len(kept_stems),
        "truth_total": len(truth),
        "truth_matched": len(matched_truth),
        "truth_unmatched": len(unmatched_truth),
        "unmatched_examples": unmatched_truth[:max_listed],
        "true_positives": len(tp),
        "false_positives": len(fp),
        "false_negatives": len(fn),
        "precision": round(precision, 4),
        "recall": round(recall, 4),
        "f1": round(f1, 4),
        "group_recall": round(group_recall, 4),
        "missed": missed[:max_listed],
        "extra": extra[:max_listed],
    }
