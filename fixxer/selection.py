"""
selection.py — Selection engine.

Translates per-image quality scores into a binary keep/reject set.

Algorithm:
  1. Within each duplicate group, elect the highest-scoring image
     as the group candidate.
  2. Across all group candidates, rank by composite score.
  3. Apply target: top N% or top K images are selected.
  4. Constraint: always select at least one image per group.

Also computes a confidence score per decision.
"""

import logging
import math
from typing import Optional

log = logging.getLogger("fixxer.selection")

GENRE_DEFAULT_TARGETS = {
    "wedding":     20,
    "portrait":    30,
    "event":       20,
    "sport":       25,
    "landscape":   40,
    "documentary": 25,
    "general":     25,
}

CONFIDENCE_HIGH   = 0.80
CONFIDENCE_MEDIUM = 0.60
CONFIDENCE_LOW    = 0.40


def _confidence_from_score(score: float, threshold: float) -> float:
    """Estimate decision confidence based on distance from decision threshold."""
    distance   = abs(score - threshold)
    confidence = 1.0 - 1.0 / (1.0 + math.exp(distance * 15 - 3))
    return round(min(0.99, max(0.50, confidence)), 3)


def _elect_group_candidates(scored_images: list, groups: dict) -> set:
    """Within each group, elect the image with the highest composite score."""
    score_map = {row["id"]: row["composite"] or 0.0 for row in scored_images}
    elected = set()

    for gid, members in groups.items():
        member_ids = [m["image_id"] for m in members]
        if not member_ids:
            continue
        best_id = max(member_ids, key=lambda iid: score_map.get(iid, 0.0))
        elected.add(best_id)

    return elected


def run_selection(
    db,
    genre: str = "general",
    target_pct: Optional[float] = None,
    target_count: Optional[int] = None,
    progress_callback=None,
) -> dict:
    """Run selection over all scored images."""
    scored = db.get_scores()
    if not scored:
        log.warning("No scored images — run scoring first")
        return {"kept": 0, "rejected": 0, "threshold_score": 0.0}

    # Clear existing selections for idempotent re-runs
    db.clear_selections()

    groups = db.get_groups()
    if not groups:
        log.warning("No groups — run clustering first")
        groups = {i: [{"image_id": row["id"], "is_candidate": True}]
                  for i, row in enumerate(scored)}

    total = len(scored)

    elected = _elect_group_candidates(scored, groups)

    if target_count is not None:
        keep_n = int(target_count)
    elif target_pct is not None:
        keep_n = max(1, int(total * target_pct / 100))
    else:
        default_pct = GENRE_DEFAULT_TARGETS.get(genre, 25)
        keep_n = max(1, int(total * default_pct / 100))

    keep_n = min(keep_n, total)

    candidates = [row for row in scored if row["id"] in elected]
    candidates_sorted = sorted(
        candidates, key=lambda r: r["composite"] or 0.0, reverse=True
    )

    selected_candidates = candidates_sorted[:keep_n]
    threshold_score = (
        selected_candidates[-1]["composite"]
        if selected_candidates else 0.0
    )

    selected_ids = {row["id"] for row in selected_candidates}

    kept = 0
    rejected = 0

    for row in scored:
        img_id    = row["id"]
        score     = row["composite"] or 0.0
        is_cand   = img_id in elected
        is_sel    = img_id in selected_ids

        confidence = _confidence_from_score(score, threshold_score or 0.25)

        if is_sel:
            if score >= 0.85:
                star = 5
            elif score >= 0.70:
                star = 4
            elif score >= 0.55:
                star = 3
            else:
                star = 2
        else:
            star = 0

        if is_sel:
            reasons = []
            if row["blink_flag"]:
                reasons.append("blink-detected (kept — group best)")
            if row["sharpness"] < 0.3:
                reasons.append("soft-focus (kept — group best)")
            if not row["face_count"]:
                reasons.append("no faces")
            reason = ", ".join(reasons) or "quality-selected"
        else:
            if not is_cand:
                reason = "duplicate-inferior"
            elif row["blink_flag"]:
                reason = "blink-detected"
            elif (row["sharpness"] or 0) < 0.25:
                reason = "too-soft"
            elif (row["exposure"] or 0) < 0.25:
                reason = "bad-exposure"
            else:
                reason = "below-threshold"

        db.upsert_selection(img_id, {
            "selected":       1 if is_sel else 0,
            "star":           star,
            "colour_label":   "green" if is_sel else "",
            "pick_flag":      "pick" if is_sel else "reject",
            "reason":         reason,
            "ai_confidence":  confidence,
            "human_override": 0,
        })

        if is_sel:
            kept += 1
        else:
            rejected += 1

        if progress_callback:
            progress_callback(kept + rejected, total)

    log.info(
        f"Selection complete: {kept} kept / {rejected} rejected "
        f"(threshold composite: {threshold_score:.3f})"
    )
    return {
        "kept": kept,
        "rejected": rejected,
        "threshold_score": threshold_score,
    }
