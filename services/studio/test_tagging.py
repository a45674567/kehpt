"""Privacy and review lifecycle tests with a generated colour pattern, no personal data."""

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import catalogue
import media
import review
import review_fixture
import tagging
from store import HERE, Vault
from test_studio import BIN

EXAMPLES = HERE.parents[1] / "examples"
SAMPLE = EXAMPLES / "oml-review/Project.ml"
TAGS = EXAMPLES / "oml-source/metadata.json"


class VideoReview(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.v = Vault(self.root / "private")
        self.rev = self.v.publish(SAMPLE)["revision"]
        self.fid = media.search(self.v, self.rev, "Sequence.mp4")[0]["fid"]
        self.assertEqual(media.index(self.v, self.rev)["failed"], [])
        media.annotate(self.v, self.rev, self.fid, TAGS)
        self.alias = "performer-37"

    def cli(self, *args, ok=True):
        p = subprocess.run(
            [sys.executable, HERE / "studio.py", "--vault", self.v.root, *args],
            text=True,
            capture_output=True,
            check=False,
        )
        self.assertEqual(p.returncode == 0, ok, p.stderr + p.stdout)
        return json.loads(p.stdout) if ok else p.stderr

    def grant(self, alias=None):
        return tagging.grant(
            self.v, self.rev, self.fid, alias or self.alias, 1, confirmed=True
        )["consent"]

    def test_reviewed_tags_survive_reindex_and_saved_view_refresh(self):
        self.assertEqual(self.cli("tags", "suggest", self.rev, self.fid)["added"], 4)
        queue = self.cli("tags", "list", self.rev)
        found = {row["label"]: row["id"] for row in queue}
        self.assertEqual(len(found), 4)
        self.assertTrue(all(row["excerpt"] for row in queue))
        self.assertFalse(media.search(self.v, self.rev, "timing-check", save="timing"))
        self.cli("tags", "decide", found["timing-check"], "approve")
        self.cli("tags", "decide", found["audio-check"], "reject")
        self.cli("tags", "decide", found["audio-check"], "approve", ok=False)
        self.assertFalse(media.search(self.v, self.rev, "audio-check"))
        self.assertEqual(len(tagging.queue(self.v, self.rev, "rejected")), 1)
        media.index(self.v, self.rev)
        media.annotate(self.v, self.rev, self.fid, TAGS)
        self.assertEqual(tagging.suggest(self.v, self.rev, self.fid)["added"], 0)
        (hit,) = media.search(Vault(self.v.root), self.rev, view="timing")
        self.assertEqual(
            (hit["kind"], hit["start_ms"], hit["end_ms"]), ("reviewed-tag", 3200, 5800)
        )
        tagging.decide(self.v, found["timing-check"], "remove")
        self.assertFalse(media.search(self.v, self.rev, view="timing"))

    def test_changed_evidence_requires_review(self):
        tagging.suggest(self.v, self.rev, self.fid)
        ids = {r["label"]: r["id"] for r in tagging.queue(self.v, self.rev)}
        for name in ("colour-check", "timing-check"):
            tagging.decide(self.v, ids[name], "approve")
        data = json.loads(TAGS.read_text())
        data["segments"][1]["text"] = "New timing"
        data["segments"].extend(
            [
                {"kind": "speech", "text": "dialogue", "start": 2, "end": 2.5},
                {"kind": "speech", "text": "audio", "start": 10, "end": 11},
            ]
        )
        notes = self.root / "changed.json"
        notes.write_text(json.dumps(data))
        media.annotate(self.v, self.rev, self.fid, notes)
        self.assertFalse(media.search(self.v, self.rev, "timing-check"))
        self.assertEqual(len(media.search(self.v, self.rev, "colour-check")), 1)
        with self.assertRaises(ValueError):
            tagging.decide(self.v, ids["audio-check"], "approve")
        self.assertEqual(
            tagging.suggest(self.v, self.rev, self.fid), {"added": 2, "outsideVideo": 1}
        )
        self.assertTrue(
            any(row["origin"] == "speech" for row in tagging.queue(self.v, self.rev))
        )

    def test_cli_requires_permission_and_review(self):
        self.assertEqual(self.cli("people", "list", self.rev), [])
        self.assertEqual(self.cli("people", "find", self.rev, self.alias), [])
        self.cli("people", "mark", "invalid", "200", "300", "--reviewed", ok=False)
        grant = ["people", "grant", self.rev, self.fid, self.alias, "--hours", "2"]
        self.cli(*grant, ok=False)
        self.assertEqual(tagging.permissions(self.v, self.rev), [])
        identity = self.cli(*grant, "--confirmed")["consent"]
        self.cli(*grant, "--confirmed", ok=False)
        appearance = ["people", "mark", identity, "200", "600"]
        self.cli(*appearance, ok=False)
        self.assertFalse(tagging.find(self.v, self.rev, self.alias))
        entry = self.cli(*appearance, "--reviewed")
        self.cli(*appearance, "--reviewed", ok=False)
        (row,) = self.cli("people", "find", self.rev, self.alias.upper())
        self.assertEqual(
            row, {"id": entry["id"], "fid": self.fid, "start_ms": 200, "end_ms": 600}
        )
        self.assertEqual(
            self.cli("people", "unmark", entry["id"])["appearancesRemoved"], 1
        )
        self.assertEqual(self.cli("people", "list", self.rev)[0]["appearances"], 0)
        self.cli(*appearance, "--reviewed")
        self.assertEqual(
            self.cli("people", "withdraw", identity),
            {"permissionsRemoved": 1, "appearancesRemoved": 1},
        )
        self.assertEqual(self.cli("people", "find", self.rev, self.alias), [])
        self.cli(*appearance, "--reviewed", ok=False)

    def test_no_identity_in_views_grants_delivery_or_backup(self):
        cid = self.grant()
        appearance = tagging.mark(self.v, cid, 250, 950, reviewed=True)
        self.assertNotIn(
            self.alias,
            json.dumps(media.search(self.v, self.rev, fields=["info", "name", "body"])),
        )
        fields = ["custom.project"]
        token = catalogue.share(self.v, self.rev, self.fid, fields)["planToken"]
        catalogue.share(self.v, self.rev, self.fid, fields, token)
        self.assertFalse(media.search(self.v, self.rev, self.alias, shared=True))
        self.assertNotIn(
            self.alias, json.dumps(catalogue.metadata(self.v, self.rev, self.fid))
        )
        with self.assertRaises(ValueError):
            media.search(self.v, self.rev, fields=["people"], shared=True)
        grant = review.invite(self.v, self.rev, [self.fid], role="staff")
        with review_fixture.client(
            review_fixture.application(self, self.v), headers={"x-kehpt": "1"}
        ) as client:
            self.assertEqual(
                client.post(
                    "/session", json={"token": grant["fragment"][1:]}
                ).status_code,
                200,
            )
            items = client.get("/collection")
            self.assertEqual(items.status_code, 200)
            self.assertNotIn(self.alias, items.text)
            self.assertEqual(client.get("/notes/" + self.fid).json(), [])
        out = self.root / "delivery"
        review.handover(self.v, self.rev, out)
        self.assertEqual((out / "Package/Project.ml").read_bytes(), SAMPLE.read_bytes())
        self.v.backup(self.root / "backup")
        clone = Vault(self.root / "backup")
        self.assertFalse(tagging.permissions(clone, self.rev))
        for path in [out, self.root / "backup"]:
            for file in path.rglob("*"):
                if file.is_file():
                    for restricted in (self.alias, cid, appearance["id"]):
                        self.assertNotIn(restricted.encode(), file.read_bytes(), file)
        with self.v.connect() as db:
            for table in (
                "audit",
                "spans",
                "assets",
                "views",
                "grants",
                "notes",
                "outbox",
                "people",
            ):
                self.assertNotIn(
                    self.alias,
                    str([tuple(r) for r in db.execute(f"SELECT * FROM {table}")]),
                )

    def test_expiration_scope_and_erasure(self):
        with patch("tagging.time.time", return_value=100):
            cid = self.grant()
            tagging.mark(self.v, cid, 30, 200, reviewed=True)
        with (
            patch("tagging.time.time", return_value=3700),
            self.assertRaises(ValueError),
        ):
            tagging.mark(self.v, cid, 20, 50, reviewed=True)
        with patch("tagging.time.time", return_value=200):
            self.assertFalse(tagging.find(self.v, self.rev, self.alias))
        self.assertEqual(tagging.permissions(self.v, self.rev), [])
        keep = self.grant("other")
        tagging.mark(self.v, keep, 20, 150, reviewed=True)
        original = self.grant()
        tagging.mark(self.v, original, 100, 200, reviewed=True)
        subprocess.run(
            [
                BIN,
                "oml",
                "export",
                EXAMPLES / "oml-source/brief.json",
                self.root / "second",
                "--parent",
                SAMPLE,
            ],
            check=True,
            capture_output=True,
        )
        new = self.v.publish(self.root / "second/Project.ml")["revision"]
        self.assertEqual(media.index(self.v, new)["indexed"], 1)
        self.assertFalse(tagging.find(self.v, new, self.alias))
        fresh = tagging.grant(self.v, new, self.fid, self.alias, 1, confirmed=True)[
            "consent"
        ]
        tagging.mark(self.v, fresh, 20, 150, reviewed=True)
        self.assertEqual(
            tagging.erase(self.v, "forget", self.alias),
            {"permissionsRemoved": 2, "appearancesRemoved": 2},
        )
        media.index(self.v, self.rev)
        self.assertFalse(tagging.find(self.v, self.rev, self.alias))
        self.assertFalse(tagging.find(self.v, new, self.alias))
        self.assertEqual(len(tagging.find(self.v, self.rev, "other")), 1)
        with self.v.connect() as db:
            self.assertEqual(
                db.execute("SELECT count(*) FROM appearances").fetchone()[0], 1
            )
            self.assertFalse(db.execute("PRAGMA foreign_key_check").fetchall())

    def test_invalid_input_and_changed_map(self):
        for alias in ("", "name\n", "not allowed"):
            with self.assertRaises(ValueError):
                self.grant(alias or "\n")
        with self.assertRaises(ValueError):
            tagging.grant(self.v, self.rev, self.fid, self.alias, 1)
        other = media.search(self.v, self.rev, "Captions.srt")[0]["fid"]
        with self.assertRaises(ValueError):
            tagging.grant(self.v, self.rev, other, self.alias, 1, confirmed=True)
        cid = self.grant()
        for start, end in ((True, 100), (-1, 2), (20, 20), (999, 980), (5990, 6001)):
            with self.assertRaises(ValueError):
                tagging.mark(self.v, cid, start, end, reviewed=True)
        tagging.mark(self.v, cid, 5500, 6000, reviewed=True)
        with self.v.connect() as db:
            db.execute("UPDATE video_consent SET frame_map='stale'")
        self.assertFalse(tagging.find(self.v, self.rev, self.alias))
        media.index(self.v, self.rev)
        self.assertFalse(tagging.permissions(self.v, self.rev))
        self.assertEqual(self.v.check(self.rev)["verified"], 2)


if __name__ == "__main__":
    unittest.main()
