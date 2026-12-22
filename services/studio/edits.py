"""One-shot edit leases and recoverable, revision-bound saves for trusted local operators."""

import hashlib
import os
import re
import shutil
import time
from pathlib import Path
from uuid import uuid4

import sync_access
import sync_blocks
from store import audit, oml, require, sha, snapshot, syncdir, transfer, write

TERMINAL = ("current", "conflict")


def now():
    return int(time.time())


def job(db, identifier):
    row = db.execute(
        """SELECT e.*,t.id IS NOT NULL AS remote FROM edits e
        LEFT JOIN sync_tickets t ON t.id=e.id WHERE e.id=?""",
        (identifier,),
    ).fetchone()
    require(row, "Unknown edit")
    return row


def explain(row):
    info = dict(row)
    info.pop("seal")
    if (
        info["state"] in ("open", "ready")
        and not info["fence"]
        and info["expires"] <= now()
    ):
        info["fence"] = "expired"
    info["holdsLock"] = (
        not info["remote"] and info["state"] in ("open", "ready") and not info["fence"]
    )
    return info


def status(vault, identifier=None):
    # A receipt says what was committed. The project may since have advanced.
    sql = """SELECT e.*, h.rev AS head, t.id IS NOT NULL AS remote FROM edits e
            LEFT JOIN sync_tickets t ON t.id=e.id
            JOIN heads h ON h.project=e.project"""
    with vault.connect() as db:
        if identifier is not None:
            row = db.execute(sql + " WHERE e.id=?", (identifier,)).fetchone()
            require(row, "Unknown edit")
            return explain(row)
        return [explain(r) for r in db.execute(sql + " ORDER BY e.rowid DESC")]


def local_storage(vault):
    """Fail closed on remote, memory-only and unknown workspace mounts."""
    mounts = {}
    with open("/proc/self/mountinfo", encoding="utf8", errors="replace") as stream:
        for line in stream:
            data, fs = line.split(" - ", 1)
            mounts[data.split()[0]] = fs.split()[0]
    selected = set()
    for path in (
        vault.root,
        vault.root / "staging",
        vault.root / "packages",
        vault.root / "workspace.sqlite3",
    ):
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW)
        try:
            lines = Path(f"/proc/self/fdinfo/{fd}").read_text().splitlines()
            selected.update(
                line.split()[1] for line in lines if line.startswith("mnt_id:")
            )
        finally:
            os.close(fd)
    require(
        len(selected) == 1
        and mounts.get(next(iter(selected)))
        in {"overlay", "ext4", "xfs", "btrfs", "zfs"},
        "Use a single supported local Linux filesystem for edits",
    )


def check_ttl(ttl):
    require(type(ttl) is int and 1 <= ttl <= 86400, "Use 1 to 86400 seconds")


def active(db, editor):
    require(
        db.execute(
            "SELECT 1 FROM people WHERE subject=? AND active=1", (editor,)
        ).fetchone(),
        "Inactive editor",
    )


def base_records(vault, base, key, *, media=False):
    root = vault.folder(base)
    raw, graph, project, files = snapshot(root / "Project.ml")
    require(sha(raw) == root.name and project["revision"] == base, "Base list changed")
    f = next((r for r in files if r["path"] == key), None)
    require(
        f
        and f["role"]
        in (
            ("original", "document", "sidecar")
            if media
            else ("sidecar", "edit", "document")
        ),
        "Select a source, document or sidecar for media sync"
        if media
        else "Select a declared sidecar, document or edit",
    )
    require(
        not any(f["id"] in r.get("derivedFrom", []) for r in files),
        "Regenerate dependent media in a complete package",
    )
    return root, graph, project, files, f


def begin(vault, base, key, editor, ttl=1800, *, confirm_dependencies=False):
    local_storage(vault)
    check_ttl(ttl)
    _, _, project, _, f = base_records(vault, base, key)
    require(
        f["role"] != "edit" or confirm_dependencies,
        "Confirm the edit keeps its existing media dependencies",
    )
    pid = project["id"]
    identifier = uuid4().hex
    with vault.connect() as db:
        db.execute("BEGIN IMMEDIATE")
        active(db, editor)
        require(
            db.execute(
                "SELECT 1 FROM heads WHERE project=? AND rev=?", (pid, base)
            ).fetchone(),
            "Choose the current revision",
        )
        stamp = now()
        db.execute(
            """UPDATE edits SET fence='expired' WHERE project=? AND path=?
            AND state IN ('open','ready') AND fence IS NULL AND expires<=?
            AND NOT EXISTS(SELECT 1 FROM sync_tickets t WHERE t.id=edits.id)""",
            (pid, key, stamp),
        )
        owner = db.execute(
            """SELECT editor FROM edits WHERE project=? AND path=?
            AND state IN ('open','ready') AND fence IS NULL
            AND NOT EXISTS(SELECT 1 FROM sync_tickets t WHERE t.id=edits.id)""",
            (pid, key),
        ).fetchone()
        if owner:
            raise ValueError(f"File already locked by {owner['editor']}")
        db.execute(
            """INSERT INTO edits(id,project,base,path,editor,expires,state)
            VALUES(?,?,?,?,?,?,'open')""",
            (identifier, pid, base, key, editor, stamp + ttl),
        )
        info = explain(job(db, identifier))
        audit(db, editor, "edit-begin", info)
    return info


