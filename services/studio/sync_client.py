"""Offline submission queue. Only explicit fetch, status and push contact the coordinator."""

import json
import os
import re
from contextlib import nullcontext
from pathlib import Path

import edits
import httpx
import sync_blocks as blocks
import sync_server
import sync_transport
from store import audit, oml, require, sha
from sync_access import LIMIT


def read_file(path, cap, *, private=False):
    path = Path(path).absolute()
    with oml.opened(path.parent, path.name) as stream:
        if private:
            meta = os.fstat(stream.fileno())
            require(
                meta.st_uid == os.getuid() and not meta.st_mode & 0o077,
                "Use a private ticket file (0600)",
            )
        before = edits.fingerprint(stream)
        data = stream.read(cap + 1)
        with oml.opened(path.parent, path.name) as current:
            require(
                before == edits.fingerprint(current) == edits.fingerprint(stream)
                and len(data) == before[2] <= cap,
                "Oversized or changing file",
            )
    return data


def ticket(path):
    info = json.loads(read_file(path, blocks.MAP_LIMIT, private=True))
    require(
        isinstance(info, dict)
        and set(info) - {"media"}
        == {"id", "secret", "path", "base", "expires", "sourceSha256"},
        "Invalid ticket",
    )
    for key, n in (("id", 32), ("secret", 64), ("sourceSha256", 64)):
        value = info[key]
        require(
            isinstance(value, str)
            and len(value) == n
            and re.fullmatch("[a-f0-9]+", value),
            "Invalid ticket field",
        )
    require(
        isinstance(info["base"], str)
        and oml.UUID.fullmatch(info["base"])
        and isinstance(info["path"], str)
        and type(info["expires"]) is int,
        "Invalid ticket scope",
    )
    oml.check_path(info["path"])
    if "media" in info:
        blocks.spec(info)
    return info


def capture_draft(db, source, limit):
    path = Path(source).absolute()
    added = 0

    def remember(key, data):
        nonlocal added
        if blocks.get(db, blocks.LOCAL, key) is None:
            blocks.put(db, blocks.LOCAL, key, data)
            added += len(data)

    with oml.opened(path.parent, path.name) as stream:
        before = edits.fingerprint(stream)
        plan = blocks.scan(stream, limit, remember)
        with oml.opened(path.parent, path.name) as current:
            require(
                before == edits.fingerprint(current) == edits.fingerprint(stream),
                "Input changed during capture",
            )
    return plan, added


def queue(vault, info, source):
    media = "media" in info
    data = b"" if media else read_file(source, LIMIT)
    with vault.connect() as db:
        db.execute("BEGIN IMMEDIATE")
        if media:
            plan, added = capture_draft(db, source, blocks.spec(info)["limit"])
            digest = plan["digest"]
            stats = {
                "bytes": plan["size"],
                "newBytes": added,
                "reusedBytes": plan["size"] - added,
            }
        else:
            digest = sha(data)
            stats = {"bytes": len(data)}
        require(
            stats["bytes"] and digest != info["sourceSha256"],
            "Provide a changed, non-empty file",
        )
        prev = db.execute(
            """SELECT base,path,digest,d.id IS NOT NULL FROM sync_queue q
            LEFT JOIN sync_drafts d ON q.id=d.id WHERE q.id=?""",
            (info["id"],),
        ).fetchone()
        if prev:
            require(
                tuple(prev) == (info["base"], info["path"], digest, media),
                "Ticket already queued with different bytes",
            )
        else:
            db.execute(
                "INSERT INTO sync_queue VALUES(?,?,?,?,?,NULL)",
                (info["id"], info["base"], info["path"], digest, data),
            )
            if media:
                db.execute(
                    "INSERT INTO sync_drafts VALUES(?,?)",
                    (info["id"], json.dumps(plan)),
                )
            audit(db, "operator", "sync-queue", {"id": info["id"], "digest": digest})
    return {"id": info["id"], "digest": digest, **stats}


def queued(vault, identifier):
    with vault.connect() as db:
        row = db.execute(
            """SELECT q.*,d.plan FROM sync_queue q LEFT JOIN sync_drafts d ON q.id=d.id WHERE q.id=?""",
            (identifier,),
        ).fetchone()
    require(row, "Missing or damaged queued file")
    plan = blocks.validate(json.loads(row["plan"])) if row["plan"] else None
    require(
        (plan["digest"] if plan else sha(row["content"])) == row["digest"],
        "Missing or damaged queued file",
    )
    return dict(row, plan=plan)


