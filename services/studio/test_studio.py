"""End-to-end pilot tests, isolated workspace and synthetic media only."""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
from uuid import uuid4

import media
import review
import review_fixture
from store import HERE, Vault

BIN = Path(
    os.environ.get("KEHPT_BIN", HERE.parents[1] / "target/debug/kehpt")
).resolve()


def sample(folder):
    subprocess.run(
        [
            "ffmpeg",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=black:size=320x192:d=1:r=25",
            "-f",
            "lavfi",
            "-i",
            "color=white:size=320x192:d=1:r=25",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=512:duration=2",
            "-filter_complex",
            "[0:v][1:v]concat=n=2:v=1:a=0[v]",
            "-map",
            "[v]",
            "-map",
            "2:a",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            str(folder / "private.mov"),
        ],
        check=True,
    )
    (folder / "notes.txt").write_text("Operator only")
    (folder / "job.json").write_text(
        json.dumps(
            {
                "purpose": "archive",
                "files": [
                    {
                        "path": "private.mov",
                        "role": "original",
                        "requires": ["notes.txt"],
                    },
                    {"path": "notes.txt", "role": "document"},
                ],
            }
        )
    )


class Studio(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.v = Vault(self.root / "private")
        sample(self.root)
        self.rev = self.publish("one")["revision"]
        self.fid = next(r["fid"] for r in media.search(self.v, self.rev, "private.mov"))
        self.api = review_fixture.application(self, self.v)

    def package(self, name, parent=None):
        args = [BIN, "oml", "export", "job.json", name]
        if parent:
            args += ["--parent", parent + "/Project.ml"]
        subprocess.run(args, cwd=self.root, check=True, capture_output=True)
        return self.root / name / "Project.ml"

    def publish(self, name, parent=None):
        return self.v.publish(self.package(name, parent))

    def client(self, role, **options):
        invitation = review.invite(self.v, self.rev, [self.fid], role, **options)
        client = review_fixture.client(self.api, headers={"x-kehpt": "1"})
        self.addCleanup(client.close)
        req = {
            "token": invitation["fragment"][1:],
            "password": options.get("password", ""),
        }
        if options.get("password"):
            self.assertEqual(
                client.post("/session", json=dict(req, password="wrong")).status_code,
                403,
            )
        self.assertEqual(client.post("/session", json=req).status_code, 200)
        return client, invitation

    def test_branching_and_recovery(self):
        self.assertEqual(self.v.check(self.rev)["verified"], 2)
        (self.root / "notes.txt").write_text("A")
        a = self.publish("two", "one")
        (self.root / "notes.txt").write_text("B")
        b = self.publish("three", "one")
        self.assertEqual(b["state"], "conflict")
        delta = self.v.compare(a["revision"], b["revision"])
        self.assertEqual(
            [e["change"] for e in delta["changes"]], ["replacement", "record"]
        )
        self.assertEqual(
            [i["rev"] for i in self.v.revisions() if i["current"]], [a["revision"]]
        )
        for r, text in [(a, "A"), (b, "B")]:
            path = self.root / text
            self.v.checkout(r["revision"], path)
            self.assertEqual((path / "data/notes.txt").read_text(), text)
            self.assertEqual(
                self.v.publish(path / "Project.ml")["state"], "already stored"
            )
        self.assertEqual(len(self.v.revisions()), 3)
        with self.assertRaises(ValueError):
            self.v.choose(b["revision"], self.rev)
        self.v.choose(b["revision"], a["revision"])
        restored = self.root / "backup"
        later = max(r["created"] for r in self.v.revisions()) + 86400
        with patch("store.time.time", return_value=later):
            self.assertEqual(self.v.backup(restored)["verifiedRevisions"], 3)
        self.assertEqual(Vault(restored).revisions(), self.v.revisions())
        fresh = Vault(self.root / "other")
        chosen = self.root / "A/Project.ml"
        with self.assertRaises(ValueError):
            fresh.publish(chosen, 0)
        self.assertFalse(fresh.revisions())
        mount = self.root / "mount"
        mount.mkdir()
        self.assertIn("--read-only", self.v.mount(self.rev, mount, 1024))
        with self.assertRaisesRegex(ValueError, "digest|MISMATCH"):
            (self.v.folder(self.rev) / "data/notes.txt").write_text("broken")
            self.v.check(self.rev)

    def test_interrupted_publish(self):
        v = Vault(self.root / "second")
        src = self.root / "one/Project.ml"
        with (
            patch("store.audit", side_effect=OSError("crash before commit")),
            self.assertRaises(OSError),
        ):
            v.publish(src)
        self.assertEqual(v.revisions(), [])
        self.assertEqual(v.publish(src)["revision"], self.rev)
        self.assertEqual(v.check(self.rev)["verified"], 2)

    def test_remote(self):
        config = self.root / "rclone.conf"
        config.write_text("[fixture]\ntype = alias\nremote = " + str(self.root) + "\n")
        v = Vault(self.root / "remote-vault")
        with patch.dict(os.environ, {"RCLONE_CONFIG": str(config)}):
            self.assertEqual(v.pull("fixture", "one", 0, True)["state"], "estimate")
            with self.assertRaises(ValueError):
                v.pull("fixture", "one", 5)
            from store import sha

            manifest = self.root / "one/Project.ml"
            chunks = v.root / "staging" / ("pull-" + sha(manifest.read_bytes()))
            chunks.mkdir()
            file = (self.root / "private.mov").read_bytes()
            (chunks / sha(file)).write_bytes(file[:100])
            (self.root / "empty").mkdir()
            self.assertIn(
                "fixture:one",
                v.mount_remote("fixture", "one", self.root / "empty", 4096),
            )
            self.assertEqual(v.pull("fixture", "one", 1000000)["revision"], self.rev)
            self.assertEqual(v.check(self.rev)["verified"], 2)

    def test_index_and_view(self):
        self.assertEqual(media.index(self.v, self.rev)["indexed"], 1)
        media.index(self.v, self.rev)
        hits = media.similar(self.v, self.rev, self.root / "private.mov", at=1.2)
        self.assertEqual(hits[0]["start_ms"], 1000)
        self.assertEqual(hits[0]["squared_rgb_distance"], 0)
        shots = media.search(self.v, self.rev, "Shot")
        self.assertEqual([s["start_ms"] for s in shots], [0, 1000])
        tags = self.root / "tags.json"
        tags.write_text(
            json.dumps(
                {
                    "custom": {"rating": 4},
                    "segments": [
                        {"start": 0.5, "end": 1.2, "text": "Light breaks through"}
                    ],
                }
            )
        )
        media.annotate(self.v, self.rev, self.fid, tags)
        media.search(
            self.v,
            self.rev,
            "breaks",
            save="client",
            fields=["start_ms", "custom.rating"],
        )
        self.assertEqual(
            media.search(
                self.v, self.rev, view="client", output=self.root / "hits.csv"
            ),
            [{"start_ms": 500, "custom.rating": 4}],
        )

    def test_scoped_review(self):
        media.index(self.v, self.rev)
        staff, _ = self.client("staff")
        viewer, link = self.client("viewer", password="secret-not-real")
        approver, _ = self.client("approver", original=True)
        response = viewer.get("/collection")
        self.assertNotIn("private.mov", response.text)
        self.assertEqual(viewer.get("/media/unknown/video").status_code, 403)
        base = "/media/" + self.fid + "/"
        self.assertEqual(viewer.get(base + "original").status_code, 403)
        self.assertEqual(viewer.get(base + "download").status_code, 403)
        self.assertEqual(
            approver.get(base + "original").content,
            (self.root / "private.mov").read_bytes(),
        )
        clip = viewer.get(base + "video", headers={"Range": "bytes=10-99"})
        self.assertEqual((clip.status_code, len(clip.content)), (206, 90))
        self.assertEqual(viewer.get(base + "wave").status_code, 200)
        target = "/notes/" + self.fid
        note = {
            "id": uuid4().hex,
            "kind": "comment",
            "body": "internal",
            "start_ms": 100,
            "end_ms": 300,
            "internal": True,
            "region": [0, 0, 0.3, 0.4],
        }
        self.assertEqual(staff.post(target, json=note).status_code, 200)
        self.assertEqual(viewer.get(target).json(), [])
        decision = dict(
            note, id=uuid4().hex, internal=False, kind="approve", body="approved"
        )
        self.assertEqual(viewer.post(target, json=decision).status_code, 403)
        self.assertEqual(
            approver.post(target, json=dict(decision, parent=note["id"])).status_code,
            403,
        )
        for _ in range(2):
            self.assertEqual(approver.post(target, json=decision).status_code, 200)
        self.assertEqual(len(viewer.get(target).json()), 1)
        review.change(self.v, "grant", link["id"], False)
        self.assertEqual(viewer.get(base + "video").status_code, 403)
        self.assertEqual(
            review.export(self.v, self.rev, self.root / "comments.json")["events"], 1
        )
        with self.v.connect() as db:
            self.assertEqual(db.execute("SELECT count(*) FROM outbox").fetchone()[0], 1)
        delivery = self.root / "delivery"
        receipt = review.handover(self.v, self.rev, delivery)
        self.assertEqual(receipt["events"], 1)
        events = json.loads((delivery / "Feedback.json").read_text())["events"]
        self.assertEqual(events[0]["body"], "approved")
        self.assertEqual(events[0]["rev"], self.rev)
        self.assertEqual(events[0]["fid"], self.fid)
        import sys

        kit = HERE.parents[1] / "standards/open-media-list"
        out = subprocess.run(
            [
                sys.executable,
                "-B",
                "-S",
                str(kit / "tools/oml.py"),
                "verify",
                "Package/Project.ml",
            ],
            cwd=delivery,
            env={"PATH": ""},
            capture_output=True,
            check=True,
        )
        self.assertEqual(len(json.loads(out.stdout)["verified"]), 2)
        with patch("httpx.post") as post:
            self.assertEqual(
                review.deliver(self.v, "https://example.org/receiver", "x" * 32)[
                    "delivered"
                ],
                1,
            )
            self.assertEqual(
                review.deliver(self.v, "https://example.org/receiver", "x" * 32)[
                    "delivered"
                ],
                0,
            )
            self.assertEqual(post.call_count, 1)
            self.assertNotIn(b"internal", post.call_args.kwargs["content"])
        new = self.publish("two", "one")
        self.assertEqual(
            review.export(self.v, new["revision"], self.root / "new.json")["events"], 0
        )

    def test_offboarding(self):
        media.index(self.v, self.rev)
        review.change(self.v, "person", "operator", True)
        client, _ = self.client("reviewer", subject="operator")
        self.assertEqual(client.get("/collection").status_code, 200)
        review.change(self.v, "person", "operator", False)
        self.assertEqual(client.get("/collection").status_code, 403)


if __name__ == "__main__":
    unittest.main()
