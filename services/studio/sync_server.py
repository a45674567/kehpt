"""Loopback coordinator for file-scoped, one-use submissions from offline editors."""

import json
import os
import secrets
import sqlite3
import tempfile
from pathlib import Path
from uuid import uuid4

import edits
import sync_access
import sync_blocks as blocks
from fastapi import FastAPI, HTTPException, Request, Response
from fastapi.concurrency import run_in_threadpool
from fastapi.responses import JSONResponse
from store import audit, oml, require, sha, storage_full, syncdir, write
from sync_access import LIMIT, Denied


def private_file(path, content):
    path = Path(path).absolute()
    with tempfile.NamedTemporaryFile(dir=path.parent) as dst:
        dst.write(content)
        dst.flush()
        os.fsync(dst.fileno())
        os.link(dst.name, path)
    syncdir(path.parent)


def issue(vault, base, path, editor, output, ttl=86400, *, media_limit=None):
    edits.local_storage(vault)
    edits.check_ttl(ttl)
    root, _, project, _, target = edits.base_records(
        vault, base, path, media=media_limit is not None
    )
    if media_limit is None:
        require(
            target["role"] in ("sidecar", "document"),
            "Remote edits support sidecars and documents",
        )
        require(int(target["size"]) <= LIMIT, "Base file exceeds sync limit")
        extra = {}
    else:
        require(
            type(media_limit) is int and 0 < media_limit <= blocks.MAX_BYTES,
            "Invalid media limit",
        )
        with vault.connect() as db:
            sync_access.allowed(db, base, target["id"], editor)
        with oml.opened(root, path) as stream:
            source = blocks.scan(stream, blocks.MAX_BYTES)
        require(
            source["digest"] == target["sha256"]
            and source["size"] == int(target["size"]),
            "Source changed",
        )
        extra = {"media": {"source": source, "limit": media_limit}}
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
        if extra:
            db.execute(
                "INSERT INTO sync_media(id,spec) VALUES(?,?)",
                (identifier, json.dumps(extra["media"])),
            )
        info = {
            "id": identifier,
            "path": path,
            "base": base,
            "sourceSha256": target["sha256"],
            "expires": expires,
        }
        audit(db, "operator", "sync-issue", dict(info, editor=editor))
        private_file(output, json.dumps(dict(info, secret=secret, **extra)).encode())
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
    prune(vault, identifier)
    return {"id": identifier, "disabled": True}


