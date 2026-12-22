"""Media scope, durability and recovery tests with disposable Linux vaults."""

import errno
import json
import sqlite3
import tempfile
import unittest
from contextlib import contextmanager
from pathlib import Path
from unittest.mock import patch

import edits
import policy
import review
import sync_blocks as blocks
import sync_client as client
import sync_server as server
from fastapi.testclient import TestClient
from rehearse_media import run
from rehearse_sync import KEY, SAMPLE
from store import Vault, sha, storage_full

MOVIE = "data/Sequence.mp4"
DATA = b"version two"


def plan(data):
    return {"size": len(data), "digest": sha(data), "blocks": [sha(data)]}


@contextmanager
def limited_database(vault):
    connect = vault.connect

    @contextmanager
    def capped():
        with connect() as db:
            pages = db.execute("PRAGMA page_count").fetchone()[0]
            db.execute(f"PRAGMA max_page_count={pages}")
            yield db

    with patch.object(vault, "connect", capped):
        yield


class MediaSync(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.hub = Vault(self.root / "hub")
        self.local = Vault(self.root / "local")
        self.base = self.hub.publish(SAMPLE / "Project.ml")["revision"]
        review.change(self.hub, "person", "editor", True)
        self.api = self.enterContext(TestClient(server.app(self.hub)))
        self.ticket = self.issue("movie")
        self.draft = self.root / "working"
        self.draft.write_bytes(DATA)

    def issue(self, name, path=MOVIE, limit=100):
        file = self.root / name
        server.issue(self.hub, self.base, path, "editor", file, media_limit=limit)
        return client.ticket(file)

    def request(self, path, payload=None, *, ticket=None, code=200):
        headers = client.Client(ticket or self.ticket, 8766).headers
        if isinstance(payload, dict):
            payload = json.dumps(payload).encode()
        if payload is not None:
            headers.update(
                {
                    "X-Content-SHA256": sha(payload),
                    "Content-Type": "application/octet-stream",
                }
            )
        response = self.api.request(
            "GET" if payload is None else "PUT",
            "/v1/" + path,
            content=payload,
            headers=headers,
        )
        self.assertEqual(response.status_code, code, response.content[:200])
        return response

    def stage(self, ticket, data=DATA):
        self.assertEqual(
            self.request("plan", plan(data), ticket=ticket).json(), {"missing": [0]}
        )
        self.request("blocks/0", data, ticket=ticket)

    def test_sqlite_limit_during_local_queue(self):
        data = b"q" * 1024**2
        self.draft.write_bytes(data)
        ticket = self.issue("quota", limit=len(data))
        with limited_database(self.local), self.assertRaises(sqlite3.Error) as caught:
            client.queue(self.local, ticket, self.draft)
        self.assertTrue(storage_full(caught.exception))
        self.assertEqual(client.listing(self.local), [])
        self.assertIsNone(blocks.local_get(self.local, sha(data)))
        self.assertEqual(
            client.queue(self.local, ticket, self.draft)["newBytes"], len(data)
        )

    def test_database_full_on_upload(self):
        data = b"u" * 1024**2
        ticket = self.issue("quota", limit=len(data))
        self.request("plan", plan(data), ticket=ticket)
        with limited_database(self.hub):
            self.request("blocks/0", data, ticket=ticket, code=507)
        self.assertEqual(
            self.request("plan", plan(data), ticket=ticket).json()["missing"], [0]
        )
        self.assertEqual(len(self.hub.revisions()), 1)
        self.request("blocks/0", data, ticket=ticket)
        self.assertEqual(
            self.request("complete", sha(data).encode(), ticket=ticket).json()["state"],
            "current",
        )

    def test_disk_full_during_registration_and_cleanup(self):
        self.stage(self.ticket)
        digest = sha(DATA).encode()
        with patch("store.audit", side_effect=OSError(errno.ENOSPC, "disk full")):
            self.request("complete", digest, code=507)
        self.assertEqual(len(self.hub.revisions()), 1)
        self.assertEqual(self.request("submission").json()["state"], "ready")
        with patch("sync_server.prune", side_effect=OSError(errno.EDQUOT, "quota")):
            receipt = self.request("complete", digest).json()
        self.assertEqual(receipt["state"], "current")
        self.assertEqual(receipt, self.request("submission").json())
        self.assertEqual(len(self.hub.revisions()), 2)
        self.assertEqual(server.prune(self.hub)["removedBlocks"], 1)

    def test_partial_private_output_never_installed(self):
        dest = self.root / "downloaded"
        with (
            patch("sync_server.os.fsync", side_effect=OSError(errno.ENOSPC, "full")),
            self.assertRaises(OSError),
        ):
            server.private_file(dest, DATA)
        self.assertFalse(dest.exists())
        server.private_file(dest, DATA)
        with self.assertRaises(FileExistsError):
            server.private_file(dest, b"no overwrite")
        self.assertEqual(dest.read_bytes(), DATA)

    def test_scope_and_modes(self):
        with self.assertRaises(ValueError):
            self.issue("wrong", limit=None)
        for limit in (0, False, blocks.MAX_BYTES + 1):
            with self.assertRaises(ValueError):
                self.issue("bad", limit=limit)
        legacy = self.issue("legacy", KEY, None)
        self.request("source", code=403)
        self.request("submission", DATA, code=403)
        self.request("blocks/0", ticket=legacy, code=403)
        self.request("plan", plan(DATA), ticket=legacy, code=403)
        self.request("blocks/-1", code=409)
        self.request("blocks/1", code=409)
        self.assertEqual(
            self.request("blocks/0").content, (SAMPLE / MOVIE).read_bytes()
        )
        (self.hub.folder(self.base) / MOVIE).write_bytes(b"bad")
        self.request("blocks/0", code=409)
        self.stage(self.ticket)
        self.request("complete", sha(DATA).encode(), code=409)
        self.assertEqual(len(self.hub.revisions()), 1)

    def test_invalid_plan_rebinding_and_wrong_bytes(self):
        for invalid in (
            dict(plan(DATA), size=True),
            dict(plan(DATA), path="other"),
            dict(plan(DATA), blocks=[]),
            plan(b"x" * 101),
            dict(plan(DATA), digest="bad"),
        ):
            self.request("plan", invalid, code=409)
        self.request("blocks/0", DATA, code=409)
        self.request("plan", plan(DATA))
        self.request("plan", plan(b"third"), code=409)
        self.request("blocks/0", b"x" * len(DATA), code=409)
        self.request("blocks/0", b"x", code=409)
        self.request("complete", sha(DATA).encode(), code=409)
        self.request("blocks/0", DATA)
        self.request("complete", sha(b"another").encode(), code=409)
        self.assertEqual(len(self.hub.revisions()), 1)

    def test_full_digest_required(self):
        wrong = sha(b"wrong")
        self.request("plan", dict(plan(DATA), digest=wrong))
        self.request("blocks/0", DATA)
        self.request("complete", wrong.encode(), code=409)
        self.assertEqual(len(self.hub.revisions()), 1)

    def test_corrupt_staging_repaired_and_ticket_isolation(self):
        other = self.issue("other")
        self.stage(self.ticket)
        self.stage(other)
        with self.hub.connect() as db:
            db.execute(
                "UPDATE sync_blocks SET content=? WHERE owner=?",
                (b"bad", self.ticket["id"]),
            )
        self.request("complete", sha(DATA).encode(), code=409)
        self.stage(self.ticket)
        self.assertEqual(
            self.request("plan", plan(DATA), ticket=other).json()["missing"], []
        )
        first = self.request("complete", sha(DATA).encode()).json()
        self.assertEqual(first["state"], "current")
        self.assertEqual(self.request("complete", sha(DATA).encode()).json(), first)
        second = self.request("complete", sha(DATA).encode(), ticket=other).json()
        self.assertEqual(second["state"], "conflict")
        self.assertEqual(len(self.hub.revisions()), 3)

    def test_revoke_expire_and_offline_recovery(self):
        self.stage(self.ticket)
        client.queue(self.hub, self.ticket, self.draft)
        server.revoke(self.hub, self.ticket["id"])
        self.request("complete", sha(DATA).encode(), code=403)
        second = self.issue("another")
        self.stage(second)
        self.assertEqual(server.prune(self.hub)["removedBlocks"], 0)
        with patch("edits.now", return_value=second["expires"]):
            self.request("complete", sha(DATA).encode(), ticket=second, code=403)
            self.assertEqual(server.prune(self.hub)["removedBlocks"], 1)
        recovered = self.root / "recovered"
        client.export(self.hub, self.ticket["id"], recovered)
        self.assertEqual(recovered.read_bytes(), DATA)
        with self.assertRaises(FileExistsError):
            client.export(self.hub, self.ticket["id"], recovered)
        self.assertEqual(len(self.hub.revisions()), 1)

    def test_restriction_after_prepare_and_local_lock(self):
        sidecar = self.issue("caption", KEY)
        edits.begin(self.hub, self.base, KEY, "editor")
        self.stage(sidecar)
        original = edits.prepare
        rules = []

        def deny(*args):
            original(*args)
            rules.append(policy.add(self.hub, "original", subject="editor"))

        with patch("edits.prepare", deny):
            self.request("complete", sha(DATA).encode(), ticket=sidecar, code=403)
        self.assertEqual(len(self.hub.revisions()), 1)
        policy.remove(self.hub, rules[0]["id"])
        receipt = self.request("complete", sha(DATA).encode(), ticket=sidecar).json()
        self.assertEqual(receipt["state"], "conflict")
        self.assertEqual(
            edits.status(self.hub, sidecar["id"])["fence"], "active file lock"
        )

    def test_shared_cache_damage_recovery_and_immutable_queue(self):
        other = self.issue("other")
        self.assertEqual(
            client.queue(self.local, self.ticket, self.draft)["newBytes"], len(DATA)
        )
        self.assertEqual(client.queue(self.local, other, self.draft)["newBytes"], 0)
        self.draft.write_bytes(b"changed")
        with self.assertRaises(ValueError):
            client.queue(self.local, self.ticket, self.draft)
        self.draft.write_bytes(b"x" * 101)
        with self.assertRaises(ValueError):
            client.queue(self.local, self.ticket, self.draft)
        with self.local.connect() as db:
            self.assertEqual(
                db.execute("SELECT count(*) FROM sync_blocks").fetchone()[0], 1
            )
            db.execute("UPDATE sync_blocks SET content=?", (b"bad",))
        dest = self.root / "draft"
        with self.assertRaisesRegex(ValueError, "damaged"):
            client.export(self.local, other["id"], dest)
        self.assertFalse(dest.exists())
        self.draft.write_bytes(DATA)
        client.queue(self.local, self.ticket, self.draft)
        client.export(self.local, other["id"], dest)
        self.assertEqual(dest.read_bytes(), DATA)

    def test_trim_protects_queued_drafts_and_remote_staging(self):
        self.stage(self.ticket)
        client.queue(self.hub, self.ticket, self.draft)
        blocks.local_put(self.hub, sha(b"unneeded"), b"unneeded")
        self.assertEqual(client.trim_cache(self.hub), {"removedBlocks": 1})
        self.assertEqual(client.trim_cache(self.hub), {"removedBlocks": 0})
        recovered = self.root / "recovered"
        client.export(self.hub, self.ticket["id"], recovered)
        self.assertEqual(recovered.read_bytes(), DATA)
        self.assertEqual(
            self.request("complete", sha(DATA).encode()).json()["state"], "current"
        )

    def test_reordered_source_and_repeated_block(self):
        with patch.object(blocks, "BLOCK", 4):
            ticket = self.issue("tiny", KEY)
            original = (SAMPLE / KEY).read_bytes()
            changed = original[4:8] + b"abcd" + original[:4] + b"abcd"
            candidate = {
                "size": 16,
                "blocks": [sha(changed[i : i + 4]) for i in range(0, 16, 4)],
                "digest": sha(changed),
            }
            self.assertEqual(
                self.request("plan", candidate, ticket=ticket).json()["missing"], [1]
            )
            self.request("blocks/1", b"abcd", ticket=ticket)
            receipt = self.request(
                "complete", sha(changed).encode(), ticket=ticket
            ).json()
            self.assertEqual(
                (self.hub.folder(receipt["revision"]) / KEY).read_bytes(), changed
            )

    def test_restarts_and_standalone_readers(self):
        tmp = self.root / "trial"
        tmp.mkdir()
        report = run(tmp)
        self.assertEqual(report["pushBytes"], [blocks.BLOCK, blocks.BLOCK, 0])
        self.assertEqual(report["independentlyVerifiedRevisions"], 2)
