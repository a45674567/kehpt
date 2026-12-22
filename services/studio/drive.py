"""Read-only, revision-bound block cache for a single operator's remote drive."""

import fcntl
import json
import os
import re
import tempfile
from collections import OrderedDict
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from threading import Lock

import costs
from store import oml, parse_snapshot, require, sha, snapshot
from transfer import Source, append_file

MAP_LIMIT = 64 * 1024 * 1024
DEFAULT_BLOCK = 4 * 1024 * 1024
FORMAT = "kehpt-drive-1"
DIGEST = re.compile("[0-9a-f]{64}")


class BlockHashes:
    """Hash exactly the bytes that the whole-file OML verifier consumes."""

    def __init__(self, block):
        self.block = block
        self.buf = bytearray()
        self.hashes = []

    def write(self, data):
        view = memoryview(data)
        while view:
            n = min(len(view), self.block - len(self.buf))
            self.buf.extend(view[:n])
            view = view[n:]
            if len(self.buf) == self.block:
                self.hashes.append(sha(self.buf))
                self.buf.clear()

    def finish(self):
        if self.buf:
            self.hashes.append(sha(self.buf))
        return self.hashes


def build_map(manifest, output, block=DEFAULT_BLOCK):
    costs.validate_part(block)
    file = Path(manifest).absolute()
    raw, _, project, files = snapshot(file)
    hashes = {}
    count = 0
    for f in files:
        count += (int(f["size"]) + block - 1) // block
        require(count * 67 <= MAP_LIMIT, "Drive map too large. Increase block size.")
        sink = BlockHashes(block)
        with oml.opened(file.parent, f["path"]) as stream:
            oml.check_bytes(stream, f, sink)
        hashes[f["path"]] = sink.finish()
    data = json.dumps(
        {
            "format": FORMAT,
            "manifest": raw.decode(),
            "blockBytes": block,
            "hashes": hashes,
        },
        ensure_ascii=False,
        sort_keys=True,
        separators=(",", ":"),
    ).encode()
    require(len(data) <= MAP_LIMIT, "Drive map too large. Increase block size.")
    with os.fdopen(
        os.open(output, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600), "wb"
    ) as dst:
        dst.write(data)
    return {
        "revision": project["revision"],
        "mapSha256": sha(data),
        "files": len(files),
        "blocks": count,
        "blockBytes": block,
    }


