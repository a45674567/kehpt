"""Loopback review pilot. Grants bind to explicit files in one immutable revision."""

import hashlib
import hmac
import json
import os
import secrets
import time
from pathlib import Path
from uuid import uuid4

import identity
import timing
from media import write_csv
from store import HERE, audit, require, sha, write


def password_hash(password, salt):
    return hashlib.scrypt(
        password.encode(), salt=salt.encode(), n=2**15, r=8, p=1, maxmem=64 << 20
    ).hex()


def invite(
    vault,
    rev,
    files,
    role="viewer",
    hours=24,
    password=None,
    brand="Kehpt",
    subject=None,
    original=False,
    proxy=False,
):
    require(role in ("viewer", "reviewer", "approver", "staff"), "Invalid role")
    require(0 < hours <= 24 * 90 and 0 < len(brand) <= 100, "Invalid expiry or title")
    require(files and len(set(files)) == len(files), "Select specific files")
    require(password is None or 10 <= len(password) <= 256, "Use 10–256 characters")
    gid, token = uuid4().hex, secrets.token_urlsafe(32)
    expires = int(time.time()) + hours * 3600
    scope = {"files": files, "original": original, "proxy": proxy}
    if subject and (config := identity.Issuer.configured()):
        scope["issuer"] = config.issuer
        scope["audience"] = config.audience
    with vault.connect() as db:
        for fid in files:
            r = db.execute(
                "SELECT info FROM assets WHERE rev=? AND fid=?", (rev, fid)
            ).fetchone()
            require(
                r and "render" in json.loads(r[0]) and "artifacts" in json.loads(r[0]),
                "Index each selected file before inviting",
            )
        if subject:
            require(
                db.execute(
                    "SELECT 1 FROM people WHERE subject=? AND active=1", (subject,)
                ).fetchone(),
                "Inactive account",
            )
        db.execute(
            "INSERT INTO grants VALUES(?,?,?,?,?,?,?,?,?,?)",
            (
                gid,
                sha(token.encode()),
                rev,
                json.dumps(scope),
                role,
                expires,
                1,
                password_hash(password, gid) if password else None,
                brand,
                subject,
            ),
        )
        audit(
            db,
            "operator",
            "invite",
            {
                "grant": gid,
                "revision": rev,
                "role": role,
                "expires": expires,
                "scope": scope,
            },
        )
    return {"id": gid, "fragment": "#" + token, "expires": expires}


def change(vault, table, identifier, enabled):
    with vault.connect() as db:
        db.execute("BEGIN IMMEDIATE")
        if table == "grant":
            require(
                db.execute(
                    "UPDATE grants SET enabled=? WHERE id=?", (enabled, identifier)
                ).rowcount,
                "Unknown grant",
            )
            db.execute("DELETE FROM sessions WHERE grant_id=?", (identifier,))
        else:
            require(table == "person" and identifier, "Expected person or grant")
            db.execute(
                "INSERT OR REPLACE INTO people VALUES(?,?)", (identifier, enabled)
            )
            if not enabled:
                db.execute("UPDATE grants SET enabled=0 WHERE subject=?", (identifier,))
                db.execute(
                    "DELETE FROM sessions WHERE grant_id IN (SELECT id FROM grants WHERE subject=?)",
                    (identifier,),
                )
        audit(db, "operator", table, {"id": identifier, "enabled": enabled})
    return {"id": identifier, "enabled": enabled}


def export(vault, rev, path, internal=False, markers=False):
    with vault.connect() as db:
        rows = [
            dict(r)
            for r in db.execute(
                "SELECT * FROM notes WHERE rev=? AND internal<=? ORDER BY start_ms,created",
                (rev, int(internal)),
            )
        ]
    if markers:
        data = [
            {
                "Name": r["kind"],
                "Description": r["body"],
                "In (seconds)": r["start_ms"] / 1000,
                "Out (seconds)": r["end_ms"] / 1000,
                "File ID": r["fid"],
                "Revision": rev,
            }
            for r in rows
        ]
        write_csv(
            path,
            [
                "Name",
                "Description",
                "In (seconds)",
                "Out (seconds)",
                "File ID",
                "Revision",
            ],
            data,
        )
    else:
        write(
            Path(path),
            json.dumps(
                {"revision": rev, "timebase": "1/1000", "events": rows}, indent=2
            ).encode(),
        )
    return {"events": len(rows)}