def trim_cache(vault):
    """Discard only local blocks absent from all queued drafts."""
    with vault.connect() as db:
        db.execute("BEGIN IMMEDIATE")
        db.execute("CREATE TEMP TABLE keep(digest TEXT PRIMARY KEY)")
        for row in db.execute(
            "SELECT d.plan,q.digest FROM sync_drafts d JOIN sync_queue q ON q.id=d.id"
        ):
            plan = blocks.validate(json.loads(row["plan"]))
            require(plan["digest"] == row["digest"], "Damaged queue")
            db.executemany(
                "INSERT OR IGNORE INTO keep VALUES(?)",
                ((key,) for key in plan["blocks"]),
            )
        deleted = db.execute(
            "DELETE FROM sync_blocks WHERE owner=? AND digest NOT IN (SELECT digest FROM keep)",
            (blocks.LOCAL,),
        )
        return {"removedBlocks": deleted.rowcount}


def listing(vault):
    with vault.connect() as db:
        rows = db.execute(
            "SELECT id,base,path,digest,receipt FROM sync_queue ORDER BY rowid"
        ).fetchall()
    return [
        dict(row, receipt=json.loads(row["receipt"]) if row["receipt"] else None)
        for row in rows
    ]


def export(vault, identifier, destination):
    row = queued(vault, identifier)
    if row["plan"]:
        blocks.export(vault, row["plan"], destination)
    else:
        sync_server.private_file(destination, row["content"])
    return {"id": identifier, "digest": row["digest"]}


class Client:
    def __init__(self, info, port, *, host=sync_transport.LOCAL, tls_dir=None):
        require(type(port) is int and 1 <= port <= 65535, "Invalid local port")
        self.info = info
        self.session = None
        self.tls = sync_transport.client_context(host, tls_dir)
        scheme = "https" if self.tls else "http"
        self.url = f"{scheme}://{host}:{port}/v1/"
        self.headers = {
            "Authorization": "Bearer " + info["secret"],
            "X-Edit-ID": info["id"],
        }

    def connection(self):
        return httpx.Client(
            timeout=120,
            trust_env=False,
            follow_redirects=False,
            verify=self.tls or True,
        )

    def request(self, endpoint, content=None):
        headers = dict(self.headers)
        if content is not None:
            headers.update(
                {
                    "Content-Type": "application/octet-stream",
                    "X-Content-SHA256": sha(content),
                }
            )
        try:
            with (
                (
                    nullcontext(self.session) if self.session else self.connection()
                ) as client,
                client.stream(
                    "GET" if content is None else "PUT",
                    self.url + endpoint,
                    content=content,
                    headers=headers,
                ) as response,
            ):
                if response.status_code == 507:
                    raise ValueError(
                        "Coordinator storage full (HTTP 507). Keep the draft, check status and retry after freeing space."
                    )
                require(
                    response.status_code == 200,
                    f"Sync request rejected (HTTP {response.status_code})",
                )
                cap = LIMIT if endpoint == "source" else 4096
                if endpoint.startswith("blocks/") and content is None:
                    cap = blocks.BLOCK
                if endpoint == "plan":
                    cap = blocks.MAP_LIMIT
                data = bytearray()
                for block in response.iter_bytes():
                    require(len(data) + len(block) <= cap, "Response too large")
                    data.extend(block)
                return bytes(data)
        except httpx.HTTPError as exc:
            if self.tls:
                raise ValueError(
                    "Secure sync failed. Check the connection, IP address and certificates before retrying."
                ) from exc
            raise ValueError(
                "Connection interrupted. Check the coordinator and retry."
            ) from exc

    def fetch(self, output, vault=None):
        with self.connection() as self.session:
            try:
                return self._fetch(output, vault)
            finally:
                self.session = None

    def _fetch(self, output, vault):
        if "media" in self.info:
            require(vault is not None, "Choose an offline vault")
            source = blocks.spec(self.info)["source"]
            self.status()
            downloaded = 0
            for i, key in enumerate(source["blocks"]):
                if blocks.local_get(vault, key) is None:
                    data = self.request(f"blocks/{i}")
                    require(len(data) == blocks.length(source, i), "Wrong block size")
                    blocks.local_put(vault, key, data)
                    downloaded += len(data)
            self.status()
            blocks.export(vault, source, output)
            return {
                "id": self.info["id"],
                "path": self.info["path"],
                "bytes": source["size"],
                "downloadedBytes": downloaded,
                "reusedBytes": source["size"] - downloaded,
            }
        data = self.request("source")
        require(sha(data) == self.info["sourceSha256"], "Wrong source bytes")
        sync_server.private_file(output, data)
        return {"id": self.info["id"], "path": self.info["path"], "bytes": len(data)}

    def status(self, content=None):
        return self.receipt(self.request("submission", content))

    def receipt(self, data):
        result = json.loads(data)
        require(
            isinstance(result, dict)
            and all(result.get(k) == self.info[k] for k in ("id", "base", "path")),
            "Wrong receipt scope",
        )
        return result

    def upload_media(self, vault, plan, state):
        if state == "open":
            response = json.loads(self.request("plan", json.dumps(plan).encode()))
            missing = response.get("missing") if isinstance(response, dict) else None
            require(isinstance(missing, list), "Invalid block request")
            seen = set(self.info["media"]["source"]["blocks"])
            for i in missing:
                size = blocks.length(plan, i)
                key = plan["blocks"][i]
                require(key not in seen, "Unexpected block request")
                seen.add(key)
                data = blocks.local_get(vault, key)
                require(
                    data is not None and len(data) == size,
                    "Missing or damaged queued block",
                )
                self.request(f"blocks/{i}", data)
                self.uploaded_bytes += size
        return self.receipt(self.request("complete", plan["digest"].encode()))

    def push(self, vault):
        with self.connection() as self.session:
            try:
                return self._push(vault)
            finally:
                self.session = None

    def _push(self, vault):
        self.uploaded_bytes = 0
        row = queued(vault, self.info["id"])
        require(
            row["base"] == self.info["base"]
            and row["path"] == self.info["path"]
            and bool(row["plan"]) == ("media" in self.info),
            "Ticket scope changed",
        )
        result = self.status()
        if result["state"] not in edits.TERMINAL:
            require(
                result["state"] in ("open", "ready")
                and result["digest"] in (None, row["digest"]),
                "Ticket already used",
            )
            result = (
                self.upload_media(vault, row["plan"], result["state"])
                if row["plan"]
                else self.status(row["content"])
            )
        require(
            result["state"] in edits.TERMINAL
            and result["digest"] == row["digest"]
            and isinstance(result["revision"], str)
            and oml.UUID.fullmatch(result["revision"]),
            "Receipt does not match queued edit",
        )
        with vault.connect() as db:
            changed = db.execute(
                "UPDATE sync_queue SET receipt=? WHERE id=? AND receipt IS NULL",
                (json.dumps(result), row["id"]),
            )
            if changed.rowcount:
                audit(db, "operator", "sync-receipt", result)
            else:
                prev = db.execute(
                    "SELECT receipt FROM sync_queue WHERE id=?", (row["id"],)
                ).fetchone()
                require(json.loads(prev["receipt"]) == result, "Receipt changed")
        return result


