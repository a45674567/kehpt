"""Local, operator-managed vault. Each workspace has a separate root and database."""

import errno
import fcntl
import hashlib
import json
import os
import re
import sqlite3
import subprocess
import sys
import tempfile
import time
from contextlib import contextmanager
from pathlib import Path

import feedback

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "standards/open-media-list/tools"))
import oml

SCHEMA = (HERE / "schema.sql").read_text(encoding="utf-8")


def storage_full(exc):
    return (isinstance(exc, OSError) and exc.errno in (errno.ENOSPC, errno.EDQUOT)) or (
        isinstance(exc, sqlite3.Error)
        and getattr(exc, "sqlite_errorcode", 0) & 255 == sqlite3.SQLITE_FULL
    )


def require(ok, message):
    if not ok:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def syncdir(path):
    fd = os.open(path, os.O_RDONLY | os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def write(path, data):
    with path.open("xb") as dst:
        dst.write(data)
        dst.flush()
        os.fsync(dst.fileno())


def snapshot(file):
    with oml.opened(file.parent, file.name) as stream:
        data = stream.read(oml.LIMIT + 1)
    return parse_snapshot(data)


def parse_snapshot(data):
    require(len(data) <= oml.LIMIT, "Oversized list")
    graph = oml.validate(oml.parse(data))
    project = next(r for r in graph.values() if r["kind"] == "project")
    files, gaps = oml.select(graph)
    require(not gaps, "Unresolved edit requirements")
    embedded = {c["file"] for c in graph.values() if c.get("store") == "package"}
    require(
        all(f["id"] in embedded for f in files),
        "First materialize a complete ordinary package",
    )
    return data, graph, project, files


def transfer(source, target, files):
    """A retry only reuses complete, rechecked files. Neither root is an overlay."""
    for f in files:
        dest = target / f["path"]
        dest.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
        if not dest.exists():
            with tempfile.NamedTemporaryFile(dir=dest.parent) as tmp:
                with oml.opened(source, f["path"]) as stream:
                    oml.check_bytes(stream, f, tmp)
                tmp.flush()
                os.fsync(tmp.fileno())
                os.link(tmp.name, dest)
            syncdir(dest.parent)
        with oml.opened(target, f["path"]) as stream:
            oml.check_bytes(stream, f)


def audit(db, actor, action, detail):
    db.execute(
        "INSERT INTO audit(stamp,actor,action,detail) VALUES(?,?,?,?)",
        (int(time.time()), actor, action, json.dumps(detail, sort_keys=True)),
    )


class Vault:
    def __init__(self, root):
        self.root = Path(root).absolute()
        self.root.mkdir(parents=True, exist_ok=True, mode=0o700)
        require(
            not self.root.is_symlink()
            and self.root.stat().st_uid == os.getuid()
            and not self.root.stat().st_mode & 0o077,
            "Use a private workspace directory (0700)",
        )
        for name in ("packages", "staging", "renders"):
            folder = self.root / name
            folder.mkdir(exist_ok=True, mode=0o700)
            require(not folder.is_symlink(), "Unsafe workspace root")
        with self.connect() as db:
            db.executescript(SCHEMA)

    @contextmanager
    def connect(self):
        db = sqlite3.connect(self.root / "workspace.sqlite3", timeout=10)
        db.row_factory = sqlite3.Row
        db.execute("PRAGMA foreign_keys=ON")
        db.execute("PRAGMA synchronous=FULL")
        try:
            with db:
                yield db
        finally:
            db.close()

    @contextmanager
    def exclusive(self):
        with (self.root / "publish.lock").open("a") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            yield

    def folder(self, rev):
        with self.connect() as db:
            row = db.execute(
                "SELECT seal FROM revisions WHERE rev=?", (rev,)
            ).fetchone()
        require(row, "Unknown revision")
        return self.root / "packages" / row["seal"]

    def publish(self, file, limit=None, dry=False):
        if dry:
            return self._publish(file, limit, dry=True)
        with self.exclusive():
            return self._publish(file, limit)

    def _publish(self, file, limit=None, dry=False, *, edit=None):
        """Caller holds the publication lock for all writes."""
        file = Path(file).absolute()
        data, graph, project, files = snapshot(file)
        rev, pid, seal = project["revision"], project["id"], sha(data)
        total = sum(int(f["size"]) for f in files)
        result = {"revision": rev, "project": pid, "bytes": total, "files": len(files)}
        if dry:
            return dict(result, state="estimate")
        require(limit is None or total <= limit, "Job exceeds byte budget")
        with self.connect() as db:
            prior = db.execute(
                "SELECT seal FROM revisions WHERE rev=?", (rev,)
            ).fetchone()
            if prior:
                require(prior[0] == seal, "Existing revision has different content")
                self.check(rev)
                return dict(result, state="already stored")
            pending = db.execute(
                "SELECT id FROM edits WHERE revision=?", (rev,)
            ).fetchone()
            require(
                not pending or pending["id"] == edit,
                "Use edit recover for a journaled revision",
            )
            current = db.execute(
                "SELECT rev FROM heads WHERE project=?", (pid,)
            ).fetchone()
            parents = project.get("parent", [])
            for parent in parents:
                if db.execute(
                    "SELECT 1 FROM revisions WHERE rev=?", (parent,)
                ).fetchone():
                    oml.relink(oml.load(self.folder(parent) / "Project.ml"), graph)
            conflict = bool(current and current[0] not in parents)
            dest = self.root / "packages" / seal
            stage = self.root / "staging" / seal
            if edit and not dest.exists():
                from edits import pending_path

                require(
                    file.parent in (stage, pending_path(self, edit)),
                    "Wrong edit staging directory",
                )
                stage = file.parent
            if not dest.exists():
                stage.mkdir(exist_ok=True, mode=0o700)
                transfer(file.parent, stage, files)
                if not (stage / "Project.ml").exists():
                    write(stage / "Project.ml", data)
                require(
                    (stage / "Project.ml").read_bytes() == data, "Staged list differs"
                )
                for path, _, _ in os.walk(stage, topdown=False):
                    syncdir(path)
                os.rename(stage, dest)
            else:
                # Replay after an interruption between the durable rename and DB commit.
                require(
                    (dest / "Project.ml").read_bytes() == data,
                    "Interrupted list differs",
                )
                oml.process(graph, None, {"package": dest})
            # Also sync the two directory entries when retrying a rename.
            syncdir(dest.parent)
            syncdir(stage.parent)
            db.execute("BEGIN IMMEDIATE")
            if edit:
                from edits import finish

                conflict = finish(db, edit, rev, seal, current[0] if current else None)
            elif current and not conflict:
                from edits import overlaps

                if overlaps(db, pid, files):
                    conflict = True
                    result["reason"] = "active file lock"
            db.execute(
                "INSERT INTO revisions VALUES(?,?,?,?)",
                (rev, pid, seal, int(time.time())),
            )
            db.executemany(
                "INSERT INTO assets(rev,fid,asset,name,path,digest) VALUES(?,?,?,?,?,?)",
                [
                    (rev, f["id"], f["asset"], f["name"], f["path"], f["sha256"])
                    for f in files
                ],
            )
            if not conflict:
                db.execute("INSERT OR REPLACE INTO heads VALUES(?,?)", (pid, rev))
            result.update(
                state="conflict" if conflict else "current",
                previous=current[0] if current else None,
            )
            audit(db, "operator", "publish", result)
        return result

    def check(self, rev):
        root = self.folder(rev)
        data, graph, project, files = snapshot(root / "Project.ml")
        require(
            sha(data) == root.name and project["revision"] == rev,
            "Revision digest mismatch",
        )
        oml.process(graph, None, {"package": root})
        return {"verified": len(files), "revision": rev}

    def checkout(self, rev, output):
        root = self.folder(rev)
        self.check(rev)
        data, _, _, files = snapshot(root / "Project.ml")
        dest = Path(output).absolute()
        require(
            not dest.resolve().is_relative_to(self.root.resolve()),
            "Choose an external directory",
        )
        dest.mkdir(mode=0o700)
        transfer(root, dest, files)
        write(dest / "Project.ml", data)
        syncdir(dest)
        return {"files": len(files), "revision": rev}

    def revisions(self):
        with self.connect() as db:
            return [
                dict(r)
                for r in db.execute("""SELECT r.project,r.rev,r.created,
                r.rev=h.rev AS current FROM revisions r JOIN heads h ON r.project=h.project
                ORDER BY r.rowid DESC""")
            ]

    def pull(self, remote, prefix, budget, dry=False, *, expect=None, part_bytes=None):
        from transfer import pull

        return pull(self, remote, prefix, budget, dry, expect, part_bytes)

    def pin_status(self, rev):
        """Recheck all local bytes, never rely on a database flag or cached partials."""
        with self.connect() as db:
            if not db.execute("SELECT 1 FROM revisions WHERE rev=?", (rev,)).fetchone():
                return {"revision": rev, "state": "absent", "pinned": False}
        try:
            return {**self.check(rev), "state": "verified", "pinned": True}
        except (OSError, ValueError) as exc:
            return {
                "revision": rev,
                "state": "damaged",
                "pinned": False,
                "reason": str(exc),
            }

    def choose(self, rev, expected):
        """Place an existing, verified revision at the head after explicit conflict review."""
        with self.exclusive(), self.connect() as db:
            self.check(rev)
            db.execute("BEGIN IMMEDIATE")
            row = db.execute(
                "SELECT project FROM revisions WHERE rev=?", (rev,)
            ).fetchone()
            require(row, "Unknown revision")
            changed = db.execute(
                "UPDATE heads SET rev=? WHERE project=? AND rev=?",
                (rev, row[0], expected),
            )
            require(changed.rowcount == 1, "Head changed. Review both versions again")
            audit(db, "operator", "choose", {"new": rev, "previous": expected})
        return {"current": rev, "retained": expected}

    def backup(self, output):
        """Create a new isolated recovery copy. Never copy live grants or queued notifications."""
        out = Path(output).absolute()
        require(
            not out.resolve().is_relative_to(self.root.resolve()),
            "Choose an external destination",
        )
        out.mkdir(mode=0o700)
        clone = Vault(out)
        with self.exclusive(), self.connect() as source, clone.connect() as dest:
            source.execute("BEGIN")
            for r in source.execute("SELECT rev,seal FROM revisions ORDER BY rowid"):
                self.check(r["rev"])
                clone.publish(self.root / "packages" / r["seal"] / "Project.ml")
                clone.check(r["rev"])
            # Publishing to the clone assigns the time of the backup. Restore the
            # original local arrival times after verifying all package identities.
            dest.executemany(
                "UPDATE revisions SET created=? WHERE rev=? AND seal=?",
                source.execute("SELECT created,rev,seal FROM revisions"),
            )
            # Only committed receipts are portable. A restore grants no locks.
            dest.executemany(
                "INSERT INTO edits VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",
                source.execute(
                    "SELECT * FROM edits WHERE state IN ('current','conflict')"
                ),
            )
            # Transactions on the source ensure that notes, views and pointers agree.
            for table in (
                "pull_rates",
                "pull_usage",
                "review_drives",
                "review_policy",
                "heads",
                "assets",
                "spans",
                "tag_reviews",
                "views",
                "notes",
                "attachments",
                "audit",
            ):
                dest.execute(f"DELETE FROM {table}")
                for row in source.execute(f"SELECT * FROM {table}"):
                    if table == "attachments":
                        feedback.checked(row["data"], row["digest"])
                    marks = ",".join("?" for _ in row)
                    dest.execute(f"INSERT INTO {table} VALUES({marks})", tuple(row))
            for row in dest.execute("SELECT rev,fid,info FROM assets").fetchall():
                info = json.loads(row["info"])
                info.pop("render", None)
                dest.execute(
                    "UPDATE assets SET info=? WHERE rev=? AND fid=?",
                    (json.dumps(info), row["rev"], row["fid"]),
                )
            audit(dest, "operator", "restored", {"sessions": 0, "grants": 0})
        write(out / "backup.complete", json.dumps(clone.revisions()).encode())
        syncdir(out)
        return {"verifiedRevisions": len(clone.revisions()), "reindexRequired": True}

    def mount_remote(self, remote, prefix, mountpoint, quota, execute=False):
        """Constrain the VFS view to the chosen remote prefix. Treat streams as unverified."""
        require(
            re.fullmatch(r"[A-Za-z0-9_][A-Za-z0-9_-]*", remote),
            "Choose a configured remote",
        )
        oml.check_path(prefix)
        origin = f"{remote}:{prefix}"
        return self._mount(origin, mountpoint, quota, execute)

    def _mount(self, origin, mountpoint, quota, execute):
        require(quota > 0, "Specify a positive cache budget")
        dest = Path(mountpoint).resolve()
        require(
            dest.is_dir()
            and not any(dest.iterdir())
            and not dest.is_relative_to(self.root.resolve()),
            "Use an empty external mountpoint",
        )
        cache = (
            self.root
            / "renders"
            / ("mount-" + sha((origin + "\0" + str(dest)).encode()))
        )
        args = [
            "rclone",
            "mount",
            origin,
            str(dest),
            "--read-only",
            "--vfs-cache-mode",
            "full",
            "--vfs-cache-max-size",
            str(quota),
            "--vfs-read-ahead",
            "16M",
            "--cache-dir",
            str(cache),
        ]
        if execute:
            subprocess.run(args, check=True)
        return args

    def mount(self, rev, mountpoint, quota, execute=False):
        if execute:
            self.check(rev)
        return self._mount(str(self.folder(rev)), mountpoint, quota, execute)

    def compare(self, left, right):
        """Compare two saved graphs by persistent asset/file IDs. Never match solely by name."""
        data = []
        for rev in (left, right):
            root = self.folder(rev)
            raw, _graph, project, files = snapshot(root / "Project.ml")
            require(sha(raw) == root.name, "Snapshot changed")
            data.append((project["id"], {f["id"]: f for f in files}))
        require(data[0][0] == data[1][0], "Choose versions of one project")
        a, b = data[0][1], data[1][1]
        changes = []
        removed = set(a) - set(b)
        added = set(b) - set(a)
        for k in sorted(removed):
            choices = [
                x
                for x in added
                if a[k]["asset"] == b[x]["asset"] and a[k]["role"] == b[x]["role"]
            ]
            if (
                len(choices) == 1
                and sum(
                    a[i]["asset"] == a[k]["asset"] and a[i]["role"] == a[k]["role"]
                    for i in removed
                )
                == 1
            ):
                changes.append(
                    {"change": "replacement", "before": a[k], "after": b[choices[0]]}
                )
                added.remove(choices[0])
            else:
                changes.append({"change": "removed", "before": a[k]})
        for k in sorted(added):
            changes.append({"change": "added", "after": b[k]})
        for k in sorted(set(a) & set(b)):
            if a[k] != b[k]:
                changes.append({"change": "record", "before": a[k], "after": b[k]})
        return {"before": left, "after": right, "changes": changes}
