"""Exercise byte reuse across coordinator restarts with a generated PCM recording."""

import argparse
import hashlib
import json
import math
import struct
import subprocess
import sys
import tempfile
import wave
from functools import partial
from pathlib import Path
from unittest.mock import patch

import review
import sync_client
from rehearse_sync import cli as sync_cli
from rehearse_sync import coordinator
from store import HERE, Vault, oml, require
from sync_blocks import BLOCK

KEY = "data/Take.wav"
cli = partial(sync_cli, timeout=600)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def sample(root, count):
    directory = root / "sample"
    directory.mkdir()
    (directory / "data").mkdir()
    path = directory / KEY
    # Quiet stereo tones, changing pitch at each 4 MiB of PCM samples.
    with wave.open(str(path), "wb") as writer:
        writer.setparams((2, 2, 48000, 0, "NONE", "not compressed"))
        for i in range(count):
            tone = b"".join(
                struct.pack("<hh", v, v)
                for v in (
                    round(600 * math.sin(2 * math.pi * (i + 4) * n / 1024))
                    for n in range(1024)
                )
            )
            writer.writeframesraw(tone * (BLOCK // len(tone)))
    notes = directory / "data/Cues.srt"
    notes.write_bytes(
        b"1\n00:00:21,850 --> 00:00:22,850\nCheck first mute.\n\n2\n00:01:27,387 --> 00:01:28,387\nCheck second mute.\n"
    )
    records = [
        {
            "kind": "project",
            "id": oml.fresh(),
            "revision": oml.fresh(),
            "name": "Audio sync trial",
            "description": "Synthetic stereo tones and edit cues",
            "license": "No rights granted by this list.",
            "published": oml.now(),
            "recovery": "Verify the enclosed audio and cues.",
        }
    ]
    cue = oml.fresh()
    for file, fid, role, mime in [
        (notes, cue, "sidecar", "application/x-subrip"),
        (path, oml.fresh(), "original", "audio/wav"),
    ]:
        asset = oml.fresh()
        key = file.relative_to(directory).as_posix()
        record = {
            "kind": "file",
            "id": fid,
            "asset": asset,
            "name": file.name,
            "path": key,
            "mime": mime,
            "role": role,
            "sha256": digest(file),
            "size": str(file.stat().st_size),
        }
        if role == "original":
            record["requires"] = [cue]
        records.extend(
            [
                {"kind": "asset", "id": asset, "name": file.name},
                record,
                {
                    "kind": "copy",
                    "id": oml.fresh(),
                    "file": fid,
                    "store": "package",
                    "key": key,
                },
            ]
        )
    manifest = directory / "Project.ml"
    manifest.write_bytes(oml.encode(records))
    return manifest


def interrupted(client, action, count):
    """Disconnect immediately after an acknowledged upload or before the next download."""
    request = client.request
    total = 0

    def until(endpoint, content=None):
        nonlocal total
        if not endpoint.startswith("blocks/"):
            return request(endpoint, content)
        if content is None and total == count * BLOCK:
            raise ConnectionAbortedError()
        reply = request(endpoint, content)
        total += len(reply if content is None else content)
        if content is not None and total == count * BLOCK:
            raise ConnectionAbortedError()
        return reply

    with patch.object(client, "request", until):
        try:
            action()
        except ConnectionAbortedError:
            require(total == count * BLOCK, "Wrong interruption point")
            return total
    raise ValueError("No interruption")


def run(root, count=6):
    require(6 <= count <= 256, "Use 6 to 256 blocks")
    hub = Vault(root / "hub")
    local = Vault(root / "editor")
    file = sample(root, count)
    original = digest(file.parent / KEY)
    size = (file.parent / KEY).stat().st_size
    base = hub.publish(file)["revision"]
    review.change(hub, "person", "editor", True)
    ticket = root / "ticket.json"
    cli(
        hub.root,
        "issue",
        base,
        KEY,
        ticket,
        "--editor",
        "editor",
        "--media-limit",
        size,
    )
    info = sync_client.ticket(ticket)
    work = root / "work.wav"
    with coordinator(hub.root) as port:
        c = sync_client.Client(info, port)
        initial = interrupted(c, lambda: c.fetch(work, local), 2)
    require(not work.exists(), "Exposed partial file")
    with coordinator(hub.root) as port:
        resumed = cli(local.root, "fetch", ticket, work, "--port", port)[
            "downloadedBytes"
        ]
    require(initial + resumed == size and digest(work) == original, "Fetch mismatch")
    with work.open("r+b") as stream:
        for index in (1, 4):
            stream.seek(index * BLOCK + 1024)
            stream.write(bytes(48000 * 4))
    edited = digest(work)
    queued = cli(local.root, "queue", ticket, work)
    require(queued["newBytes"] == 2 * BLOCK, "Unexpected cache growth")
    work.unlink()
    cli(local.root, "export", info["id"], work)
    require(digest(work) == edited, "Offline export mismatch")
    with wave.open(str(work), "rb") as audio:
        require(audio.getnframes() == count * BLOCK // 4, "Incorrect frame count")
    with coordinator(hub.root) as port:
        c = sync_client.Client(info, port)
        sent = interrupted(c, lambda: c.push(local), 1)
    require(len(hub.revisions()) == 1, "Published a partial revision")
    with coordinator(hub.root) as port:
        result = cli(local.root, "push", ticket, "--port", port)
        replay = cli(local.root, "push", ticket, "--port", port)
    require(
        result["uploadedBytes"] == BLOCK and replay == dict(result, uploadedBytes=0),
        "Unexpected retry",
    )
    require(
        len(hub.revisions()) == 2 and result["state"] == "current", "Wrong revision set"
    )
    with hub.connect() as db:
        require(
            not db.execute("SELECT 1 FROM sync_blocks").fetchone(), "Leftover blocks"
        )
    for rev, name, expected in [
        (base, "original", original),
        (result["revision"], "edited", edited),
    ]:
        hub.checkout(rev, root / name)
        require(digest(root / name / KEY) == expected, "Checkout mismatch")
        args = [
            sys.executable,
            "-B",
            "-S",
            str(HERE.parents[1] / "standards/open-media-list/tools/oml.py"),
            "verify",
            str(root / name / "Project.ml"),
        ]
        if name == "edited":
            args.extend(["--parent", str(root / "original/Project.ml")])
        subprocess.run(args, check=True, stdout=subprocess.DEVNULL, env={"PATH": ""})
    return {
        "scope": "One Linux host, separate vaults and loopback coordinator processes. File payloads exclude control data, HTTP and SQLite overhead.",
        "format": "48 kHz stereo 16-bit PCM WAV",
        "fileBytes": size,
        "blockBytes": BLOCK,
        "mutedAudioBytes": 2 * 48000 * 4,
        "fetchBytes": [initial, resumed],
        "queueNewBytes": queued["newBytes"],
        "queueReusedBytes": queued["reusedBytes"],
        "pushBytes": [sent, result["uploadedBytes"], replay["uploadedBytes"]],
        "offlineExportVerified": True,
        "independentlyVerifiedRevisions": 2,
        "serverStagedBlocksAfterCommit": 0,
        "originalSha256": original,
        "editedSha256": edited,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--blocks", type=int, default=6, help="4 MiB PCM blocks, 6 to 256"
    )
    with tempfile.TemporaryDirectory() as tmp:
        print(json.dumps(run(Path(tmp), parser.parse_args().blocks), indent=2))
