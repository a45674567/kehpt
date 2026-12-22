"""Local, operator-reviewed production tags and separately consented video appearances."""

import json
import re
import time
from contextlib import contextmanager
from fractions import Fraction
from uuid import uuid4

import timing
from store import audit, require, sha

# No free-form names are inferred or copied into suggested labels.
CUES = {
    "audio-check": r"\b(?:audio|sound|microphone|dialogue|dialog)\b",
    "colour-check": r"\b(?:colou?r|saturation|exposure|white balance)\b",
    "motion-check": r"\b(?:motion|shake|stabilisation|stabilization)\b",
    "timing-check": r"\b(?:timing|sync|synchronisation|synchronization)\b",
    "caption-check": r"\b(?:captions?|subtitles?)\b",
}


def video(db, rev, fid):
    row = db.execute(
        "SELECT digest,info FROM assets WHERE rev=? AND fid=?", (rev, fid)
    ).fetchone()
    require(row, "Unknown file")
    info = json.loads(row["info"])
    require("render" in info and info.get("timeline"), "Index the video first")
    return row["digest"], info


def candidates(db, rev, fid, digest):
    for row in db.execute(
        """SELECT start_ms,end_ms,kind,body FROM spans
        WHERE rev=? AND fid=? AND kind IN ('caption','speech') ORDER BY start_ms,end_ms,kind,body""",
        (rev, fid),
    ):
        for label, rule in CUES.items():
            if re.search(rule, row["body"], re.IGNORECASE):
                key = sha(json.dumps([rev, fid, digest, label, *row]).encode())
                yield (
                    key,
                    (row["start_ms"], row["end_ms"], label, row["kind"], row["body"]),
                )


def prune(db, rev, fid, digest):
    """A changed transcript or caption cannot inherit an earlier review."""
    rows = db.execute(
        "SELECT id,evidence FROM tag_reviews WHERE rev=? AND fid=?", (rev, fid)
    ).fetchall()
    if rows:
        active = dict(candidates(db, rev, fid, digest))
        db.executemany(
            "DELETE FROM tag_reviews WHERE id=?",
            [(r["id"],) for r in rows if r["evidence"] not in active],
        )


def suggest(vault, rev, fid):
    with vault.exclusive(), vault.connect() as db:
        digest, info = video(db, rev, fid)
        clock = info["timeline"]
        first = clock["firstProxyPts"] * Fraction(clock["proxyTimeBase"])
        end = Fraction(clock["proxyEnd"])
        added = ignored = 0
        for key, (a, b, label, kind, _) in candidates(db, rev, fid, digest):
            if not (first <= Fraction(a, 1000) < Fraction(b, 1000) <= end):
                ignored += 1
                continue
            added += db.execute(
                """INSERT INTO tag_reviews
                (id,rev,fid,digest,start_ms,end_ms,label,origin,evidence,state)
                VALUES(?,?,?,?,?,?,?,?,?,'pending') ON CONFLICT(evidence) DO NOTHING""",
                (uuid4().hex, rev, fid, digest, a, b, label, kind, key),
            ).rowcount
        return {"added": added, "outsideVideo": ignored}


def queue(vault, rev, state="pending"):
    with vault.connect() as db:
        db.execute("BEGIN")
        result = []
        last = None
        for row in db.execute(
            """SELECT id,fid,digest,evidence,start_ms,end_ms,label,origin,state
            FROM tag_reviews WHERE rev=? AND state=? ORDER BY fid,start_ms,end_ms,label,origin""",
            (rev, state),
        ):
            if row["fid"] != last:
                last = row["fid"]
                excerpts = {
                    key: vals[-1]
                    for key, vals in candidates(db, rev, last, row["digest"])
                }
            entry = dict(row)
            entry.pop("digest")
            entry["excerpt"] = excerpts.get(entry.pop("evidence"))
            result.append(entry)
        return result


