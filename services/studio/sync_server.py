"""Loopback coordinator for file-scoped, one-use submissions from offline editors."""

import json
import os
import secrets
import tempfile
from pathlib import Path
from uuid import uuid4

import edits
import sync_access
from fastapi import FastAPI, HTTPException, Request, Response
from fastapi.concurrency import run_in_threadpool
from fastapi.responses import JSONResponse
from store import audit, oml, require, sha, syncdir, write
from sync_access import LIMIT, Denied


def private_file(path, content):
    path = Path(path).absolute()
    with os.fdopen(
        os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600), "wb"
    ) as dst:
        dst.write(content)
        dst.flush()
        os.fsync(dst.fileno())
    syncdir(path.parent)


def issue(vault, base, path, editor, output, ttl=86400):
    edits.local_storage(vault)
    edits.check_ttl(ttl)
    _, _, project, _, target = edits.base_records(vault, base, path)
    require(
        target["role"] in ("sidecar", "document"),
        "Remote edits support sidecars and documents",
    )
    require(int(target["size"]) <= LIMIT, "Base file exceeds sync limit")
    identifier = uuid4().hex
    secret = secrets.token_hex(32)
    with vault.connect() as db:
        db.execute("BEGIN IMMEDIATE")
        sync_access.allowed(db, base, target["id"], editor)
        require(
            db.execute(
                "SELECT 1 FROM heads WHERE project=? AND rev=?", (project["id"], base)
            ).fetchone(),
            "Choose the current revision",
        )
        expires = edits.now() + ttl
        db.execute(
            """INSERT INTO edits(id,project,base,path,editor,expires,state)
            VALUES(?,?,?,?,?,?,'open')""",
            (identifier, project["id"], base, path, editor, expires),
        )
        db.execute(
            "INSERT INTO sync_tickets(id,token_hash,fid) VALUES(?,?,?)",
            (identifier, sha(secret.encode()), target["id"]),
        )
        info = {
            "id": identifier,
            "path": path,
            "base": base,
            "sourceSha256": target["sha256"],
            "expires": expires,
        }
        audit(db, "operator", "sync-issue", dict(info, editor=editor))
        private_file(output, json.dumps(dict(info, secret=secret)).encode())
    return info


def revoke(vault, identifier):
    with vault.connect() as db:
        db.execute("BEGIN IMMEDIATE")
        require(
            db.execute(
                "UPDATE sync_tickets SET disabled=1 WHERE id=?", (identifier,)
            ).rowcount,
            "Unknown ticket",
        )
        db.execute(
            """UPDATE edits SET state='revoked',fence='ticket revoked'
                    WHERE id=? AND state IN ('open','ready')""",
            (identifier,),
        )
        audit(db, "operator", "sync-revoke", {"id": identifier})
    return {"id": identifier, "disabled": True}


def authenticate(vault, request):
    credential = request.headers.get("authorization", "")
    if not credential.startswith("Bearer "):
        raise Denied()
    token_hash = sha(credential[7:].encode())
    with vault.connect() as db:
        db.execute("BEGIN")
        ticket = db.execute(
            "SELECT id FROM sync_tickets WHERE token_hash=?", (token_hash,)
        ).fetchone()
        if not ticket or ticket["id"] != request.headers.get("x-edit-id"):
            raise Denied()
        return sync_access.check(db, ticket["id"], edits.now())


def receipt(row):
    # Keep the current project head, editor identity and other jobs private.
    return {
        field: row[field]
        for field in ("id", "base", "path", "state", "revision", "digest")
    }


def app(vault):
    api = FastAPI(
        docs_url=None, redoc_url=None, openapi_url=None, redirect_slashes=False
    )

    @api.exception_handler(Denied)
    async def denied(_request, _exc):
        return JSONResponse({"detail": "Sync ticket unavailable"}, status_code=403)

    @api.get("/v1/submission")
    def status(request: Request):
        return JSONResponse(
            receipt(authenticate(vault, request)), headers={"Cache-Control": "no-store"}
        )

    @api.get("/v1/source")
    def fetch(request: Request):
        row = authenticate(vault, request)
        try:
            root, _, _, _, target = edits.base_records(vault, row["base"], row["path"])
            require(target["id"] == row["fid"], "Wrong file")
            with oml.opened(root, row["path"]) as stream:
                data = stream.read(LIMIT + 1)
            require(
                len(data) == int(target["size"]) <= LIMIT
                and sha(data) == target["sha256"],
                "Source changed",
            )
        except (ValueError, OSError) as exc:
            raise HTTPException(409, "Base file unavailable") from exc
        authenticate(vault, request)
        return Response(
            data,
            media_type="application/octet-stream",
            headers={
                "Cache-Control": "no-store",
                "Content-Disposition": "attachment",
                "X-Content-Type-Options": "nosniff",
            },
        )

    def submit(row, content):
        try:
            with tempfile.TemporaryDirectory(dir=vault.root / "staging") as temp:
                path = Path(temp) / "incoming"
                write(path, content)
                edits.save(vault, row["id"], path, remote=True)
        except Denied:
            raise
        except (ValueError, OSError) as exc:
            raise HTTPException(
                409, "Save rejected. Check the ticket and queued file."
            ) from exc

    @api.put("/v1/submission")
    async def upload(request: Request):
        row = await run_in_threadpool(authenticate, vault, request)
        if request.headers.get("content-type") != "application/octet-stream":
            raise HTTPException(415, "Expected raw file bytes")
        length = request.headers.get("content-length", "")
        if not length.isascii() or not length.isdecimal() or len(length) > 10:
            raise HTTPException(411, "Expected content length")
        if not 0 < int(length) <= LIMIT:
            raise HTTPException(413, "Invalid file size")
        data = bytearray()
        async for block in request.stream():
            if len(data) + len(block) > int(length):
                raise HTTPException(413, "Too much data")
            data.extend(block)
        if len(data) != int(length) or sha(data) != request.headers.get(
            "x-content-sha256"
        ):
            raise HTTPException(400, "File verification failed")
        await run_in_threadpool(submit, row, data)
        return await run_in_threadpool(status, request)

    return api
