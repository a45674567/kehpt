"""Fixed-size blocks for one authorized source and one immutable proposed version."""

import hashlib
import json
import os
import re
import tempfile
from pathlib import Path

from store import oml, require, sha, syncdir

BLOCK = 4 * 1024 * 1024
MAX_BYTES = 64 * 1024**3
MAP_LIMIT = 2 * 1024**2
LOCAL = "client"
HASH = re.compile("[0-9a-f]{64}")


def valid_digest(value):
    return isinstance(value, str) and HASH.fullmatch(value)


def validate(plan, limit=MAX_BYTES):
    require(
        isinstance(plan, dict) and set(plan) == {"size", "digest", "blocks"},
        "Invalid block plan",
    )
    size = plan["size"]
    require(type(size) is int and 0 < size <= limit, "Invalid media size")
    blocks = plan["blocks"]
    require(
        valid_digest(plan["digest"])
        and isinstance(blocks, list)
        and len(blocks) == (size + BLOCK - 1) // BLOCK
        and all(valid_digest(x) for x in blocks),
        "Invalid block hashes",
    )
    tail = size % BLOCK
    require(not tail or blocks[-1] not in blocks[:-1], "Conflicting block lengths")
    return plan


def spec(info):
    media = info["media"]
    require(
        isinstance(media, dict) and set(media) == {"source", "limit"},
        "Invalid media ticket",
    )
    require(
        type(media["limit"]) is int and 0 < media["limit"] <= MAX_BYTES,
        "Invalid byte limit",
    )
    require(
        validate(media["source"])["digest"] == info["sourceSha256"],
        "Wrong media source",
    )
    return media


def length(plan, index):
    require(
        type(index) is int and 0 <= index < len(plan["blocks"]), "Block outside file"
    )
    return min(BLOCK, plan["size"] - index * BLOCK)


def scan(stream, limit, put=None):
    size = os.fstat(stream.fileno()).st_size
    require(0 < size <= limit, "File exceeds media limit or is empty")
    digest = hashlib.sha256()
    blocks = []
    remaining = size
    while remaining:
        data = stream.read(min(BLOCK, remaining))
        require(len(data) == min(BLOCK, remaining), "Short media read")
        digest.update(data)
        key = sha(data)
        blocks.append(key)
        if put:
            put(key, data)
        remaining -= len(data)
    require(not stream.read(1), "Media grew during capture")
    return {"size": size, "digest": digest.hexdigest(), "blocks": blocks}


def read_part(stream, plan, index):
    size = length(plan, index)
    stream.seek(index * BLOCK)
    data = stream.read(size)
    require(
        len(data) == size and sha(data) == plan["blocks"][index], "Changed source block"
    )
    return data


def get(db, owner, key):
    row = db.execute(
        "SELECT content FROM sync_blocks WHERE owner=? AND digest=?", (owner, key)
    ).fetchone()
    if row and sha(row[0]) == key:
        return row[0]
    return None


def put(db, owner, key, data):
    require(0 < len(data) <= BLOCK and sha(data) == key, "Invalid block")
    db.execute("INSERT OR REPLACE INTO sync_blocks VALUES(?,?,?)", (owner, key, data))


def local_put(vault, key, data):
    with vault.connect() as db:
        db.execute("BEGIN IMMEDIATE")
        if get(db, LOCAL, key) is not None:
            return 0
        put(db, LOCAL, key, data)
        return len(data)


def local_get(vault, key):
    with vault.connect() as db:
        return get(db, LOCAL, key)


def assemble(plan, read, out):
    digest = hashlib.sha256()
    extra = hashlib.sha512()
    for i, key in enumerate(plan["blocks"]):
        data = read(i, key)
        require(
            data is not None and len(data) == length(plan, i) and sha(data) == key,
            "Missing or damaged block",
        )
        digest.update(data)
        extra.update(data)
        require(out.write(data) == len(data), "Short media write")
    require(digest.hexdigest() == plan["digest"], "Assembled media digest mismatch")
    return plan["digest"], extra.hexdigest(), plan["size"]


def export(vault, plan, destination):
    dest = Path(destination).absolute()
    with tempfile.NamedTemporaryFile(dir=dest.parent) as tmp:
        assemble(plan, lambda _, key: local_get(vault, key), tmp)
        tmp.flush()
        os.fsync(tmp.fileno())
        os.link(tmp.name, dest)
    syncdir(dest.parent)


def maps(db, identifier):
    row = db.execute(
        "SELECT spec,plan FROM sync_media WHERE id=?", (identifier,)
    ).fetchone()
    require(row, "Media ticket required")
    return json.loads(row["spec"]), json.loads(row["plan"]) if row["plan"] else None


def source_map(media):
    return {key: i for i, key in enumerate(media["source"]["blocks"])}


def missing(db, identifier, media, plan):
    seen = set(media["source"]["blocks"])
    need = []
    for index, key in enumerate(plan["blocks"]):
        if key in seen:
            continue
        seen.add(key)
        if get(db, identifier, key) is None:
            need.append(index)
    return need


class Upload:
    """Stream the final bytes straight to the existing edit journal's staging file."""

    def __init__(self, vault, identifier, digest):
        self.vault = vault
        self.identifier = identifier
        self.digest = digest

    def capture(self, root, key, out):
        with self.vault.connect() as db, oml.opened(root, key) as stream:
            media, plan = maps(db, self.identifier)
            require(plan and plan["digest"] == self.digest, "Wrong upload plan")
            offsets = source_map(media)

            def read(_, digest):
                if digest in offsets:
                    return read_part(stream, media["source"], offsets[digest])
                return get(db, self.identifier, digest)

            return assemble(plan, read, out)
