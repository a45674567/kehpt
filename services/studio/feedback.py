"""Local comment attachments and invitation-scoped mention routing."""

import base64
import hashlib
import json
import re
import time

MAX_FILE = 2 * 1024 * 1024
MAX_PER_GRANT = 32 * 1024 * 1024
MAX_NOTE_REQUEST = ((MAX_FILE + 2) // 3) * 4 + 32768

SCHEMA = """
CREATE TABLE IF NOT EXISTS attachments(
 note TEXT PRIMARY KEY REFERENCES notes(id) ON DELETE CASCADE,
 name TEXT NOT NULL, digest TEXT NOT NULL, data BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS review_handles(
 grant_id TEXT PRIMARY KEY REFERENCES grants(id) ON DELETE CASCADE,
 rev TEXT NOT NULL, handle TEXT NOT NULL, UNIQUE(rev,handle));
CREATE TABLE IF NOT EXISTS mentions(
 note TEXT PRIMARY KEY REFERENCES notes(id) ON DELETE CASCADE,
 recipient TEXT NOT NULL REFERENCES review_handles(grant_id) ON DELETE CASCADE);
CREATE INDEX IF NOT EXISTS mention_recipient ON mentions(recipient);
"""


def handle(value):
    if not re.fullmatch(r"@?[a-zA-Z][a-zA-Z0-9_-]{0,31}", value):
        raise ValueError("Use a short review handle starting with a letter")
    return value.removeprefix("@").lower()


def register(db, gid, rev, name):
    if db.execute(
        "SELECT 1 FROM review_handles WHERE rev=? AND handle=?", (rev, name)
    ).fetchone():
        raise ValueError("Handle already assigned on this revision")
    db.execute("INSERT INTO review_handles VALUES(?,?,?)", (gid, rev, name))


def recipient(db, rev, fid, internal, name, issuer):
    row = db.execute(
        """SELECT g.* FROM review_handles h JOIN grants g ON g.id=h.grant_id AND g.rev=h.rev
        LEFT JOIN people p ON p.subject=g.subject
        WHERE h.rev=? AND h.handle=? AND g.enabled=1 AND g.expires>?
        AND (g.subject IS NULL OR p.active=1)""",
        (rev, name, int(time.time())),
    ).fetchone()
    if row and (not internal or row["role"] == "staff"):
        scope = json.loads(row["scope"])
        if fid in scope["files"] and (
            not scope.get("issuer")
            or (
                issuer
                and issuer.issuer == scope["issuer"]
                and issuer.audience == scope["audience"]
            )
        ):
            return row["id"], row["subject"]
    raise ValueError("Mention unavailable for this comment")


def inbox(db, grant):
    allowed = set(grant["files"])
    return [
        dict(r)
        for r in db.execute(
            """SELECT n.fid,n.id,n.start_ms FROM mentions m JOIN notes n ON n.id=m.note
        WHERE m.recipient=? AND n.rev=? AND n.internal<=? ORDER BY n.rowid DESC""",
            (grant["id"], grant["rev"], int(grant["role"] == "staff")),
        )
        if r["fid"] in allowed
    ]


def digest(data):
    return hashlib.sha256(data).hexdigest()


def extension(name):
    # Never take a filesystem path or a response header from the uploader.
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9 _-]{0,89}\.(?i:png|jpe?g|txt)", name):
        raise ValueError("Use a simple PNG, JPEG or TXT filename")
    return name.rsplit(".", 1)[1].lower()


def decode(upload):
    ext = extension(upload.name)
    data = base64.b64decode(upload.data, validate=True)
    if not 0 < len(data) <= MAX_FILE:
        raise ValueError("Empty or oversized attachment")
    if ext == "txt":
        data.decode("utf-8")
        valid = b"\0" not in data
    elif ext == "png":
        valid = data.startswith(b"\x89PNG\r\n\x1a\n") and data.endswith(
            b"IEND\xaeB\x60\x82"
        )
    else:
        valid = data.startswith(b"\xff\xd8\xff") and data.endswith(b"\xff\xd9")
    if not valid:
        raise ValueError("Unexpected attachment content")
    return upload.name, digest(data), data


def checked(data, expected):
    if digest(data) != expected:
        raise ValueError("Attachment verification failed")
    return data


def has_space(db, gid, size):
    used = db.execute(
        """SELECT COALESCE(SUM(length(a.data)),0) FROM attachments a
        JOIN notes n ON n.id=a.note WHERE n.author=?""",
        (gid,),
    ).fetchone()[0]
    return used + size <= MAX_PER_GRANT


def matches(db, note_id, upload, name):
    stored = db.execute(
        "SELECT name,digest FROM attachments WHERE note=?", (note_id,)
    ).fetchone()
    route = db.execute(
        """SELECT h.handle FROM mentions m JOIN review_handles h
        ON m.recipient=h.grant_id WHERE m.note=?""",
        (note_id,),
    ).fetchone()
    return (tuple(stored) if stored else None) == (upload[:2] if upload else None) and (
        route[0] if route else None
    ) == name


def entries(db, grant, fid):
    results = []
    for row in db.execute(
        """SELECT n.id,n.kind,n.body,n.start_ms,n.end_ms,n.region,n.parent,n.internal,n.created,
         a.name,a.digest,length(a.data) AS size,m.note AS mentioned
         FROM notes n LEFT JOIN attachments a ON a.note=n.id AND ?
         LEFT JOIN mentions m ON m.note=n.id AND m.recipient=?
         WHERE n.rev=? AND n.fid=? AND n.internal<=? ORDER BY n.rowid""",
        (
            int(grant.get("attachments", False)),
            grant["id"],
            grant["rev"],
            fid,
            int(grant["role"] == "staff"),
        ),
    ):
        entry = dict(row)
        name, checksum, size = (entry.pop(k) for k in ("name", "digest", "size"))
        if name:
            entry["attachment"] = {"name": name, "sha256": checksum, "bytes": size}
        entry["mentioned"] = bool(entry["mentioned"])
        results.append(entry)
    return results
