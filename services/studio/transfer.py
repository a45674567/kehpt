"""Read-only rclone transfers. Only a published, verified package is an offline pin."""

import fcntl
import json
import os
import re
import stat
import subprocess
import tempfile
from pathlib import Path

import costs
from store import oml, require, sha, snapshot, syncdir


def command(args, key=None, *, timeout=600):
    try:
        process = subprocess.run(
            ["rclone", *args, "--retries", "1", "--low-level-retries", "1"],
            input=(key + "\n").encode() if key else b"",
            capture_output=True,
            check=False,
            timeout=timeout,
        )
    except subprocess.TimeoutExpired as exc:
        raise ValueError("Remote read timed out") from exc
    require(process.returncode == 0, "Remote read failed. Check access and retry.")
    return process.stdout


class Source:
    def __init__(self, vault, remote, prefix):
        require(
            re.fullmatch(r"[A-Za-z0-9_][A-Za-z0-9_-]*", remote), "Use a named remote"
        )
        oml.check_path(prefix)
        self.root = f"{remote}:{prefix}"
        self.vault = vault

    def size(self, key):
        costs.check(self.vault, [(0, 1)], category="stat")
        info = json.loads(command(["lsjson", "--stat", f"{self.root}/{key}"]))
        require(
            isinstance(info, dict)
            and info.get("IsDir") is False
            and type(info.get("Size")) is int
            and info["Size"] >= 0,
            "Expected a regular remote object of known size",
        )
        return info["Size"]

    def read(self, key, offset, size, *, timeout=600):
        category = "manifest" if key == "Project.ml" else "media"
        costs.check(self.vault, [(size, 1)], category=category)
        data = command(
            [
                "cat",
                self.root,
                "--files-from-raw",
                "-",
                "--no-traverse",
                "--offset",
                str(offset),
                "--count",
                str(size),
            ],
            key,
            timeout=timeout,
        )
        require(len(data) == size, "Incomplete remote range. Retry the pull.")
        return data

    def manifest(self):
        size = self.size("Project.ml")
        require(0 < size <= oml.LIMIT, "Invalid remote list size")
        return self.read("Project.ml", 0, size)


def append_file(path):
    fd = os.open(
        path,
        os.O_CREAT | os.O_APPEND | os.O_WRONLY | os.O_NOFOLLOW | os.O_NONBLOCK,
        0o600,
    )
    stream = os.fdopen(fd, "ab")
    meta = os.fstat(fd)
    if not stat.S_ISREG(meta.st_mode) or meta.st_nlink != 1:
        stream.close()
        raise ValueError("Unsafe cache file")
    return stream


def remaining(cache, files, block, manifest_size):
    yield 0, 1
    yield manifest_size, 1
    for f in files:
        part = cache / f["sha256"]
        offset = part.lstat().st_size if part.exists() else 0
        require(offset <= int(f["size"]), "Oversized staged file")
        yield 0, 1
        yield from costs.parts(int(f["size"]) - offset, block)


def stage(source, cache, root, f, block, metrics):
    key, size = f["path"], int(f["size"])
    require(source.size(key) == size, "Remote object size changed")
    part = cache / f["sha256"]
    with append_file(part) as out:
        offset = os.fstat(out.fileno()).st_size
        require(offset <= size, "Oversized staged file")
        metrics["reusedBytes"] += offset
        while offset < size:
            data = source.read(key, offset, min(block, size - offset))
            out.write(data)
            out.flush()
            os.fsync(out.fileno())
            offset += len(data)
            metrics["partsRead"] += 1
            metrics["downloadedBytes"] += len(data)
    dest = root / key
    dest.parent.mkdir(parents=True, exist_ok=True)
    try:
        with oml.opened(cache, part.name) as src, dest.open("xb") as dst:
            oml.check_bytes(src, f, dst)
    except oml.Invalid:
        part.unlink()  # Discard only the disposable, mismatched incoming file.
        raise


def pull(vault, remote, prefix, budget, dry, expect, part_bytes):
    block = costs.DEFAULT_PART if part_bytes is None else part_bytes
    costs.validate_part(block)
    require(
        expect is None or re.fullmatch("[0-9a-f]{64}", expect),
        "Expected a lowercase SHA-256",
    )
    require(budget >= 0, "Invalid byte budget")
    source = Source(vault, remote, prefix)
    data = source.manifest()
    seal = sha(data)
    require(expect is None or seal == expect, "Unexpected remote manifest")
    with tempfile.TemporaryDirectory(dir=vault.root / "staging") as tmp:
        root = Path(tmp)
        file = root / "Project.ml"
        file.write_bytes(data)
        _, _, project, files = snapshot(file)
        total = sum(int(f["size"]) for f in files)
        if dry:
            quote = costs.check(
                vault, costs.requests(len(data), [int(f["size"]) for f in files], block)
            )
            return dict(
                vault.publish(file, dry=True),
                manifestSha256=seal,
                byteBudgetOk=total <= budget,
                objects=[{k: f[k] for k in ("path", "size", "sha256")} for f in files],
                coldPull=quote,
            )
        require(total <= budget, "Transfer exceeds byte budget")
        cache = vault.root / "staging" / ("pull-" + seal)
        cache.mkdir(mode=0o700, exist_ok=True)
        require(not cache.is_symlink(), "Unsafe pull cache")
        metrics = {
            "manifestSha256": seal,
            "downloadedBytes": 0,
            "reusedBytes": 0,
            "partsRead": 0,
        }
        with append_file(cache / "job.lock") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            with vault.connect() as db:
                prior = db.execute(
                    "SELECT 1 FROM revisions WHERE rev=?", (project["revision"],)
                ).fetchone()
            if prior:
                # publish checks the existing seal and re-verifies local bytes.
                metrics["reusedBytes"] = total
            else:
                quote = costs.check(vault, remaining(cache, files, block, len(data)))
                require(
                    quote is None or quote["withinLimit"], "Monthly pull limit exceeded"
                )
                for f in files:
                    stage(source, cache, root, f, block, metrics)
                require(
                    source.manifest() == data, "Remote manifest changed during transfer"
                )
            result = vault.publish(file, budget)
            for f in files:
                (cache / f["sha256"]).unlink(missing_ok=True)
            syncdir(cache)
            return dict(result, **metrics, pinned=True)
