"""Coordinator, queue and authorization checks on temporary workspaces."""

import json
import tempfile
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from unittest.mock import patch

from fastapi.testclient import TestClient

import edits
import policy
import review
import sync_client as client
import sync_server as server
from rehearse_sync import KEY, SAMPLE, coordinator
from rehearse_sync import api as sync_api
from store import Vault, sha
from sync_access import LIMIT, Denied

A = b"first version"
B = b"another version"


class Sync(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.hub = Vault(self.root / "hub")
        self.local = Vault(self.root / "editor")
        saved = self.hub.publish(SAMPLE / "Project.ml")
        self.rev = saved["revision"]
        self.project = saved["project"]
        for person in ("alice", "bob"):
            review.change(self.hub, "person", person, True)
        self.api = sync_api(self, self.hub)
        self.a = self.issue("alice")

    def issue(self, name):
        path = self.root / f"{name}.ticket"
        server.issue(self.hub, self.rev, KEY, name, path)
        return client.ticket(path)

    def headers(self, info):
        return client.Client(info, 8766).headers

    def put(self, info, data, **extra):
        headers = {
            **self.headers(info),
            "Content-Type": "application/octet-stream",
            "X-Content-SHA256": sha(data),
            **extra,
        }
        return self.api.put("/v1/submission", headers=headers, content=data)

    def test_scope_and_private_ticket(self):
        self.assertEqual(self.api.get("/v1/source").status_code, 403)
        b = self.issue("bob")
        wrong = dict(self.a, id=b["id"])
        self.assertEqual(
            self.api.get("/v1/source", headers=self.headers(wrong)).status_code, 403
        )
        result = self.api.get("/v1/source", headers=self.headers(self.a))
        self.assertEqual(result.content, (SAMPLE / KEY).read_bytes())
        self.assertEqual(result.headers["cache-control"], "no-store")
        self.assertEqual(
            self.api.get(
                "/v1/source/data/Sequence.mp4", headers=self.headers(self.a)
            ).status_code,
            404,
        )
        with self.assertRaises(ValueError):
            server.issue(
                self.hub, self.rev, "data/Sequence.mp4", "alice", self.root / "invalid"
            )
        with self.assertRaises(FileExistsError):
            self.issue("alice")
        self.assertEqual(len(edits.status(self.hub)), 2)
        file = self.root / "alice.ticket"
        file.chmod(0o644)
        with self.assertRaisesRegex(ValueError, "private"):
            client.ticket(file)
        with self.hub.connect() as db:
            audit = "".join(row[0] for row in db.execute("SELECT detail FROM audit"))
            self.assertNotIn(self.a["secret"], audit)

    def test_competing_submitters_and_replays(self):
        b = self.issue("bob")
        jobs = [(self.a, A), (b, B)] * 4
        with ThreadPoolExecutor(8) as pool:
            responses = list(pool.map(lambda pair: self.put(*pair), jobs))
        self.assertTrue(all(r.status_code == 200 for r in responses))
        saved = [r.json() for r in responses]
        self.assertEqual({r["state"] for r in saved}, {"current", "conflict"})
        self.assertEqual(len({r["revision"] for r in saved}), 2)
        for row, (_, data) in zip(saved, jobs, strict=True):
            self.assertEqual(
                (self.hub.folder(row["revision"]) / KEY).read_bytes(), data
            )
            self.assertNotIn("head", row)
            self.assertNotIn("editor", row)
        self.assertEqual(len(self.hub.revisions()), 3)
        self.assertEqual(self.put(self.a, B).status_code, 409)
        self.assertEqual(self.put(self.a, A).json(), saved[0])

    def test_disconnected_queue_and_local_recovery(self):
        draft = self.root / "captions.srt"
        draft.write_bytes(A)
        with patch("httpx.Client", side_effect=AssertionError("network")):
            first = client.queue(self.local, self.a, draft)
            self.assertEqual(first, client.queue(self.local, self.a, draft))
            draft.write_bytes(B)
            with self.assertRaisesRegex(ValueError, "different"):
                client.queue(self.local, self.a, draft)
            server.revoke(self.hub, self.a["id"])
            path = self.root / "copy"
            client.export(Vault(self.local.root), self.a["id"], path)
            self.assertEqual(path.read_bytes(), A)
            with self.assertRaises(FileExistsError):
                client.export(self.local, self.a["id"], path)
        self.assertEqual(self.put(self.a, A).status_code, 403)
        self.assertIsNone(client.listing(self.local)[0]["receipt"])
        with self.local.connect() as db:
            db.execute("UPDATE sync_queue SET content=?", (B,))
        with self.assertRaisesRegex(ValueError, "damaged"):
            client.export(self.local, self.a["id"], self.root / "bad")

    def test_restrictions_and_account_revocation(self):
        rule = policy.add(
            self.hub, "original", project=self.project, folder="data", subject="alice"
        )
        self.assertEqual(
            self.api.get("/v1/source", headers=self.headers(self.a)).status_code, 403
        )
        self.assertEqual(self.put(self.a, A).status_code, 403)
        with self.assertRaises(Denied):
            server.issue(self.hub, self.rev, KEY, "alice", self.root / "blocked")
        policy.remove(self.hub, rule["id"])
        self.assertEqual(
            self.api.get("/v1/source", headers=self.headers(self.a)).status_code, 200
        )
        review.change(self.hub, "person", "alice", False)
        review.change(self.hub, "person", "alice", True)
        self.assertEqual(self.put(self.a, A).status_code, 403)
        self.assertEqual(len(self.hub.revisions()), 1)

    def test_permission_change_after_prepare(self):
        original = edits.prepare
        rules = []

        def restrict(*args):
            original(*args)
            rules.append(policy.add(self.hub, "view", subject="alice"))

        with patch("edits.prepare", restrict):
            self.assertEqual(self.put(self.a, A).status_code, 403)
        self.assertEqual(len(self.hub.revisions()), 1)
        self.assertEqual(edits.status(self.hub, self.a["id"])["state"], "ready")
        policy.remove(self.hub, rules[0]["id"])
        self.assertEqual(self.put(self.a, B).status_code, 409)
        self.assertEqual(self.put(self.a, A).json()["state"], "current")

    def test_no_promotion_after_expiry(self):
        with patch("edits.now", return_value=self.a["expires"]):
            self.assertEqual(self.put(self.a, A).status_code, 403)
        with self.assertRaisesRegex(ValueError, "channel"):
            edits.save(self.hub, self.a["id"], SAMPLE / KEY)
        with self.assertRaisesRegex(ValueError, "revoke"):
            edits.modify(self.hub, self.a["id"], "renew")

    def test_live_editor_lock_has_priority(self):
        self.assertFalse(edits.status(self.hub, self.a["id"])["holdsLock"])
        lock = edits.begin(self.hub, self.rev, KEY, "bob")
        saved = self.put(self.a, A).json()
        self.assertEqual(saved["state"], "conflict")
        self.assertTrue(edits.status(self.hub, lock["id"])["holdsLock"])
        self.assertEqual(
            edits.status(self.hub, self.a["id"])["fence"], "active file lock"
        )
        draft = self.root / "other"
        draft.write_bytes(B)
        self.assertEqual(edits.save(self.hub, lock["id"], draft)["state"], "current")

    def test_restoring_head_does_not_resurrect_authority(self):
        b = self.issue("bob")
        saved = self.put(b, B).json()
        self.hub.choose(self.rev, saved["revision"])
        self.assertEqual(self.put(self.a, A).json()["state"], "conflict")
        self.assertEqual(edits.status(self.hub, self.a["id"])["head"], self.rev)

    def test_backups_contain_no_tickets_or_queues(self):
        draft = self.root / "a"
        draft.write_bytes(A)
        client.queue(self.hub, self.a, draft)
        self.assertEqual(self.put(self.a, A).status_code, 200)
        self.hub.backup(self.root / "restored")
        clone = Vault(self.root / "restored")
        self.assertEqual(len(clone.revisions()), 2)
        self.assertEqual(client.listing(clone), [])
        self.assertEqual(len(edits.status(clone)), 1)
        with TestClient(server.app(clone)) as api:
            self.assertEqual(
                api.get("/v1/submission", headers=self.headers(self.a)).status_code, 403
            )
        server.revoke(self.hub, self.a["id"])
        self.assertEqual(
            self.api.get("/v1/source", headers=self.headers(self.a)).status_code, 403
        )
        self.assertEqual(len(self.hub.revisions()), 2)

    def test_size_digest_and_media_type(self):
        self.assertEqual(
            self.put(self.a, A, **{"X-Content-SHA256": sha(B)}).status_code, 400
        )
        self.assertEqual(
            self.put(self.a, A, **{"Content-Type": "text/plain"}).status_code, 415
        )
        self.assertEqual(
            self.put(self.a, A, **{"Content-Length": str(LIMIT + 1)}).status_code, 413
        )
        self.assertEqual(self.put(self.a, b"").status_code, 413)
        self.assertEqual(self.put(self.a, (SAMPLE / KEY).read_bytes()).status_code, 409)
        self.assertEqual(len(self.hub.revisions()), 1)
        self.assertEqual(self.put(self.a, A).status_code, 200)

    def test_lost_acknowledgement_and_coordinator_restart(self):
        draft = self.root / "queued.srt"
        draft.write_bytes(A)
        client.queue(self.local, self.a, draft)
        with coordinator(self.hub.root) as port:
            sender = client.Client(self.a, port)
            original = sender.request

            def discard(endpoint, content=None):
                result = original(endpoint, content)
                if content is not None:
                    raise ValueError("Lost response")
                return result

            with (
                patch.object(sender, "request", discard),
                self.assertRaisesRegex(ValueError, "Lost"),
            ):
                sender.push(self.local)
        self.assertEqual(len(self.hub.revisions()), 2)
        self.assertIsNone(client.listing(self.local)[0]["receipt"])
        with coordinator(self.hub.root) as port:
            retry = client.Client(self.a, port)
            with patch.object(retry, "request", wraps=retry.request) as requests:
                receipt = retry.push(Vault(self.local.root))
                requests.assert_called_once_with("submission", None)
        self.assertEqual(client.listing(self.local)[0]["receipt"], receipt)
        self.assertEqual(len(self.hub.revisions()), 2)

    def test_wrong_receipt_does_not_clear_draft(self):
        draft = self.root / "draft"
        draft.write_bytes(A)
        client.queue(self.local, self.a, draft)
        remote = client.Client(self.a, 8766)
        other = self.put(self.a, B).json()
        with (
            patch.object(remote, "request", return_value=json.dumps(other).encode()),
            self.assertRaisesRegex(ValueError, "Receipt"),
        ):
            remote.push(self.local)
        self.assertIsNone(client.listing(self.local)[0]["receipt"])
        self.assertEqual(client.queued(self.local, self.a["id"])["content"], A)