def decide(vault, identifier, decision):
    require(decision in ("approve", "reject", "remove"), "Invalid review action")
    with vault.exclusive(), vault.connect() as db:
        row = db.execute(
            "SELECT * FROM tag_reviews WHERE id=?", (identifier,)
        ).fetchone()
        require(row, "Unknown or superseded suggestion")
        if decision == "remove":
            db.execute("DELETE FROM tag_reviews WHERE id=?", (identifier,))
            state = "removed"
        else:
            require(row["state"] == "pending", "Suggestion already reviewed")
            state = "approved" if decision == "approve" else "rejected"
            if decision == "approve":
                digest, _ = video(db, row["rev"], row["fid"])
                require(digest == row["digest"], "Source changed")
                timing.locate(vault, row["rev"], row["fid"], row["start_ms"])
                timing.locate(vault, row["rev"], row["fid"], row["end_ms"] - 1)
            db.execute("UPDATE tag_reviews SET state=? WHERE id=?", (state, identifier))
        result = {"id": identifier, "state": state}
        audit(db, "operator", "tag-review", result)
        return result


def alias_key(alias):
    require(
        isinstance(alias, str)
        and re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]{0,47}", alias),
        "Use a short pseudonym with letters, digits, underscores or hyphens",
    )
    return alias.lower()


@contextmanager
def people_db(vault):
    # Serialize with index refresh and withdrawal. The only search index is the
    # private relational index. There are no embeddings, face crops or saved hits.
    with vault.exclusive(), vault.connect() as db:
        db.execute("PRAGMA secure_delete=ON")
        db.execute("BEGIN IMMEDIATE")
        now = int(time.time())
        expired = db.execute(
            "DELETE FROM video_consent WHERE expires<=?", (now,)
        ).rowcount
        if expired:
            audit(db, "operator", "video-consent-expired", {"count": expired})
            # A rejected edit must not undo expired permission cleanup.
            db.commit()
            db.execute("BEGIN IMMEDIATE")
        yield db, now


def grant(vault, rev, fid, alias, hours, *, confirmed=False):
    require(confirmed is True, "Confirm documented permission for this clip first")
    require(type(hours) is int and 1 <= hours <= 8760, "Choose 1 to 8760 hours")
    alias = alias_key(alias)
    with people_db(vault) as (db, now):
        digest, info = video(db, rev, fid)
        identifier = uuid4().hex
        expires = now + hours * 3600
        inserted = db.execute(
            """INSERT INTO video_consent(id,rev,fid,digest,frame_map,alias,issued,expires)
            VALUES(?,?,?,?,?,?,?,?) ON CONFLICT(rev,fid,alias) DO NOTHING""",
            (
                identifier,
                rev,
                fid,
                digest,
                info["artifacts"]["frames.bin"],
                alias,
                now,
                expires,
            ),
        ).rowcount
        require(
            inserted, "Permission already exists. Withdraw it before granting again"
        )
        audit(db, "operator", "video-consent-recorded", {"count": 1})
        return {"consent": identifier, "revision": rev, "file": fid, "expires": expires}


def mark(vault, consent, start, end, *, reviewed=False):
    require(reviewed is True, "Confirm that you reviewed this appearance")
    require(
        type(start) is int and type(end) is int and 0 <= start < end <= 10**10,
        "Use a valid millisecond interval",
    )
    with people_db(vault) as (db, _):
        row = db.execute(
            "SELECT * FROM video_consent WHERE id=?", (consent,)
        ).fetchone()
        require(row, "No active permission for this clip")
        rev, fid = row["rev"], row["fid"]
        digest, info = video(db, rev, fid)
        require(
            digest == row["digest"]
            and info["artifacts"]["frames.bin"] == row["frame_map"],
            "Review the changed timeline first",
        )
        timing.locate(vault, rev, fid, start)
        timing.locate(vault, rev, fid, end - 1)
        require(row["expires"] > int(time.time()), "Permission expired")
        identifier = uuid4().hex
        inserted = db.execute(
            """INSERT INTO appearances(id,consent,start_ms,end_ms) VALUES(?,?,?,?)
            ON CONFLICT(consent,start_ms,end_ms) DO NOTHING""",
            (identifier, consent, start, end),
        ).rowcount
        require(inserted, "Appearance already recorded")
        audit(db, "operator", "video-appearance-reviewed", {"count": 1})
        return {"id": identifier, "file": fid, "start_ms": start, "end_ms": end}


def permissions(vault, rev):
    with people_db(vault) as (db, _):
        return [
            dict(r)
            for r in db.execute(
                """SELECT c.id AS consent,c.alias,c.fid,c.issued,c.expires,
            count(a.id) AS appearances FROM video_consent c LEFT JOIN appearances a ON a.consent=c.id
            WHERE c.rev=? GROUP BY c.id ORDER BY c.alias,c.fid""",
                (rev,),
            )
        ]


