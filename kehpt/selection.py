"""
selection.py — Selection engine.

Translates per-image quality scores into a binary keep/reject set.

Algorithm:
  1. Human overrides (from the review UI) are authoritative. They are
     carried over unchanged and count toward the keep target.
  2. Within each duplicate group, elect the highest-scoring image as the
     group candidate. A group that already contains a human-kept image is
     skipped, and human-rejected images are never elected.
  3. Across all group candidates, rank by composite score.
  4. Apply target: top N% or top K images are selected (minus the images
     the human already kept).

Non-candidates in a group are rejected as "duplicate-inferior". Note that
this does not guarantee every group has a keeper: with a small target, whole
groups can fall below the cut.

Maybe tier: a group's best frame that narrowly misses the cut (within
`maybe_margin` of the threshold composite, and with no hard defect such as a
blink or a soft/under-exposed frame) is not rejected outright. It gets a
yellow label and no pick/reject flag, so it surfaces for a second look in
Lightroom and under the review UI's Maybe filter. At most half as many Maybes
as keepers are produced. A Maybe is not kept: `selected` stays 0.

Also computes a confidence score per decision.
"""

import logging
import math
from typing import Optional

log = logging.getLogger("kehpt.selection")

GENRE_DEFAULT_TARGETS = {
    "wedding":     20,
    "portrait":    30,
    "event":       20,
    "sport":       25,
    "landscape":   40,
    "documentary": 25,
    "general":     25,
}

# Maybe tier
MAYBE_MARGIN       = 0.05   # composite distance below the cut still "borderline"
MAYBE_MAX_FRACTION = 0.5    # cap: Maybes <= this fraction of the keep target
MAYBE_LABEL        = "yellow"
MAYBE_REASON       = "maybe (group best, just below the cut)"

CONFIDENCE_HIGH   = 0.80
CONFIDENCE_MEDIUM = 0.60
CONFIDENCE_LOW    = 0.40


def _confidence_from_score(score: float, threshold: float) -> float:
    """Estimate decision confidence based on distance from decision threshold."""
    distance   = abs(score - threshold)
    confidence = 1.0 - 1.0 / (1.0 + math.exp(distance * 15 - 3))
    return round(min(0.99, max(0.50, confidence)), 3)


def _elect_group_candidates(scored_images: list, groups: dict,
                            forced_keep=frozenset(),
                            forced_reject=frozenset()) -> set:
    """Within each group, elect the image with the highest composite score.

    forced_keep / forced_reject are image ids with a human decision. A group
    holding a forced keep needs no AI candidate; forced rejects are never
    elected.
    """
    score_map = {row["id"]: row["composite"] or 0.0 for row in scored_images}
    elected = set()

    for gid, members in groups.items():
        member_ids = [m["image_id"] for m in members]
        if not member_ids:
            continue
        if any(iid in forced_keep for iid in member_ids):
            continue
        eligible = [iid for iid in member_ids if iid not in forced_reject]
        if not eligible:
            continue
        best_id = max(eligible, key=lambda iid: score_map.get(iid, 0.0))
        elected.add(best_id)

    return elected


def is_maybe(row) -> bool:
    """True for an AI-assigned Maybe: not kept, yellow, unflagged, no human call."""
    try:
        return (not row["selected"]
                and (row["colour_label"] or "") == MAYBE_LABEL
                and not (row["pick_flag"] or "")
                and not row["human_override"])
    except (KeyError, IndexError, TypeError):
        return False


def _has_hard_defect(row) -> bool:
    return bool(row["blink_flag"]
                or (row["sharpness"] or 0) < 0.25
                or (row["exposure"] or 0) < 0.25)


def _pick_maybes(candidates_sorted, ai_keep_n, keep_n, threshold_score,
                 maybe_margin) -> set:
    """Choose borderline group-bests just below the cut."""
    if not maybe_margin or maybe_margin <= 0 or ai_keep_n <= 0:
        return set()
    cap = max(1, int(round(keep_n * MAYBE_MAX_FRACTION)))
    maybes = set()
    for row in candidates_sorted[ai_keep_n:]:
        if len(maybes) >= cap:
            break
        if (row["composite"] or 0.0) < threshold_score - maybe_margin:
            break  # sorted descending: nothing further can qualify
        if _has_hard_defect(row):
            continue
        maybes.add(row["id"])
    return maybes