def modify(vault, identifier, action, ttl=1800):
    with vault.connect() as db:
        db.execute("BEGIN IMMEDIATE")
        row = job(db, identifier)
        require(not row["remote"], "Use sync revoke for a remote ticket")
        require(row["state"] == "open", "Only open edits can be renewed or released")
        if action == "renew":
            check_ttl(ttl)
            active(db, row["editor"])
            stamp = now()
            require(not row["fence"] and row["expires"] > stamp, "Stale lease")
            db.execute(
                "UPDATE edits SET expires=? WHERE id=?", (stamp + ttl, identifier)
            )
        else:
            require(action == "release", "Unknown lease action")
            db.execute("UPDATE edits SET state='released' WHERE id=?", (identifier,))
        info = explain(job(db, identifier))
        audit(db, row["editor"], "edit-" + action, info)
    return info


def fingerprint(stream):
    st = os.fstat(stream.fileno())
    return (st.st_dev, st.st_ino, st.st_size, st.st_mtime_ns, st.st_ctime_ns)


def capture(source, out=None):
    """Reject a replacement or in-place write during capture. Never alter the input."""
    path = Path(source).absolute()
    digest, extra = hashlib.sha256(), hashlib.sha512()
    size = 0
    with oml.opened(path.parent, path.name) as stream:
        before = fingerprint(stream)
        while chunk := stream.read(1024 * 1024):
            size += len(chunk)
            require(size <= before[2], "Input grew during save")
            digest.update(chunk)
            extra.update(chunk)
            if out:
                out.write(chunk)
        with oml.opened(path.parent, path.name) as current:
            require(
                before == fingerprint(current) == fingerprint(stream)
                and size == before[2],
                "Input changed during save",
            )
    return digest.hexdigest(), extra.hexdigest(), size


def candidate(vault, row, source, stage):
    upload = isinstance(source, sync_blocks.Upload)
    require(
        not upload or (row["remote"] and source.identifier == row["id"]), "Wrong upload"
    )
    root, graph, project, files, target = base_records(
        vault, row["base"], row["path"], media=upload
    )
    with oml.opened(root, row["path"]) as original:
        oml.check_bytes(original, target)
    dest = stage / row["path"]
    dest.parent.mkdir(mode=0o700, parents=True)
    with dest.open("xb") as out:
        digest, extra, size = (
            source.capture(root, row["path"], out) if upload else capture(source, out)
        )
        out.flush()
        os.fsync(out.fileno())
    require(
        digest != target["sha256"],
        "Unchanged file. Release the lease or edit the file first",
    )
    # Keep the asset, replace the immutable file and its physical copy. Old
    # remote locations and verification events remain only in the parent.
    old = target["id"]
    copies = {
        r["id"]: r for r in graph.values() if r["kind"] == "copy" and r["file"] == old
    }
    package = next(c for c in copies.values() if c["store"] == "package")
    records = [
        r
        for r in graph.values()
        if r["id"] not in copies and r.get("copy") not in copies
    ]
    target.update(id=oml.fresh(), size=str(size), sha256=digest)
    if target["role"] == "edit":
        # The operator confirmed dependencies. No automated scan ran on these bytes.
        target["discovery"] = "manual"
        target.pop("method", None)
    if "sha512" in target:
        target["sha512"] = extra
    for r in files:
        for field in ("requires", "alternative"):
            if old in r.get(field, []):
                r[field] = [target["id"] if val == old else val for val in r[field]]
    records.append(dict(package, id=oml.fresh(), file=target["id"]))
    project.update(
        revision=oml.fresh(),
        parent=[row["base"]],
        published=max(project["published"], oml.now()),
    )
    data = oml.encode(records)
    transfer(root, stage, [r for r in files if r is not target])
    with oml.opened(stage, row["path"]) as stream:
        oml.check_bytes(stream, target)
    write(stage / "Project.ml", data)
    for path, _, _ in os.walk(stage, topdown=False):
        syncdir(path)
    return project["revision"], sha(data), digest


def pending_path(vault, identifier):
    require(re.fullmatch("[a-f0-9]{32}", identifier), "Invalid edit ID")
    return vault.root / "staging" / ("edit-" + identifier)


def prepare(vault, row, source):
    # The publication lock is held. Only an open edit can rebuild its own
    # uncommitted scratch directory after a crash. Keep ready packages intact.
    stage = pending_path(vault, row["id"])
    if stage.exists():
        # Never discard an operator's supplied working file during a retry.
        if not isinstance(source, sync_blocks.Upload):
            require(
                not Path(source).resolve().is_relative_to(stage.resolve()),
                "Move input outside staging",
            )
        shutil.rmtree(stage)
    stage.mkdir(mode=0o700)
    try:
        rev, seal, digest = candidate(vault, row, source, stage)
        syncdir(stage.parent)
    except (ValueError, OSError):
        shutil.rmtree(stage)
        raise
    # A failed commit can have an uncertain outcome. Leave the directory
    # in place until a fresh connection determines whether it is journaled.
    with vault.connect() as db:
        db.execute("BEGIN IMMEDIATE")
        active(db, row["editor"])
        if row["remote"]:
            sync_access.check(db, row["id"], now())
        require(
            job(db, row["id"])["state"] == "open",
            "Lease released or revoked during save",
        )
        db.execute(
            """UPDATE edits SET state='ready',revision=?,seal=?,digest=?
            WHERE id=?""",
            (rev, seal, digest, row["id"]),
        )
        audit(
            db,
            row["editor"],
            "edit-ready",
            {"id": row["id"], "revision": rev, "digest": digest},
        )