def deliver(vault, url, key, slack=False):
    """Operator-configured HTTPS destination. Never inferred from a media file."""
    import httpx

    require(
        url.startswith("https://") and len(key) >= 32,
        "Require HTTPS and a strong signing secret",
    )
    sent = 0
    with vault.exclusive(), vault.connect() as db:
        for row in db.execute(
            "SELECT * FROM outbox WHERE sent=0 ORDER BY rowid"
        ).fetchall():
            data = row["body"].encode()
            if slack:
                event = json.loads(data)
                data = json.dumps(
                    {"text": f"Kehpt review · {event['kind']} · {event['id']}"}
                ).encode()
            headers = {
                "Content-Type": "application/json",
                "Idempotency-Key": row["id"],
                "X-Kehpt-Signature": hmac.digest(key.encode(), data, "sha256").hex(),
            }
            response = httpx.post(
                url, content=data, headers=headers, follow_redirects=False, timeout=10
            )
            response.raise_for_status()
            db.execute("UPDATE outbox SET sent=1 WHERE id=?", (row["id"],))
            db.commit()
            sent += 1
    return {"delivered": sent}


def app(vault):
    from typing import Literal

    from fastapi import FastAPI, HTTPException, Request, Response
    from fastapi.responses import FileResponse
    from pydantic import BaseModel, ConfigDict, Field
    from starlette.middleware.trustedhost import TrustedHostMiddleware

    api = FastAPI(docs_url=None, redoc_url=None, openapi_url=None)
    issuer = identity.Issuer.configured()
    identity.install(api, vault, os.getenv("KEHPT_SCIM_SECRET"))
    api.add_middleware(
        TrustedHostMiddleware, allowed_hosts=["127.0.0.1", "localhost", "testserver"]
    )
    with vault.connect() as db:
        db.execute("DELETE FROM sessions WHERE expires<=?", (int(time.time()),))

    class Login(BaseModel):
        token: str = Field(min_length=32, max_length=80)
        password: str = Field(default="", max_length=256)

    class Note(BaseModel):
        model_config = ConfigDict(extra="forbid", allow_inf_nan=False)
        id: str = Field(pattern="^[0-9a-f]{32}$")
        kind: Literal["comment", "approve", "changes", "resolve", "reaction"]
        body: str = Field(max_length=4000)
        start_ms: int = Field(ge=0, le=10**10)
        end_ms: int = Field(ge=0, le=10**10)
        region: list[float] | None = None
        parent: str | None = None
        internal: bool = False

    def deny():
        raise HTTPException(403, "Unavailable or access expired")

    def access(db, req, fid=None):
        sid = sha(req.cookies.get("kehpt_session", "").encode())
        row = db.execute(
            """SELECT g.* FROM sessions s JOIN grants g ON g.id=s.grant_id
            LEFT JOIN people p ON p.subject=g.subject WHERE s.token=? AND s.expires>?
            AND g.enabled=1 AND g.expires>? AND (g.subject IS NULL OR p.active=1)""",
            (sid, int(time.time()), int(time.time())),
        ).fetchone()
        if not row:
            deny()
        grant = dict(row)
        grant.update(json.loads(row["scope"]))
        if grant.get("issuer") and (
            not issuer
            or grant["issuer"] != issuer.issuer
            or grant["audience"] != issuer.audience
        ):
            deny()
        if fid and fid not in grant["files"]:
            deny()
        return grant

    def asset(db, g, fid):
        item = db.execute(
            "SELECT * FROM assets WHERE rev=? AND fid=?", (g["rev"], fid)
        ).fetchone()
        if not item:
            deny()
        return item, json.loads(item["info"])

    @api.middleware("http")
    async def boundary(req: Request, next_call):
        if (
            req.method == "POST"
            and not req.url.path.startswith("/scim/")
            and (
                req.headers.get("x-kehpt") != "1"
                or req.headers.get("sec-fetch-site", "same-origin")
                not in ("same-origin", "none")
            )
        ):
            return Response(status_code=403)
        if req.method in ("POST", "PUT") and (
            not req.headers.get("content-length", "").isdigit()
            or int(req.headers["content-length"]) > 32768
        ):
            return Response(status_code=413)
        response = await next_call(req)
        response.headers["Cache-Control"] = "private, no-store"
        response.headers["Referrer-Policy"] = "no-referrer"
        response.headers["X-Content-Type-Options"] = "nosniff"
        response.headers["Content-Security-Policy"] = (
            "default-src 'self'; object-src 'none'; frame-ancestors 'none'; base-uri 'none'; style-src 'self' 'unsafe-inline'"
        )
        return response

    @api.get("/")
    def home():
        return FileResponse(HERE / "review.html")

    @api.get("/client.js")
    def javascript():
        return FileResponse(HERE / "client.js", media_type="text/javascript")

    @api.post("/session")
    def login(credentials: Login, response: Response, request: Request):
        with vault.connect() as db:
            row = db.execute(
                "SELECT * FROM grants WHERE token=? AND enabled=1 AND expires>?",
                (sha(credentials.token.encode()), int(time.time())),
            ).fetchone()
            if not row or (
                row["passhash"]
                and not hmac.compare_digest(
                    password_hash(credentials.password, row["id"]), row["passhash"]
                )
            ):
                deny()
            expires = min(int(time.time()) + 28800, row["expires"])
            if row["subject"]:
                scope = json.loads(row["scope"])
                if scope.get("issuer") and (
                    not issuer
                    or scope["issuer"] != issuer.issuer
                    or scope["audience"] != issuer.audience
                ):
                    deny()
                if not db.execute(
                    "SELECT 1 FROM people WHERE subject=? AND active=1",
                    (row["subject"],),
                ).fetchone():
                    deny()
                if issuer:
                    header = request.headers.get("authorization", "")
                    if not header.startswith("Bearer "):
                        deny()
                    expires = min(expires, issuer.validate(header[7:], row["subject"]))
            sid = secrets.token_urlsafe(32)
            db.execute(
                "INSERT INTO sessions VALUES(?,?,?)",
                (sha(sid.encode()), row["id"], expires),
            )
            audit(db, row["id"], "login", row["rev"])
            response.set_cookie(
                "kehpt_session",
                sid,
                httponly=True,
                samesite="strict",
                secure=request.url.scheme == "https",
                max_age=28800,
            )
        return {"ok": True}

    @api.post("/logout")
    def logout(request: Request, response: Response):
        with vault.connect() as db:
            db.execute(
                "DELETE FROM sessions WHERE token=?",
                (sha(request.cookies.get("kehpt_session", "").encode()),),
            )
        response.delete_cookie("kehpt_session")
        return {"ok": True}

    @api.get("/collection")
    def collection(request: Request):
        with vault.connect() as db:
            g = access(db, request)
            items = []
            for n, fid in enumerate(g["files"]):
                _row, info = asset(db, g, fid)
                items.append(
                    {
                        "id": fid,
                        "name": f"Item {n + 1}",
                        "mode": info["mode"],
                        "wave": info["waveform"],
                    }
                )
            return {
                "title": g["brand"],
                "revision": g["rev"],
                "role": g["role"],
                "items": items,
                "original": g["original"],
                "proxy": g["proxy"],
            }

    @api.get("/media/{fid}/{kind}")
    def media(request: Request, fid: str, kind: str):
        with vault.connect() as db:
            g = access(db, request, fid)
            row, info = asset(db, g, fid)
            if kind == "original":
                if not g["original"]:
                    deny()
                path = vault.folder(g["rev"]) / row["path"]
                with path.open("rb") as stream:
                    if (
                        hashlib.file_digest(stream, "sha256").hexdigest()
                        != row["digest"]
                    ):
                        deny()
                audit(db, g["id"], "original", fid)
                return FileResponse(
                    path, filename=path.name, media_type="application/octet-stream"
                )
            if kind == "download" and not g["proxy"]:
                deny()
            name = {
                "video": "proxy.mp4",
                "poster": "poster.jpg",
                "wave": "wave.png",
                "download": "proxy.mp4",
            }.get(kind)
            if not name:
                deny()
            path = vault.root / "renders" / info["render"] / name
            if not timing.verified(path, info.get("artifacts", {}).get(name)):
                deny()
            if kind == "download":
                audit(db, g["id"], "proxy", fid)
            return FileResponse(path, filename=name if kind == "download" else None)

    @api.get("/notes/{fid}")
    def notes(request: Request, fid: str):
        with vault.connect() as db:
            g = access(db, request, fid)
            return [
                dict(r)
                for r in db.execute(
                    """SELECT id,kind,body,start_ms,end_ms,region,parent,internal,created
                FROM notes WHERE rev=? AND fid=? AND internal<=? ORDER BY rowid""",
                    (g["rev"], fid, int(g["role"] == "staff")),
                )
            ]

    @api.post("/notes/{fid}")
    def comment(request: Request, fid: str, note: Note):
        with vault.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            g = access(db, request, fid)
            row, info = asset(db, g, fid)
            staff = g["role"] == "staff"
            if (
                g["role"] == "viewer"
                or (note.internal and not staff)
                or (
                    note.kind in ("approve", "changes", "resolve")
                    and g["role"] not in ("staff", "approver")
                )
            ):
                deny()
            if note.kind == "comment" and not note.body.strip():
                raise HTTPException(422, "Enter a comment")
            duration = (
                round(float(info["duration"] or 0) * 1000)
                if info["mode"] == "video"
                else 0
            )
            if (
                note.end_ms < note.start_ms
                or (duration and note.end_ms > duration + 50)
                or (info["mode"] == "photo" and note.end_ms)
            ):
                raise HTTPException(422, "Outside media duration")
            if note.region is not None:
                if len(note.region) != 4 or not all(0 <= x <= 1 for x in note.region):
                    raise HTTPException(422, "Invalid region")
                x, y, w, h = note.region
                if not w or not h or x + w > 1.000001 or y + h > 1.000001:
                    raise HTTPException(422, "Invalid region")
            if note.parent:
                parent = db.execute(
                    "SELECT internal FROM notes WHERE id=? AND rev=? AND fid=?",
                    (note.parent, g["rev"], fid),
                ).fetchone()
                if not parent or bool(parent[0]) != note.internal:
                    deny()
            payload = (
                note.id,
                g["rev"],
                fid,
                row["digest"],
                g["id"],
                note.kind,
                note.body,
                note.start_ms,
                note.end_ms,
                json.dumps(note.region),
                note.parent,
                int(note.internal),
            )
            prev = db.execute("SELECT * FROM notes WHERE id=?", (note.id,)).fetchone()
            if prev:
                if tuple(prev)[:-1] != payload:
                    raise HTTPException(409, "Event ID already used")
                return {"id": note.id}
            db.execute(
                "INSERT INTO notes VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
                (*payload, int(time.time())),
            )
            audit(
                db, g["id"], note.kind, {"event": note.id, "fid": fid, "rev": g["rev"]}
            )
            if not note.internal:
                event = {
                    "id": note.id,
                    "kind": note.kind,
                    "file": fid,
                    "revision": g["rev"],
                    "start_ms": note.start_ms,
                }
                db.execute(
                    "INSERT INTO outbox(id,body) VALUES(?,?)",
                    (note.id, json.dumps(event)),
                )
            return {"id": note.id}

    return api


def handover(vault, rev, output):
    """Authorized operator export of one whole revision plus its non-internal comments."""
    import tempfile

    from store import syncdir

    dest = Path(output).absolute()
    require(
        not dest.resolve().is_relative_to(vault.root.resolve()),
        "Choose a new external destination",
    )
    require(not dest.exists(), "Destination already exists")
    dest.mkdir(mode=0o700)
    with tempfile.TemporaryDirectory(dir=dest) as folder:
        stage = Path(folder)
        result = vault.checkout(rev, stage / "Package")
        events = export(vault, rev, stage / "Feedback.json")
        receipt = {
            **result,
            **events,
            "listSha256": sha((stage / "Package/Project.ml").read_bytes()),
            "feedbackSha256": sha((stage / "Feedback.json").read_bytes()),
            "scope": "Entire approved package and non-internal review history",
        }
        write(stage / "Receipt.json", json.dumps(receipt, indent=2).encode())
        for name in ("Package", "Feedback.json", "Receipt.json"):
            (stage / name).rename(dest / name)
        syncdir(dest)
    return receipt