def _star_for(score: float) -> int:
    if score >= 0.85:
        return 5
    if score >= 0.70:
        return 4
    if score >= 0.55:
        return 3
    return 2


def run_selection(
    db,
    genre: str = "general",
    target_pct: Optional[float] = None,
    target_count: Optional[int] = None,
    progress_callback=None,
    maybe_margin: float = MAYBE_MARGIN,
) -> dict:
    """Run selection over all scored images."""
    with db.transaction():
        return _select(db, genre, target_pct, target_count, progress_callback, maybe_margin)


def _select(db, genre, target_pct, target_count, progress_callback, maybe_margin):
    scored = db.get_scores()
    if not scored:
        log.warning("No scored images — run scoring first")
        return {"kept": 0, "rejected": 0, "maybe": 0, "threshold_score": 0.0}

    # Capture the photographer's manual decisions BEFORE clearing, so a
    # re-cull never throws them away.
    scored_ids = {row["id"] for row in scored}
    overrides = {
        iid: o for iid, o in db.get_human_overrides().items()
        if iid in scored_ids
    }
    forced_keep   = {iid for iid, o in overrides.items() if o["selected"]}
    forced_reject = {iid for iid, o in overrides.items() if not o["selected"]}

    # Clear existing selections for idempotent re-runs
    db.clear_selections()

    groups = db.get_groups()
    if not groups:
        log.warning("No groups — run clustering first")
        groups = {i: [{"image_id": row["id"], "is_candidate": True}]
                  for i, row in enumerate(scored)}

    total = len(scored)

    elected = _elect_group_candidates(
        scored, groups, forced_keep=forced_keep, forced_reject=forced_reject
    )

    if target_count is not None:
        keep_n = int(target_count)
    elif target_pct is not None:
        keep_n = max(1, int(total * target_pct / 100))
    else:
        default_pct = GENRE_DEFAULT_TARGETS.get(genre, 25)
        keep_n = max(1, int(total * default_pct / 100))

    keep_n = min(keep_n, total)
    # Images the human already kept use up part of the quota.
    ai_keep_n = max(0, keep_n - len(forced_keep))

    candidates = [row for row in scored if row["id"] in elected]
    candidates_sorted = sorted(
        candidates, key=lambda r: r["composite"] or 0.0, reverse=True
    )

    selected_candidates = candidates_sorted[:ai_keep_n]
    threshold_score = (
        selected_candidates[-1]["composite"]
        if selected_candidates else 0.0
    )

    selected_ids = {row["id"] for row in selected_candidates}
    maybe_ids = _pick_maybes(candidates_sorted, ai_keep_n, keep_n,
                             threshold_score, maybe_margin)

    kept = 0
    rejected = 0
    maybes = 0

    for row in scored:
        img_id = row["id"]

        if img_id in overrides:
            o = overrides[img_id]
            db.upsert_selection(img_id, {
                "selected":       1 if o["selected"] else 0,
                "star":           o["star"],
                "colour_label":   o["colour_label"],
                "pick_flag":      o["pick_flag"],
                "reason":         o["reason"],
                "ai_confidence":  o["ai_confidence"],
                "human_override": 1,
            })
            if o["selected"]:
                kept += 1
            else:
                rejected += 1
            if progress_callback:
                progress_callback(kept + rejected, total)
            continue

        score     = row["composite"] or 0.0
        is_cand   = img_id in elected
        is_sel    = img_id in selected_ids

        if img_id in maybe_ids:
            db.upsert_selection(img_id, {
                "selected":       0,
                "star":           0,
                "colour_label":   MAYBE_LABEL,
                "pick_flag":      "",
                "reason":         MAYBE_REASON,
                "ai_confidence":  _confidence_from_score(
                    score, threshold_score or 0.25),
                "human_override": 0,
            })
            rejected += 1   # "rejected" counts every non-kept frame
            maybes += 1
            if progress_callback:
                progress_callback(kept + rejected, total)
            continue

        confidence = _confidence_from_score(score, threshold_score or 0.25)

        star = _star_for(score) if is_sel else 0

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
        f"(threshold composite: {threshold_score:.3f}, "
        f"{maybes} maybe, "
        f"{len(overrides)} human overrides preserved)"
    )
    return {
        "kept": kept,
        "rejected": rejected,      # every non-kept frame, Maybes included
        "maybe": maybes,
        "threshold_score": threshold_score,
    }