def overlaps(db, project, files):
    """An ordinary import may preserve a competing version, never bypass a live lock."""
    locked = db.execute(
        """SELECT e.path,a.fid,a.digest FROM edits e
        JOIN assets a ON a.rev=e.base AND a.path=e.path
        WHERE e.project=? AND e.state IN ('open','ready')
        AND e.fence IS NULL AND e.expires>?
        AND NOT EXISTS(SELECT 1 FROM sync_tickets t WHERE t.id=e.id)""",
        (project, now()),
    ).fetchall()
    if not locked:
        return False
    proposed = {r["path"]: (r["id"], r["sha256"]) for r in files}
    return any(proposed.get(r["path"]) != (r["fid"], r["digest"]) for r in locked)


def finish(db, identifier, revision, seal, current):
    """Fence stale writers in the same transaction as the head and receipt."""
    row = job(db, identifier)
    require(
        row["state"] == "ready" and row["revision"] == revision and row["seal"] == seal,
        "Unapproved or revoked save",
    )
    active(db, row["editor"])
    stamp = now()
    reason = row["fence"]
    if row["remote"]:
        locked = sync_access.check_promotion(db, row, stamp)
        reason = reason or locked
    if current != row["base"]:
        reason = "head changed"
    elif stamp >= row["expires"]:
        reason = reason or "expired"
    state = "conflict" if reason else "current"
    db.execute(
        "UPDATE edits SET state=?,fence=?,previous=? WHERE id=?",
        (state, reason, current, identifier),
    )
    audit(db, row["editor"], "edit-save", explain(job(db, identifier)))
    return bool(reason)


def save(vault, identifier, source=None, *, remote=False):
    """No acknowledgement before commit. A retry cannot substitute other bytes."""
    local_storage(vault)
    with vault.exclusive():
        with vault.connect() as db:
            row = job(db, identifier)
            require(
                bool(row["remote"]) == remote, "Use the matching submission channel"
            )
            if remote:
                access = sync_access.check(db, identifier, now())
                require(
                    bool(access["media"]) == isinstance(source, sync_blocks.Upload),
                    "Wrong ticket mode",
                )
        require(
            row["state"] in ("open", "ready", *TERMINAL), "Released or revoked edit"
        )
        if row["state"] == "open":
            require(source is not None, "No prepared save. Retry with the working file")
            prepare(vault, row, source)
            with vault.connect() as db:
                row = job(db, identifier)
        elif source is not None:
            require(
                (
                    source.digest
                    if isinstance(source, sync_blocks.Upload)
                    else capture(source)[0]
                )
                == row["digest"],
                "Different bytes require a new edit",
            )
        if row["state"] in TERMINAL:
            vault.check(row["revision"])
        else:
            require(row["state"] == "ready", "Revoked edit")
            path = vault.root / "packages" / row["seal"]
            if not path.exists():
                # Pre-upgrade journals used the manifest seal for staging.
                path = vault.root / "staging" / row["seal"]
                if not path.exists():
                    path = pending_path(vault, identifier)
            file = path / "Project.ml"
            require(sha(snapshot(file)[0]) == row["seal"], "Journaled manifest changed")
            vault._publish(file, edit=identifier)
        return status(vault, identifier)


def commands(sub):
    options = sub.add_parser(
        "edit", help="Reserve a file and publish a recoverable revision"
    ).add_subparsers(dest="action", required=True)
    p = options.add_parser("begin")
    p.add_argument("rev")
    p.add_argument("path")
    p.add_argument("--editor", required=True)
    p.add_argument("--ttl", type=int, default=1800)
    p.add_argument(
        "--confirm-dependencies",
        action="store_true",
        help="The edit retains its listed dependencies and coverage",
    )
    for name in ("status", "renew", "release", "save", "recover"):
        p = options.add_parser(name)
        p.add_argument("id", nargs="?" if name == "status" else None)
        if name == "save":
            p.add_argument("file")
        if name == "renew":
            p.add_argument("--ttl", type=int, default=1800)


def run(vault, a):
    if a.action == "begin":
        return begin(
            vault,
            a.rev,
            a.path,
            a.editor,
            a.ttl,
            confirm_dependencies=a.confirm_dependencies,
        )
    if a.action == "status":
        return status(vault, a.id)
    if a.action in ("renew", "release"):
        return modify(vault, a.id, a.action, a.ttl if a.action == "renew" else 1800)
    return save(vault, a.id, a.file if a.action == "save" else None)
