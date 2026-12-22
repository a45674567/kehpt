"""Fault drills for local operator saves. All media and workspaces are disposable."""

import errno
import json
import os
import subprocess
import sys
import tempfile
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from unittest.mock import patch

import edits
import review
from store import HERE, Vault, oml, sha, snapshot

SAMPLE = HERE.parents[1] / "examples/oml-review"
KEY = "data/Captions.srt"
MOVIE = "data/Sequence.mp4"

# Exit without Python teardown. Model loss of the writing process, not hardware power loss.
CRASH = """
import edits,store,sys,os
v=store.Vault(sys.argv[1])
stage=sys.argv[4]
def stop(*args,**kwargs):
    os._exit(71)
if stage=='precommit':
    edits.audit=stop
elif stage=='ready':
    v._publish=stop
elif stage=='renamed':
    edits.finish=stop
elif stage=='receipt':
    edits.status=stop
edits.save(v,sys.argv[2],sys.argv[3])
"""


class Saves(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.v = Vault(self.root / "vault")
        self.rev = self.v.publish(SAMPLE / "Project.ml")["revision"]
        for user in ("a", "b"):
            review.change(self.v, "person", user, True)
        self.first = self.root / "one.srt"
        self.first.write_bytes((SAMPLE / KEY).read_bytes().replace(b"colour", b"color"))
        self.second = self.root / "two.srt"
        self.second.write_bytes((SAMPLE / KEY).read_bytes().replace(b"sound", b"audio"))

    def begin(self, editor="a", ttl=1800):
        return edits.begin(self.v, self.rev, KEY, editor, ttl)["id"]

    def head(self):
        return next(r["rev"] for r in self.v.revisions() if r["current"])

    def cli(self, *args, code=0):
        proc = subprocess.run(
            [sys.executable, HERE / "studio.py", "--vault", self.v.root, "edit", *args],
            capture_output=True,
            check=False,
            timeout=30,
        )
        self.assertEqual(proc.returncode, code, proc.stderr)
        return json.loads(proc.stdout)

    def crash(self, identifier, stage):
        proc = subprocess.run(
            [sys.executable, "-c", CRASH, self.v.root, identifier, self.first, stage],
            cwd=HERE,
            check=False,
            capture_output=True,
            timeout=20,
        )
        self.assertEqual(proc.returncode, 71, proc.stderr)
        self.v = Vault(self.v.root)

    def test_cli_rename_and_portable_revision(self):
        info = self.cli("begin", self.rev, KEY, "--editor", "a")
        # Editor replaces a file via the standard write-temp-then-rename pattern.
        dest = self.root / "captions.srt"
        dest.write_text("draft")
        self.first.replace(dest)
        result = self.cli("save", info["id"], dest)
        new = result["revision"]
        self.assertEqual((result["state"], self.head()), ("current", new))
        self.assertEqual(self.cli("recover", info["id"]), result)
        self.assertEqual(self.cli("status", info["id"]), result)
        self.assertEqual(
            (self.v.folder(self.rev) / KEY).read_bytes(), (SAMPLE / KEY).read_bytes()
        )
        self.assertEqual((self.v.folder(new) / KEY).read_bytes(), dest.read_bytes())
        self.assertEqual(len(self.v.compare(self.rev, new)["changes"]), 2)
        export = self.root / "out"
        self.v.checkout(new, export)
        raw, graph, project, files = snapshot(export / "Project.ml")
        self.assertEqual(project["parent"], [self.rev])
        self.assertEqual(files[1]["requires"], [files[0]["id"]])
        self.assertEqual(sha(raw), self.v.folder(new).name)
        self.assertEqual(
            next(r["id"] for r in graph.values() if r.get("path") == MOVIE),
            snapshot(SAMPLE / "Project.ml")[3][1]["id"],
        )
        out = subprocess.run(
            [
                sys.executable,
                "-B",
                "-S",
                HERE.parents[1] / "standards/open-media-list/tools/oml.py",
                "verify",
                export / "Project.ml",
                "--parent",
                SAMPLE / "Project.ml",
            ],
            env={"PATH": ""},
            capture_output=True,
            check=True,
            timeout=15,
        )
        self.assertEqual(len(json.loads(out.stdout)["verified"]), 2)

    def test_two_editors_race_and_duplicate_submit(self):
        def start(name):
            try:
                return self.begin(name)
            except ValueError as exc:
                self.assertIn("already locked", str(exc))
                return None

        with ThreadPoolExecutor(8) as pool:
            winners = list(filter(None, pool.map(start, ["a", "b"] * 6)))
            self.assertEqual(len(winners), 1)
            identifier = winners[0]

            def submit(source):
                try:
                    return edits.save(self.v, identifier, source)
                except ValueError as exc:
                    self.assertIn("Different bytes", str(exc))
                    return None

            results = list(
                filter(None, pool.map(submit, [self.first, self.second] * 4))
            )
        self.assertEqual(len(results), 4)
        self.assertTrue(all(r == results[0] for r in results))
        self.assertEqual(len(self.v.revisions()), 2)
        with self.v.connect() as db:
            self.assertEqual(
                db.execute(
                    "SELECT count(*) FROM audit WHERE action='edit-save'"
                ).fetchone()[0],
                1,
            )

    def test_expiry_and_clock_rollback_cannot_supersede_new_lock(self):
        with patch("edits.now", return_value=100):
            old = self.begin(ttl=5)
            self.assertEqual(edits.modify(self.v, old, "renew", 8)["expires"], 108)
        with patch("edits.now", return_value=108):
            with self.assertRaisesRegex(ValueError, "Stale"):
                edits.modify(self.v, old, "renew")
            fresh = self.begin("b")
        with patch("edits.now", return_value=102):
            result = edits.save(self.v, old, self.first)
            self.assertEqual(
                (result["state"], result["fence"]), ("conflict", "expired")
            )
            self.assertEqual(self.head(), self.rev)
            self.assertTrue(edits.status(self.v, fresh)["holdsLock"])
            accepted = edits.save(self.v, fresh, self.second)
            self.assertEqual(self.head(), accepted["revision"])
        self.assertEqual(self.cli("recover", old, code=3)["head"], accepted["revision"])
        self.assertEqual(
            (self.v.folder(result["revision"]) / KEY).read_bytes(),
            self.first.read_bytes(),
        )
        self.assertEqual(
            (self.v.folder(accepted["revision"]) / KEY).read_bytes(),
            self.second.read_bytes(),
        )
        with self.assertRaisesRegex(ValueError, "Head changed"):
            self.v.choose(result["revision"], self.rev)
        self.v.choose(result["revision"], accepted["revision"])
        self.assertEqual(edits.status(self.v, fresh)["head"], result["revision"])

    def test_publish_then_restore_base_still_fences_writer(self):
        identifier = self.begin()
        other = Vault(self.root / "other")
        other.publish(SAMPLE / "Project.ml")
        review.change(other, "person", "b", True)
        foreign = edits.begin(other, self.rev, KEY, "b")
        alternative = edits.save(other, foreign["id"], self.second)["revision"]
        result = self.v.publish(other.folder(alternative) / "Project.ml")
        self.assertEqual(
            (result["state"], result["reason"]), ("conflict", "active file lock")
        )
        self.assertEqual(self.head(), self.rev)
        self.assertTrue(edits.status(self.v, identifier)["holdsLock"])
        self.v.choose(alternative, self.rev)
        self.v.choose(self.rev, alternative)
        saved = self.cli("save", identifier, self.first, code=3)
        self.assertEqual(saved["fence"], "head changed")
        self.assertEqual(self.head(), self.rev)
        self.assertEqual(len(self.v.revisions()), 3)

    def test_retry_reclaims_uncommitted_candidate_only(self):
        identifier = self.begin()
        unrelated = self.v.root / "staging" / "other"
        unrelated.write_bytes(b"keep")
        self.crash(identifier, "precommit")
        self.assertEqual(edits.status(self.v, identifier)["state"], "open")
        stage = edits.pending_path(self.v, identifier)
        self.assertTrue((stage / "Project.ml").exists())
        with self.assertRaisesRegex(ValueError, "outside staging"):
            edits.save(self.v, identifier, stage / KEY)
        self.assertEqual((stage / KEY).read_bytes(), self.first.read_bytes())
        result = edits.save(self.v, identifier, self.first)
        self.assertEqual(result["state"], "current")
        self.assertFalse(stage.exists())
        self.assertEqual(unrelated.read_bytes(), b"keep")
        self.assertEqual(len(self.v.revisions()), 2)

    def test_legacy_prepared_revision_survives_upgrade(self):
        identifier = self.begin()
        self.crash(identifier, "ready")
        with self.v.connect() as db:
            seal = edits.job(db, identifier)["seal"]
        edits.pending_path(self.v, identifier).rename(self.v.root / "staging" / seal)
        result = edits.save(self.v, identifier)
        self.assertEqual(result["state"], "current")
        self.assertEqual(
            (self.v.folder(result["revision"]) / KEY).read_bytes(),
            self.first.read_bytes(),
        )

    def test_crash_after_prepare(self):
        identifier = self.begin()
        self.crash(identifier, "ready")
        self.assertEqual(edits.status(self.v, identifier)["state"], "ready")
        self.first.rename(self.root / "gone")
        with self.assertRaisesRegex(ValueError, "Different bytes"):
            edits.save(self.v, identifier, self.second)
        recovered = edits.save(self.v, identifier)
        self.assertEqual(recovered["state"], "current")
        self.assertEqual(self.head(), recovered["revision"])
        self.assertEqual(recovered["digest"], sha((self.root / "gone").read_bytes()))

    def test_crash_after_rename_and_expiry(self):
        with patch("edits.now", return_value=100):
            identifier = self.begin(ttl=1)
        self.crash(identifier, "renamed")
        info = edits.status(self.v, identifier)
        self.assertEqual(info["state"], "ready")
        self.assertEqual(self.head(), self.rev)
        self.assertFalse(self.v.pin_status(info["revision"])["pinned"])
        self.first.rename(self.root / "gone")
        result = edits.save(self.v, identifier)
        self.assertEqual(result["state"], "conflict")
        self.assertEqual(self.head(), self.rev)
        self.assertTrue(self.v.pin_status(result["revision"])["pinned"])

    def test_lost_reply_backup_and_restore(self):
        identifier = self.begin()
        self.crash(identifier, "receipt")
        self.first.rename(self.root / "gone")
        result = edits.save(self.v, identifier)
        self.assertEqual(self.head(), result["revision"])
        self.assertEqual(len(self.v.revisions()), 2)
        pending = edits.begin(self.v, self.head(), KEY, "b")
        restored = self.root / "backup"
        self.v.backup(restored)
        clone = Vault(restored)
        with patch.dict(os.environ, {"PATH": ""}):
            self.assertEqual(edits.save(clone, identifier), result)
            self.assertEqual(len(clone.revisions()), 2)
            with self.assertRaisesRegex(ValueError, "Unknown"):
                edits.status(clone, pending["id"])
            with self.assertRaisesRegex(ValueError, "Inactive"):
                edits.begin(clone, self.head(), KEY, "b")

    def test_full_disk_and_rollback(self):
        identifier = self.begin()
        error = OSError(errno.ENOSPC, "full")
        with patch("edits.write", side_effect=error), self.assertRaises(OSError):
            edits.save(self.v, identifier, self.first)
        self.assertEqual(edits.status(self.v, identifier)["state"], "open")
        self.assertEqual(len(self.v.revisions()), 1)
        with patch("store.audit", side_effect=error), self.assertRaises(OSError):
            edits.save(self.v, identifier, self.first)
        self.assertEqual(edits.status(self.v, identifier)["state"], "ready")
        self.assertEqual(len(self.v.revisions()), 1)
        self.assertEqual(edits.save(self.v, identifier)["state"], "current")

    def test_revocation_after_prepare_prevents_promotion(self):
        identifier = self.begin()
        self.crash(identifier, "ready")
        info = edits.status(self.v, identifier)
        review.change(self.v, "person", "a", False)
        review.change(self.v, "person", "a", True)
        self.assertEqual(edits.status(self.v, identifier)["state"], "revoked")
        with self.assertRaisesRegex(ValueError, "revoked"):
            edits.save(self.v, identifier)
        staged = next((self.v.root / "staging").glob("*/Project.ml"))
        with self.assertRaisesRegex(ValueError, "journaled"):
            self.v.publish(staged)
        self.assertFalse(self.v.pin_status(info["revision"])["pinned"])
        self.assertEqual(self.head(), self.rev)
        self.assertTrue(self.begin("b"))

    def test_corrupt_journal_and_modified_input(self):
        identifier = self.begin()
        original = edits.fingerprint

        def replace(stream):
            value = original(stream)
            if self.second.exists():
                self.second.replace(self.first)
            return value

        with (
            patch("edits.fingerprint", replace),
            self.assertRaisesRegex(ValueError, "changed"),
        ):
            edits.save(self.v, identifier, self.first)
        self.assertEqual(edits.status(self.v, identifier)["state"], "open")
        self.crash(identifier, "ready")
        next((self.v.root / "staging").glob("*/" + KEY)).write_bytes(b"modified")
        with self.assertRaisesRegex(ValueError, "MISMATCH"):
            edits.save(self.v, identifier)
        self.assertEqual(len(self.v.revisions()), 1)

    def test_invalid_targets_and_release(self):
        for key in (MOVIE, "../secret", "data/other"):
            with self.assertRaises(ValueError):
                edits.begin(self.v, self.rev, key, "a")
        with self.assertRaisesRegex(ValueError, "Inactive"):
            self.begin("nobody")
        with self.assertRaises(ValueError):
            self.begin(ttl=0)
        identifier = self.begin()
        with self.assertRaisesRegex(ValueError, "Unchanged"):
            edits.save(self.v, identifier, SAMPLE / KEY)
        link = self.root / "link"
        link.symlink_to(self.first)
        with self.assertRaises(OSError):
            edits.save(self.v, identifier, link)
        edits.modify(self.v, identifier, "release")
        with self.assertRaisesRegex(ValueError, "Released"):
            edits.save(self.v, identifier, self.first)
        self.assertTrue(self.begin("b"))

    def test_edit_graph_and_copy_evidence(self):
        import hashlib

        folder = self.root / "timeline"
        self.v.checkout(self.rev, folder)
        file = folder / "Project.ml"
        records = oml.parse(file.read_bytes())
        target = next(r for r in records if r.get("path") == KEY)
        movie = next(r for r in records if r.get("path") == MOVIE)
        del movie["requires"]
        target.update(
            role="edit",
            coverage="complete",
            requires=[movie["id"]],
            discovery="scan",
            method="original scan",
            sha512=hashlib.sha512((folder / KEY).read_bytes()).hexdigest(),
        )
        target["x-test.vendor.label"] = "subtitles"
        copy = next(r for r in records if r.get("file") == target["id"])
        records.append(dict(copy, id=oml.fresh(), store="nas", version="original"))
        project = next(r for r in records if r["kind"] == "project")
        records.append(
            {
                "kind": "event",
                "id": oml.fresh(),
                "copy": copy["id"],
                "agent": "test",
                "at": project["published"],
                "outcome": "verified",
            }
        )
        project.update(id=oml.fresh(), revision=oml.fresh())
        file.write_bytes(oml.encode(records))
        base = self.v.publish(file)["revision"]
        with self.assertRaisesRegex(ValueError, "dependencies"):
            edits.begin(self.v, base, KEY, "a")
        lock = edits.begin(self.v, base, KEY, "a", confirm_dependencies=True)
        new = edits.save(self.v, lock["id"], self.first)["revision"]
        _, graph, _, files = snapshot(self.v.folder(new) / "Project.ml")
        self.assertEqual(files[0]["discovery"], "manual")
        self.assertNotIn("method", files[0])
        self.assertEqual(files[0]["x-test.vendor.label"], "subtitles")
        self.assertEqual(files[0]["asset"], target["asset"])
        self.assertEqual(
            files[0]["sha512"], hashlib.sha512(self.first.read_bytes()).hexdigest()
        )
        self.assertFalse(
            any(r.get("store") == "nas" or r["kind"] == "event" for r in graph.values())
        )
        self.assertEqual(self.v.check(new)["verified"], 2)
        self.assertEqual(self.v.check(base)["verified"], 2)

    def test_revoke_between_prepare_and_publish(self):
        identifier = self.begin()
        original = edits.prepare

        def offboard(*args):
            original(*args)
            review.change(self.v, "person", "a", False)

        with (
            patch("edits.prepare", offboard),
            self.assertRaisesRegex(ValueError, "Revoked"),
        ):
            edits.save(self.v, identifier, self.first)
        self.assertEqual(edits.status(self.v, identifier)["state"], "revoked")
        self.assertEqual(self.head(), self.rev)

    def test_unsupported_storage_and_bad_base(self):
        from unittest.mock import mock_open

        with (
            patch(
                "edits.open", mock_open(read_data="1 0 1:1 / / rw - nfs server rw\n")
            ),
            self.assertRaisesRegex(ValueError, "filesystem"),
        ):
            self.begin()
        identifier = self.begin()
        (self.v.folder(self.rev) / KEY).write_bytes(b"damage")
        with self.assertRaisesRegex(ValueError, "MISMATCH"):
            edits.save(self.v, identifier, self.first)
        self.assertEqual(edits.status(self.v, identifier)["state"], "open")