class Drive:
    """One writer per workspace and origin. Different prefixes may run concurrently."""

    def __init__(
        self,
        vault,
        remote,
        prefix,
        index,
        expected,
        quota,
        ahead=False,
        *,
        offline=False,
    ):
        require(not (ahead and offline), "Offline drives cannot prefetch")
        self.offline = offline
        self.source = Source(vault, remote, prefix)
        path = Path(index).absolute()
        with oml.opened(path.parent, path.name) as stream:
            data = stream.read(MAP_LIMIT + 1)
        require(
            len(data) <= MAP_LIMIT and sha(data) == expected,
            "Unexpected drive map digest",
        )
        info = json.loads(data)
        require(
            isinstance(info, dict)
            and info.get("format") == FORMAT
            and isinstance(info.get("manifest"), str),
            "Invalid drive map",
        )
        self.block = info.get("blockBytes")
        costs.validate_part(self.block)
        require(quota >= self.block, "Cache must hold at least one block")
        self.quota = quota
        self.manifest = info["manifest"].encode()
        _, _, project, files = parse_snapshot(self.manifest)
        self.revision = project["revision"]
        self.sizes = {f["path"]: int(f["size"]) for f in files}
        self.hashes = info.get("hashes")
        require(
            isinstance(self.hashes, dict) and self.hashes.keys() == self.sizes.keys(),
            "Wrong drive file set",
        )
        for key, size in self.sizes.items():
            digests = self.hashes[key]
            require(
                isinstance(digests, list)
                and len(digests) == (size + self.block - 1) // self.block
                and all(isinstance(d, str) and DIGEST.fullmatch(d) for d in digests),
                "Invalid block map",
            )
        self.identity = expected
        with vault.connect() as db:
            pinned = db.execute(
                "SELECT 1 FROM revisions WHERE rev=? AND seal=?",
                (self.revision, sha(self.manifest)),
            ).fetchone()
        self.pin = vault.root / "packages" / sha(self.manifest) if pinned else None
        self.folder = (
            vault.root / "renders" / ("drive-" + sha(self.source.root.encode()))
        )
        self.folder.mkdir(mode=0o700, exist_ok=True)
        require(not self.folder.is_symlink(), "Unsafe cache directory")
        self.lock = Lock()
        self.fetch = Lock()
        self.entries = OrderedDict()
        self.used = 0
        self.pending = None
        self.metrics = {
            k: 0
            for k in (
                "hits",
                "pinReads",
                "remoteReads",
                "remoteBytes",
                "evictions",
                "corrupt",
                "prefetched",
                "failures",
            )
        }
        self.lease = append_file(self.folder / "drive.lock")
        try:
            try:
                fcntl.flock(self.lease, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError as exc:
                raise ValueError("This workspace already has this drive open") from exc
            items = []
            for item in self.folder.iterdir():
                if item.name == "drive.lock":
                    continue
                require(not item.is_symlink() and item.is_file(), "Unsafe cache entry")
                if item.name.startswith(".incoming-"):
                    item.unlink()
                    continue
                require(DIGEST.fullmatch(item.name), "Unexpected cache entry")
                meta = item.stat()
                items.append((meta.st_mtime_ns, item.name, meta.st_size))
            for _, name, size in sorted(items):
                self.entries[name] = size
                self.used += size
            self._trim(0)
            self.worker = ThreadPoolExecutor(max_workers=1) if ahead else None
        except BaseException:
            self.lease.close()
            raise

    def __enter__(self):
        return self

    def __exit__(self, *args):
        if self.worker:
            self.worker.shutdown(wait=True, cancel_futures=True)
        self.lease.close()

    def status(self):
        with self.lock:
            return {
                **self.metrics,
                "revision": self.revision,
                "cacheBytes": self.used,
                "cacheLimit": self.quota,
                "cachedBlocks": len(self.entries),
            }

    def _trim(self, space):
        while self.used + space > self.quota:
            name = next(iter(self.entries))
            (self.folder / name).unlink(missing_ok=True)
            self.used -= self.entries.pop(name)
            self.metrics["evictions"] += 1

    def _store(self, name, data):
        self._trim(len(data))
        with tempfile.NamedTemporaryFile(
            dir=self.folder, prefix=".incoming-", delete=False
        ) as tmp:
            path = Path(tmp.name)
            try:
                tmp.write(data)
                tmp.flush()
                os.replace(path, self.folder / name)
            finally:
                path.unlink(missing_ok=True)
        self.entries[name] = len(data)
        self.used += len(data)

    def _cached(self, name, size, digest):
        if name not in self.entries:
            return None
        try:
            with oml.opened(self.folder, name) as src:
                data = src.read(size + 1)
        except FileNotFoundError:
            data = None
        if data is not None and len(data) == size and sha(data) == digest:
            self.entries.move_to_end(name)
            os.utime(self.folder / name, follow_symlinks=False)
            self.metrics["hits"] += 1
            return data
        (self.folder / name).unlink(missing_ok=True)
        self.used -= self.entries.pop(name)
        self.metrics["corrupt"] += 1
        return None

    def _block(self, key, number, speculative=False):
        require(not self.lease.closed, "Closed drive")
        offset = number * self.block
        size = min(self.block, self.sizes[key] - offset)
        digest = self.hashes[key][number]
        name = sha(f"{self.identity}:{key}:{number}".encode())
        if self.pin:
            with oml.opened(self.pin, key) as src:
                src.seek(offset)
                data = src.read(size)
            require(len(data) == size and sha(data) == digest, "Damaged offline pin")
            with self.lock:
                self.metrics["pinReads"] += 1
            return data
        if not speculative:
            with self.lock:
                data = self._cached(name, size, digest)
                if data is not None:
                    return data
        # Serialize misses and check again after waiting. Hits stay available
        # while a slow or disconnected source is being retried.
        with self.fetch:
            with self.lock:
                if speculative and (
                    name in self.entries or self.used + size > self.quota
                ):
                    return None
                data = self._cached(name, size, digest)
                if data is not None:
                    return data
            try:
                require(not self.offline, "Block unavailable offline")
                data = self.source.read(key, offset, size, timeout=20)
                require(
                    len(data) == size and sha(data) == digest, "Changed remote block"
                )
                with self.lock:
                    self._store(name, data)
                    self.metrics["remoteReads"] += 1
                    self.metrics["remoteBytes"] += size
                    if speculative:
                        self.metrics["prefetched"] += 1
            except (ValueError, OSError):
                with self.lock:
                    self.metrics["failures"] += 1
                raise
            return data

    def preload(self, key, offset=0, length=None):
        """Read a bounded working set before opening the editor."""
        require(key in self.sizes, "File is outside this project")
        size = self.sizes[key]
        stop = size if length is None else offset + length
        require(0 <= offset < stop <= size, "Invalid preload range")
        start = offset // self.block * self.block
        end = min(size, ((stop + self.block - 1) // self.block) * self.block)
        require(
            self.pin or end - start <= self.quota,
            "Selected blocks exceed the drive cache",
        )
        for _ in self.chunks(key, start, end):
            pass
        return {
            **self.status(),
            "path": key,
            "firstByte": start,
            "lastByte": end - 1,
            "readyBytes": end - start,
        }

    def chunks(self, key, start, stop):
        """Yield verified slices for a half-open interval. Retry the request on a miss offline."""
        require(
            key in self.sizes and 0 <= start <= stop <= self.sizes[key],
            "Invalid read range",
        )
        while start < stop:
            number, skip = divmod(start, self.block)
            block = self._block(key, number)
            take = min(stop - start, len(block) - skip)
            start += take
            if self.worker and not self.pin and number + 1 < len(self.hashes[key]):
                with self.lock:
                    if self.pending is None or self.pending.done():
                        self.pending = self.worker.submit(
                            self._block, key, number + 1, True
                        )
            yield block[skip : skip + take]