def prune(vault, identifier=None):
    """Delete spent server blocks in small transactions. Local drafts have no ticket owner."""
    count = 0
    with vault.connect() as db:
        while True:
            with db:
                deleted = db.execute(
                    """DELETE FROM sync_blocks WHERE rowid IN
                (SELECT b.rowid FROM sync_blocks b JOIN sync_tickets t ON b.owner=t.id
                 JOIN edits e ON e.id=t.id WHERE (? IS NULL OR t.id=?)
                 AND (t.disabled OR e.expires<=? OR e.state IN ('current','conflict','revoked'))
                 LIMIT 8)""",
                    (identifier, identifier, edits.now()),
                ).rowcount
            count += deleted
            if deleted < 8:
                return {"removedBlocks": count}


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

    @api.exception_handler(sqlite3.Error)
    @api.exception_handler(OSError)
    async def storage_error(_request, exc):
        if storage_full(exc):
            return JSONResponse(
                {
                    "detail": "Coordinator storage full. Check the receipt and retry after freeing space."
                },
                status_code=507,
            )
        return JSONResponse(
            {"detail": "Coordinator storage unavailable"}, status_code=503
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
        if row["media"]:
            raise Denied()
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
            if storage_full(exc):
                raise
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
            if storage_full(exc):
                raise
            raise HTTPException(
                409, "Save rejected. Check the ticket and queued file."
            ) from exc

    async def body(request, cap):
        if request.headers.get("content-type") != "application/octet-stream":
            raise HTTPException(415, "Expected raw file bytes")
        length = request.headers.get("content-length", "")
        if not length.isascii() or not length.isdecimal() or len(length) > 10:
            raise HTTPException(411, "Expected content length")
        if not 0 < int(length) <= cap:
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
        return bytes(data)

    @api.put("/v1/submission")
    async def upload(request: Request):
        row = await run_in_threadpool(authenticate, vault, request)
        if row["media"]:
            raise Denied()
        data = await body(request, LIMIT)
        await run_in_threadpool(submit, row, data)
        return await run_in_threadpool(status, request)

    def authorize_media(request):
        row = authenticate(vault, request)
        if not row["media"]:
            raise Denied()
        return row

    @api.get("/v1/blocks/{index}")
    def download(request: Request, index: int):
        row = authorize_media(request)
        try:
            with vault.connect() as db:
                media, _ = blocks.maps(db, row["id"])
            with oml.opened(vault.folder(row["base"]), row["path"]) as stream:
                data = blocks.read_part(stream, media["source"], index)
        except (ValueError, OSError) as exc:
            raise HTTPException(409, "Source block unavailable") from exc
        authorize_media(request)
        return Response(
            data,
            media_type="application/octet-stream",
            headers={"Cache-Control": "no-store", "X-Content-Type-Options": "nosniff"},
        )

    def receive(request, identifier, action, data, index):
        try:
            with vault.connect() as db:
                db.execute("BEGIN IMMEDIATE")
                row = sync_access.check(db, identifier, edits.now())
                media, plan = blocks.maps(db, identifier)
                if action == "complete":
                    require(plan and plan["digest"].encode() == data, "Wrong plan")
                else:
                    require(row["state"] == "open", "Ticket already used")
                    if action == "plan":
                        candidate = blocks.validate(json.loads(data), media["limit"])
                        require(
                            candidate["digest"] != media["source"]["digest"],
                            "Unchanged file",
                        )
                        require(plan is None or plan == candidate, "Plan already bound")
                        if plan is None:
                            db.execute(
                                "UPDATE sync_media SET plan=? WHERE id=?",
                                (json.dumps(candidate), identifier),
                            )
                    else:
                        require(
                            plan and len(data) == blocks.length(plan, index),
                            "Wrong block length",
                        )
                        key = plan["blocks"][index]
                        require(
                            key not in media["source"]["blocks"], "Already in source"
                        )
                        blocks.put(db, identifier, key, data)
            if action == "complete":
                edits.save(
                    vault,
                    identifier,
                    blocks.Upload(vault, identifier, plan["digest"]),
                    remote=True,
                )
                try:
                    prune(vault, identifier)
                except (sqlite3.Error, OSError) as exc:
                    # Cleanup is retryable with sync prune. Return the committed receipt.
                    if not storage_full(exc):
                        raise
                return status(request)
            result = {}
            if action == "plan":
                with vault.connect() as db:
                    result = {
                        "missing": blocks.missing(db, identifier, media, candidate)
                    }
            authorize_media(request)
            return JSONResponse(result, headers={"Cache-Control": "no-store"})
        except Denied:
            raise
        except (ValueError, OSError, RecursionError) as exc:
            if storage_full(exc):
                raise
            raise HTTPException(409, "Media transfer rejected") from exc

    async def media_request(request, action, cap, index=None):
        row = await run_in_threadpool(authorize_media, request)
        data = await body(request, cap)
        return await run_in_threadpool(receive, request, row["id"], action, data, index)

    @api.put("/v1/plan")
    async def plan(request: Request):
        return await media_request(request, "plan", blocks.MAP_LIMIT)

    @api.put("/v1/blocks/{index}")
    async def upload_block(request: Request, index: int):
        return await media_request(request, "block", blocks.BLOCK, index)

    @api.put("/v1/complete")
    async def complete(request: Request):
        return await media_request(request, "complete", 64)

    return api
