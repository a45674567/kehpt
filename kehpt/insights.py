"""
insights.py — What your review corrections say about your taste.

Every time you overrule Kehpt in `kehpt review` (keep a frame it rejected, or
reject one it kept) the project records it. This module reads those calls
back and answers: where do you and the scoring engine disagree, and which
scoring weight would close the gap?

It only reads. Nothing here changes a score, a weight or a selection; the
suggestions are advice for you to act on (or ignore).

How the calls are read
----------------------
The corrections table can hold several rows per frame (a frame toggled
twice has two). Only the FIRST row for a frame knows what the AI originally
decided, so that is the AI's call. Your call is the frame's current state.

  rescued    the AI rejected it, you kept it
  overruled  the AI kept it, you rejected it
  reverted   you changed your mind and ended up agreeing with the AI
  confirmed  you rated a frame the AI had kept (a keep you agreed with)
"""

from typing import Dict, List, Optional

FACTORS = ("sharpness", "exposure", "expression", "composite")

# Fewest disagreements before any suggestion is made, and the fewest frames
# in a group before that group's averages are trusted.
MIN_DISAGREEMENTS = 5
MIN_GROUP = 3
# How far below the AI's usual keeper a group must sit (on a 0-1 scale)
# before it is worth mentioning.
GAP = 0.10
# Share of a group that is blinking before it is worth mentioning.
BLINK_SHARE = 0.40

_SQL = """
    SELECT i.id, i.filename,
           s.selected, s.human_override, s.star,
           sc.sharpness, sc.exposure, sc.expression, sc.composite,
           sc.blink_flag, sc.face_count,
           (SELECT c.ai_decision FROM corrections c
             WHERE c.image_id = i.id ORDER BY c.id ASC LIMIT 1) AS ai_first
    FROM images i
    JOIN selections s ON s.image_id = i.id
    LEFT JOIN scores sc ON sc.image_id = i.id
"""


def classify(row) -> str:
    """Return rescued / overruled / reverted / confirmed / ai_kept / ai_rejected."""
    selected = 1 if row["selected"] else 0
    if not row["human_override"]:
        return "ai_kept" if selected else "ai_rejected"
    ai = row["ai_first"]
    if ai is None:
        # Rated a frame the AI had kept: no correction row is written.
        return "confirmed"
    if ai == selected:
        return "reverted"
    return "rescued" if selected else "overruled"


def _mean(values) -> Optional[float]:
    vals = [v for v in values if v is not None]
    return round(sum(vals) / len(vals), 4) if vals else None


def _profile(rows) -> Dict:
    out = {"count": len(rows)}
    for f in FACTORS:
        out[f] = _mean(r[f] for r in rows)
    out["blink_share"] = (
        round(sum(1 for r in rows if r["blink_flag"]) / len(rows), 4)
        if rows else None)
    return out


def analyse(db) -> Dict:
    """Summarise the photographer's calls against the AI's, from a project DB."""
    groups: Dict[str, list] = {k: [] for k in (
        "rescued", "overruled", "reverted", "confirmed",
        "ai_kept", "ai_rejected")}
    for row in db.conn.execute(_SQL).fetchall():
        groups[classify(row)].append(row)

    decided = sum(len(groups[k]) for k in
                  ("rescued", "overruled", "reverted", "confirmed"))
    disagreements = len(groups["rescued"]) + len(groups["overruled"])
    rescued_stars = [r["star"] for r in groups["rescued"] if r["star"]]

    return {
        "total": sum(len(v) for v in groups.values()),
        "decided": decided,
        "disagreements": disagreements,
        "agreement_rate": (round(1 - disagreements / decided, 4)
                           if decided else None),
        "counts": {k: len(v) for k, v in groups.items()},
        "avg_stars_rescued": _mean(rescued_stars),
        "profiles": {k: _profile(v) for k, v in groups.items()
                     if k in ("rescued", "overruled", "ai_kept")},
    }


def _advise(result: Dict, genre: str, weights: Optional[Dict[str, float]]):
    """Return (notes, adjustments) for `analyse()` output.

    `weights` is the full set currently in force (genre plus overrides);
    it defaults to the genre's own. An adjustment is one weight moved one
    STEP in the direction the notes recommend.
    """
    from .weights import genre_weights, STEP

    if result["disagreements"] < MIN_DISAGREEMENTS:
        return [], []
    base = result["profiles"]["ai_kept"]
    if base["count"] < MIN_GROUP:
        return [], []
    w = weights or genre_weights(genre)
    notes: List[str] = []
    adjustments: List[Dict] = []

    resc = result["profiles"]["rescued"]
    over = result["profiles"]["overruled"]

    def move(name: str, direction: str):
        cur = w[name]
        new = cur - STEP if direction == "lower" else cur + STEP
        adjustments.append({"weight": name, "direction": direction,
                            "current": round(cur, 4),
                            "proposed": round(min(1.0, max(0.0, new)), 4)})

    def gap(group, f):
        """How far below the AI's usual keeper this group sits on `f`."""
        if (group["count"] < MIN_GROUP or group[f] is None
                or base[f] is None or w[f] == 0):
            return 0.0
        return base[f] - group[f]

    for f in ("sharpness", "exposure", "expression"):
        lower = gap(resc, f) >= GAP     # you keep frames that are weak on f
        raise_ = gap(over, f) >= GAP    # you reject frames that are weak on f
        if lower and raise_:
            notes.append(
                f"Mixed signal on {f}: you keep some frames the AI rejects "
                f"for low {f} ({resc[f]:.2f}) and reject others it keeps "
                f"({over[f]:.2f}), against {base[f]:.2f} for its usual "
                f"keeper. No change suggested; {f} alone doesn't explain "
                f"your calls.")
        elif lower:
            notes.append(
                f"You keep frames the AI rejects even when their {f} is "
                f"lower than its usual keeper ({resc[f]:.2f} vs "
                f"{base[f]:.2f}). Consider lowering the {f} weight "
                f"(now {w[f]:.2f} for {genre}).")
            move(f, "lower")
        elif raise_:
            notes.append(
                f"You reject frames the AI keeps when their {f} is low "
                f"({over[f]:.2f} vs {base[f]:.2f} for its usual keeper). "
                f"Consider raising the {f} weight "
                f"(now {w[f]:.2f} for {genre}).")
            move(f, "raise")

    if (resc["count"] >= MIN_GROUP and (resc["blink_share"] or 0) >= BLINK_SHARE
            and w["blink_penalty"] > 0):
        notes.append(
            f"{resc['blink_share']:.0%} of the frames you rescued were "
            f"flagged as blinks. Consider lowering the blink penalty "
            f"(now {w['blink_penalty']:.2f} for {genre}).")
        move("blink_penalty", "lower")
    return notes, adjustments


def suggest(result: Dict, genre: str = "general",
            weights: Optional[Dict[str, float]] = None) -> List[str]:
    """Plain-English suggestions from `analyse()` output. May be empty."""
    return _advise(result, genre, weights)[0]


def adjustments(result: Dict, genre: str = "general",
                weights: Optional[Dict[str, float]] = None) -> List[Dict]:
    """The weight changes `suggest()` recommends, one step each. May be empty."""
    return _advise(result, genre, weights)[1]


def calls_since(db, since: Optional[float]) -> int:
    """How many review calls were recorded after `since` (all, if None)."""
    if since is None:
        return db.conn.execute("SELECT COUNT(*) FROM corrections").fetchone()[0]
    return db.conn.execute(
        "SELECT COUNT(*) FROM corrections WHERE corrected_at > ?",
        (since,)).fetchone()[0]
