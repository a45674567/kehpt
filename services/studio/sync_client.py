"""Offline submission queue. Only explicit fetch, status and push contact loopback."""

import json
import os
import re
from pathlib import Path

import edits
import httpx
import sync_server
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
    info = json.loads(read_file(path, 4096, private=True))
    require(
        isinstance(info, dict)
        and set(info) == {"id", "secret", "path", "base", "expires", "sourceSha256"},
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
    return info


def queue(vault, info, source):
    data = read_file(source, LIMIT)
    digest = sha(data)
    require(
        data and digest != info["sourceSha256"], "Provide a changed, non-empty file"
    )
    with vault.connect() as db:
        db.execute("BEGIN IMMEDIATE")
        prev = db.execute(
            "SELECT base,path,digest FROM sync_queue WHERE id=?", (info["id"],)
        ).fetchone()
        if prev:
            require(
                tuple(prev) == (info["base"], info["path"], digest),
                "Ticket already queued with different bytes",
            )
        else:
            db.execute(
                "INSERT INTO sync_queue VALUES(?,?,?,?,?,NULL)",
                (info["id"], info["base"], info["path"], digest, data),
            )
            audit(db, "operator", "sync-queue", {"id": info["id"], "digest": digest})
    return {"id": info["id"], "digest": digest, "bytes": len(data)}


def queued(vault, identifier):
    with vault.connect() as db:
        row = db.execute(
            "SELECT * FROM sync_queue WHERE id=?", (identifier,)
        ).fetchone()
    require(
        row and sha(row["content"]) == row["digest"], "Missing or damaged queued file"
    )
    return row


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
    sync_server.private_file(destination, row["content"])
    return {"id": identifier, "digest": row["digest"]}


class Client:
    def __init__(self, info, port):
        require(type(port) is int and 1 <= port <= 65535, "Invalid local port")
        self.info = info
        self.url = f"http://127.0.0.1:{port}/v1/"
        self.headers = {
            "Authorization": "Bearer " + info["secret"],
            "X-Edit-ID": info["id"],
        }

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
                httpx.Client(
                    timeout=120, trust_env=False, follow_redirects=False
                ) as client,
                client.stream(
                    "GET" if content is None else "PUT",
                    self.url + endpoint,
                    content=content,
                    headers=headers,
                ) as response,
            ):
                require(
                    response.status_code == 200,
                    f"Sync request rejected (HTTP {response.status_code})",
                )
                cap = LIMIT if endpoint == "source" else 4096
                data = bytearray()
                for block in response.iter_bytes():
                    require(len(data) + len(block) <= cap, "Response too large")
                    data.extend(block)
                return bytes(data)
        except httpx.HTTPError as exc:
            raise ValueError(
                "Connection interrupted. Check the coordinator and retry."
            ) from exc

    def fetch(self, output):
        data = self.request("source")
        require(sha(data) == self.info["sourceSha256"], "Wrong source bytes")
        sync_server.private_file(output, data)
        return {"id": self.info["id"], "path": self.info["path"], "bytes": len(data)}

    def status(self, content=None):
        result = json.loads(self.request("submission", content))
        require(
            isinstance(result, dict)
            and all(result.get(k) == self.info[k] for k in ("id", "base", "path")),
            "Wrong receipt scope",
        )
        return result

    def push(self, vault):
        row = queued(vault, self.info["id"])
        require(
            row["base"] == self.info["base"] and row["path"] == self.info["path"],
            "Ticket scope changed",
        )
        result = self.status()
        if result["state"] not in edits.TERMINAL:
            require(
                result["state"] in ("open", "ready")
                and result["digest"] in (None, row["digest"]),
                "Ticket already used",
            )
            result = self.status(row["content"])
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
    issue.add_argument("--ttl", type=int, default=86400)
    actions.add_parser("revoke", help="Disable access immediately").add_argument("id")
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
        if action == "queue":
            parser.add_argument("source")
        if action == "fetch":
            parser.add_argument("output")


def run(vault, args):
    match args.action:
        case "issue":
            return sync_server.issue(
                vault, args.rev, args.path, args.editor, args.ticket, args.ttl
            )
        case "revoke":
            return sync_server.revoke(vault, args.id)
        case "serve":
            import uvicorn

            uvicorn.run(
                sync_server.app(vault),
                host="127.0.0.1",
                port=args.port,
                access_log=False,
                proxy_headers=False,
                limit_concurrency=16,
            )
            return
        case "list":
            return listing(vault)
        case "export":
            return export(vault, args.id, args.output)
    info = ticket(args.ticket)
    if args.action == "queue":
        return queue(vault, info, args.source)
    client = Client(info, args.port)
    if args.action == "fetch":
        return client.fetch(args.output)
    if args.action == "push":
        return client.push(vault)
    return client.status()