def find(vault, rev, alias):
    with people_db(vault) as (db, now):
        hits = []
        for row in db.execute(
            """SELECT a.id,c.fid,a.start_ms,a.end_ms,c.frame_map,c.expires,s.info
            FROM video_consent c JOIN appearances a ON c.id=a.consent
            JOIN assets s ON s.rev=c.rev AND s.fid=c.fid AND s.digest=c.digest
            WHERE c.rev=? AND c.alias=? AND c.expires>? ORDER BY c.fid,a.start_ms,a.end_ms""",
            (rev, alias_key(alias), now),
        ):
            info = json.loads(row["info"])
            if "render" in info and info["artifacts"]["frames.bin"] == row["frame_map"]:
                hits.append(row)
        current = int(time.time())
        return [
            {k: r[k] for k in ("id", "fid", "start_ms", "end_ms")}
            for r in hits
            if r["expires"] > current
        ]


def erase(vault, action, value):
    with people_db(vault) as (db, _):
        if action == "unmark":
            removed = db.execute(
                "DELETE FROM appearances WHERE id=?", (value,)
            ).rowcount
            result = {"appearancesRemoved": removed}
        else:
            require(action in ("withdraw", "forget"), "Unknown removal action")
            where = "id=?"
            if action == "forget":
                where = "alias=?"
                value = alias_key(value)
            removed = db.execute(
                f"SELECT count(*) FROM appearances WHERE consent IN (SELECT id FROM video_consent WHERE {where})",
                (value,),
            ).fetchone()[0]
            count = db.execute(
                f"DELETE FROM video_consent WHERE {where}", (value,)
            ).rowcount
            result = {"permissionsRemoved": count, "appearancesRemoved": removed}
        audit(db, "operator", "video-" + action, result)
        return result


def commands(sub):
    tags = sub.add_parser(
        "tags", help="Review suggested production tags"
    ).add_subparsers(dest="action", required=True)
    people = sub.add_parser(
        "people", help="Private, manually reviewed video appearances"
    ).add_subparsers(dest="action", required=True)

    def add(group, name, description, *keys):
        parser = group.add_parser(name, help=description, description=description)
        for key in keys:
            parser.add_argument(key, type=int if key.endswith("_ms") else str)
        return parser

    add(
        tags, "suggest", "Propose tags from existing captions and speech", "rev", "file"
    )
    add(tags, "list", "Show the tag review queue", "rev").add_argument(
        "--state", choices=["pending", "approved", "rejected"], default="pending"
    )
    add(tags, "decide", "Review or remove one suggestion", "id").add_argument(
        "decision", choices=["approve", "reject", "remove"]
    )
    p = add(
        people,
        "grant",
        "Record permission for one pseudonym, clip and revision",
        "rev",
        "file",
        "alias",
    )
    p.add_argument("--hours", type=int, required=True)
    p.add_argument(
        "--confirmed",
        action="store_true",
        required=True,
        help="I have documented consent for local search",
    )
    add(people, "list", "List active local permissions", "rev")
    p = add(
        people,
        "mark",
        "Record a reviewed interval, exclusive end",
        "consent",
        "start_ms",
        "end_ms",
    )
    p.add_argument(
        "--reviewed",
        required=True,
        action="store_true",
        help="I reviewed this appearance",
    )
    add(people, "find", "Find reviewed appearances for one pseudonym", "rev", "alias")
    add(people, "unmark", "Remove one appearance", "identifier")
    add(
        people,
        "withdraw",
        "Delete one permission and all its appearances",
        "identifier",
    )
    add(
        people,
        "forget",
        "Remove a pseudonym across every revision in this workspace",
        "alias",
    )


def run(vault, a):
    if a.cmd == "tags":
        if a.action == "suggest":
            return suggest(vault, a.rev, a.file)
        if a.action == "list":
            return queue(vault, a.rev, a.state)
        return decide(vault, a.id, a.decision)
    match a.action:
        case "grant":
            return grant(vault, a.rev, a.file, a.alias, a.hours, confirmed=a.confirmed)
        case "list":
            return permissions(vault, a.rev)
        case "mark":
            return mark(vault, a.consent, a.start_ms, a.end_ms, reviewed=a.reviewed)
        case "find":
            return find(vault, a.rev, a.alias)
        case "forget":
            return erase(vault, a.action, a.alias)
        case _:
            return erase(vault, a.action, a.identifier)