def commands(sub):
    actions = sub.add_parser(
        "sync", help="Exchange one file through a trusted coordinator"
    ).add_subparsers(dest="action", required=True)
    issue = actions.add_parser(
        "issue", help="Grant one file submission for a limited time"
    )
    for name in ("rev", "path", "ticket"):
        issue.add_argument(name)
    issue.add_argument("--editor", required=True)
    issue.add_argument(
        "--media-limit",
        type=int,
        metavar="BYTES",
        help="Enable resumable transfer and cap the proposed file size",
    )
    actions.add_parser(
        "prune", help="Discard expired, revoked and completed server upload blocks"
    )
    issue.add_argument("--ttl", type=int, default=86400)
    actions.add_parser("revoke", help="Disable access immediately").add_argument("id")
    actions.add_parser(
        "trim-cache", help="Remove local downloads outside queued drafts"
    )
    actions.add_parser("list", help="Show local queued files and receipts")
    export_cmd = actions.add_parser(
        "export", help="Recover queued bytes without a connection or ticket"
    )
    export_cmd.add_argument("id")
    export_cmd.add_argument("output")
    for action in ("serve", "fetch", "status", "queue", "push"):
        parser = actions.add_parser(action)
        if action != "serve":
            parser.add_argument("ticket")
        if action != "queue":
            parser.add_argument("--port", type=int, default=8766)
            sync_transport.options(parser)
        if action == "queue":
            parser.add_argument("source")
        if action == "fetch":
            parser.add_argument("output")


def run(vault, args):
    match args.action:
        case "issue":
            return sync_server.issue(
                vault,
                args.rev,
                args.path,
                args.editor,
                args.ticket,
                args.ttl,
                media_limit=args.media_limit,
            )
        case "prune":
            return sync_server.prune(vault)
        case "revoke":
            return sync_server.revoke(vault, args.id)
        case "serve":
            import uvicorn

            uvicorn.run(
                sync_server.app(vault),
                host=args.host,
                **sync_transport.server_options(args.host, args.tls_dir),
                port=args.port,
                access_log=False,
                proxy_headers=False,
                limit_concurrency=16,
            )
            return
        case "trim-cache":
            return trim_cache(vault)
        case "list":
            return listing(vault)
        case "export":
            return export(vault, args.id, args.output)
    info = ticket(args.ticket)
    if args.action == "queue":
        return queue(vault, info, args.source)
    client = Client(info, args.port, host=args.host, tls_dir=args.tls_dir)
    if args.action == "fetch":
        return client.fetch(args.output, vault)
    if args.action == "push":
        result = client.push(vault)
        return (
            dict(result, uploadedBytes=client.uploaded_bytes)
            if "media" in info
            else result
        )
    return client.status()
