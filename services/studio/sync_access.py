"""Coordinator checks shared by ticket issuance, transfer and publication."""

import policy

LIMIT = 16 * 1024 * 1024


class Denied(ValueError):
    def __init__(self):
        super().__init__("Sync ticket unavailable")


def allowed(db, base, fid, editor):
    if not db.execute(
        "SELECT 1 FROM people WHERE subject=? AND active=1", (editor,)
    ).fetchone() or policy.denied(db, base, fid, editor) & {
        "view",
        "original",
        "metadata",
    }:
        raise Denied()


def check(db, identifier, now):
    row = db.execute(
        """SELECT e.*,t.disabled,t.fid,m.id IS NOT NULL AS media FROM sync_tickets t LEFT JOIN sync_media m ON m.id=t.id
        JOIN edits e ON e.id=t.id WHERE t.id=?""",
        (identifier,),
    ).fetchone()
    if (
        not row
        or row["disabled"]
        or row["expires"] <= now
        or row["state"] in ("released", "revoked")
    ):
        raise Denied()
    allowed(db, row["base"], row["fid"], row["editor"])
    return row


def check_promotion(db, row, now):
    check(db, row["id"], now)
    locked = db.execute(
        """SELECT 1 FROM edits e WHERE project=? AND path=? AND
        state IN ('open','ready') AND fence IS NULL AND expires>?
        AND NOT EXISTS(SELECT 1 FROM sync_tickets t WHERE t.id=e.id)""",
        (row["project"], row["path"], now),
    ).fetchone()
    return "active file lock" if locked else None
