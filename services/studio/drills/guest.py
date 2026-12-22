"""PID 1 in a throwaway QEMU guest. The host cuts power at explicit serial markers."""

import errno
import json
import os
import shutil
import socket
import time
from pathlib import Path

import edits
import sync_blocks
import sync_client
import sync_server
import sync_transport
import uvicorn
from store import Vault, require, sha

DATA = Path("/data")
HOST = "10.77.0.1"
PORT = 8766


def report(event, **stats):
    print("DRILL " + json.dumps({"event": event, **stats}), flush=True)


def pause(event, **stats):
    report(event, **stats)
    while True:
        time.sleep(120)


def check_db(vault):
    with vault.connect() as db:
        require(
            db.execute("PRAGMA integrity_check").fetchone()[0] == "ok",
            "SQLite integrity failed",
        )
        require(
            not db.execute("PRAGMA foreign_key_check").fetchone(), "Invalid reference"
        )


def force_full_disk(vault):
    # Hold back all but 1 MiB on the small, dedicated guest disk during assembly.
    prepare = edits.prepare

    def pressure(*args):
        edits.prepare = prepare
        held = DATA / "pressure"
        available = shutil.disk_usage(DATA).free
        require(2**20 < available <= 64 * 2**20, "Unexpected test disk")
        try:
            with held.open("xb") as f:
                os.posix_fallocate(f.fileno(), 0, available - 2**20)
                os.fsync(f.fileno())
            try:
                prepare(*args)
            except OSError as exc:
                require(exc.errno == errno.ENOSPC, "Unexpected storage error")
                require(len(vault.revisions()) == 1, "Partial publication")
                report("disk-full", errno=exc.errno, revisions=1)
                raise
            raise RuntimeError("Disk full event missed")
        finally:
            held.unlink()

    edits.prepare = pressure


def coordinator(vault, phase):
    with vault.connect() as db:
        job = db.execute("SELECT * FROM edits").fetchone()
        count = db.execute("SELECT count(*) FROM sync_blocks").fetchone()[0]
    state = job["state"]
    require(
        state == ["open", "open", "ready", "current", "current"][phase],
        "Unexpected journal",
    )
    require(count == int(0 < phase < 4), "Lost or duplicated staged block")
    revisions = vault.revisions()
    require(len(revisions) == (2 if phase >= 3 else 1), "Wrong revision count")
    head = next(r["rev"] for r in revisions if r["current"])
    require(head == (job["revision"] if phase >= 3 else job["base"]), "Wrong head")
    report(
        "restart",
        phase=phase,
        state=state,
        revisions=len(revisions),
        stagedBlocks=count,
    )
    if phase == 0:
        force_full_disk(vault)
        audit = edits.audit

        def stop_before_commit(db, actor, action, details):
            audit(db, actor, action, details)
            if action == "edit-ready":
                pause("cut", at="before-journal-commit")

        edits.audit = stop_before_commit
    elif phase == 1:
        # The package rename and directory fsyncs have succeeded.
        def after_rename(*args):
            pause("cut", at="after-package-rename")

        edits.finish = after_rename
    elif phase == 2:

        def lost_response(*args):
            pause("cut", at="after-commit-before-reply")

        edits.status = lost_response
    else:
        pruned = sync_server.prune(vault)["removedBlocks"]
        require(
            pruned == int(phase == 3) and not list((vault.root / "staging").iterdir()),
            "Stale staging",
        )
        require(len(list((vault.root / "packages").iterdir())) == 2, "Extra package")
        for item in revisions:
            require(vault.check(item["rev"])["verified"] == 2, "Bad package")
        check_db(vault)
        report("verified", packages=2, pruned=pruned, digest=job["digest"])
    uvicorn.run(
        sync_server.app(vault),
        host=HOST,
        **sync_transport.server_options(HOST, DATA / "tls"),
        port=PORT,
        access_log=False,
        proxy_headers=False,
        log_level="error",
        loop="asyncio",
        http="h11",
    )


def editor(vault, phase):
    info = sync_client.ticket(DATA / "ticket")
    client = sync_client.Client(info, PORT, host=HOST, tls_dir=DATA / "tls")
    require(client.url.startswith("https://"), "Unexpected plaintext")
    for _ in range(180):
        try:
            with socket.create_connection((HOST, PORT), timeout=1):
                break
        except OSError:
            time.sleep(0.3)
    else:
        raise RuntimeError("No coordinator")
    if phase == 0:
        working = DATA / "working.wav"
        result = client.fetch(working, vault)
        with working.open("r+b") as stream:
            stream.seek(1024)
            stream.write(bytes(192000))
        queued = sync_client.queue(vault, info, working)
        working.unlink()
        try:
            client.push(vault)
        except ValueError as exc:
            require("507" in str(exc), "Expected storage refusal")
        else:
            raise RuntimeError("Unexpected acknowledgement")
        require(
            client.status()["state"] == "open"
            and client.uploaded_bytes == sync_blocks.BLOCK,
            "Wrong response",
        )
        report(
            "refused",
            http=507,
            transport="mutual TLS",
            downloaded=result["downloadedBytes"],
            uploaded=client.uploaded_bytes,
            digest=queued["digest"],
        )
    current = sync_client.queued(vault, info["id"])
    require(
        (current["receipt"] is not None) == (phase == 4), "Wrong local receipt state"
    )

    original = client.request

    def retry(endpoint, content=None):
        if endpoint.startswith("blocks/"):
            raise RuntimeError("Unexpected block retransmission")
        return original(endpoint, content)

    client.request = retry
    if phase == 4:
        path = Path("/recovered")
        sync_client.export(vault, info["id"], path)
        require(sha(path.read_bytes()) == current["digest"], "Local draft lost")
    receipt = client.push(vault)
    require(
        phase >= 3 and receipt["state"] == "current" and client.uploaded_bytes == 0,
        "Unexpected commit",
    )
    if phase == 3:
        pause("cut", at="after-client-receipt")
    require(receipt == json.loads(current["receipt"]), "Lost acknowledged save")
    require(
        receipt == client.push(vault) and client.uploaded_bytes == 0, "Unstable receipt"
    )
    check_db(vault)
    os.sync()
    pause(
        "complete",
        uploadedOnRetries=0,
        digest=receipt["digest"],
        offlineExport=True,
        receiptSurvived=True,
    )


if __name__ == "__main__":
    require(
        os.getpid() == 1
        and os.path.ismount(DATA)
        and "/dev/vda /data ext4 " in Path("/proc/mounts").read_text(),
        "Requires the disposable guest",
    )
    workspace = Vault(DATA / "vault")
    check_db(workspace)
    role = coordinator if os.environ["node"] == "1" else editor
    role(workspace, int(os.environ["phase"]))
