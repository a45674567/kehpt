"""Portable package and independent answer-key regression tests."""

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
BIN = Path(os.environ.get("KEHPT_BIN", ROOT / "target/debug/kehpt")).resolve()
KIT = ROOT / "standards/open-media-list"
sys.path.insert(0, str(KIT / "tools"))
import oml


class Native(unittest.TestCase):
    def setUp(self):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        self.root = Path(d.name)
        self.job = self.root / "brief.json"
        self.photo = self.root / "B/IMG_0001.raw"
        self.prepare("retouch")

    def prepare(self, purpose):
        self.data = json.loads((HERE / "jobs" / (purpose + ".json")).read_text())
        for item in self.data["files"]:
            path = self.root / item["path"]
            path.parent.mkdir(exist_ok=True)
            path.write_bytes(item["path"].encode())
        self.save()

    def save(self):
        self.job.write_text(json.dumps(self.data))

    def cli(self, *args, ok=True):
        p = subprocess.run(
            [BIN, "oml", *args],
            check=False,
            cwd=self.root,
            capture_output=True,
            text=True,
        )
        if p.returncode == 2 and p.stdout and args[0] == "verify":
            report = json.loads(p.stdout)
            self.assertFalse(report["readyForCopy"])
            return report
        self.assertEqual(p.returncode == 0, ok, p.stderr + p.stdout)
        return json.loads(p.stdout) if ok else p.stderr

    def test_profiles(self):
        for purpose in ("retouch", "archive", "conform"):
            self.prepare(purpose)
            target = self.root / purpose
            self.cli("export", self.job, target, "--dry-run")
            self.assertFalse(target.exists())
            self.cli("export", self.job, target)
            manifest = target / "Project.ml"
            report = self.cli("verify", manifest, "--brief", self.job)
            self.assertEqual(report["checklist"], "matched")
            self.assertEqual(report["verified"], len(self.data["files"]))
            self.assertTrue(report["readyForCopy"])
            graph = oml.load(manifest)
            self.assertEqual(oml.inventory(graph)["totalBytes"], report["totalBytes"])
            # A correctly sealed file can omit an edge. The external brief catches it.
            first = self.data["files"][0]["path"]
            rows = list(graph.values())
            entry = next(
                r for r in rows if r.get("name") == first and r["kind"] == "file"
            )
            if len(entry["requires"]) > 1:
                entry["requires"].pop()
            else:
                del entry["requires"]
            manifest.write_bytes(oml.encode(rows))
            self.assertFalse(
                self.cli("verify", manifest, "--brief", self.job)["readyForCopy"]
            )
            self.cli("restore", manifest, "blocked", "--brief", self.job, ok=False)
            self.assertFalse((self.root / "blocked").exists())

    def test_rename_conflict_and_revisions(self):
        self.cli("export", self.job, "a")
        old = oml.load(self.root / "a/Project.ml")
        f = next(r for r in old.values() if r.get("role") == "original")
        path = "B/Édition 1.raw"
        self.photo.rename(self.root / path)
        self.data["files"][0].update(previous="B/IMG_0001.raw", path=path)
        self.save()
        self.assertTrue(
            self.cli("export", self.job, "b", "--parent", "a/Project.ml")["mapped"]
        )
        new = oml.load(self.root / "b/Project.ml")
        self.assertEqual(new[f["id"]]["sourcePath"], path)
        self.assertEqual(new[f["id"]]["asset"], f["asset"])
        oldproject = next(r for r in old.values() if r["kind"] == "project")
        self.assertEqual(new[oldproject["id"]]["parent"], [oldproject["revision"]])
        (self.root / path).write_bytes(b"Replacement")
        self.cli("export", self.job, "c", "--parent", "a/Project.ml")
        self.assertNotIn(f["id"], oml.load(self.root / "c/Project.ml"))
        self.assertEqual(oml.load(self.root / "a/Project.ml"), old)

    def test_review_is_bound_to_bytes_and_location(self):
        a = self.cli("export", self.job, "a", "--dry-run")
        self.assertFalse((self.root / "a").exists())
        self.cli("export", self.job, "changed", "--expect", a["planToken"], ok=False)
        original = self.photo.read_bytes()
        self.photo.write_bytes(b"different")
        self.cli("export", self.job, "a", "--expect", a["planToken"], ok=False)
        self.assertFalse((self.root / "a").exists())
        self.photo.write_bytes(original)
        self.cli("export", self.job, "a", "--expect", a["planToken"])
        path = "a/Project.ml"
        b = self.cli("restore", path, "b", "--dry-run")
        self.assertFalse((self.root / "b").exists())
        self.cli("restore", path, "c", "--expect", b["planToken"], ok=False)
        self.assertFalse((self.root / "c").exists())
        self.cli("restore", path, "b", "--expect", b["planToken"])
        self.assertTrue((self.root / "b/data/B/IMG_0001.raw").is_file())

    def test_disconnected_resume(self):
        self.cli("export", self.job, "a")
        path = "a/Project.ml"
        self.cli("restore", path, "b")
        dest = self.root / "b/data/B/IMG_0001.raw"
        missing = self.root / "b/data/B/IMG_0001.xmp"
        missing.unlink()
        (self.root / "a/data/B/IMG_0001.raw").unlink()
        args = ["restore", path, "b", "--resume", "--reuse-verified"]
        self.cli("restore", path, "b", "--resume", ok=False)
        self.cli("restore", path, "b", "--reuse-verified", ok=False)
        self.cli("restore", path, "a", "--resume", "--reuse-verified", ok=False)
        plan = self.cli(*args, "--dry-run")
        self.assertFalse(missing.exists())
        self.assertEqual(plan["toCopy"], 1)
        self.assertIn("data/B/IMG_0001.raw", plan["reused"])
        saved = dest.read_bytes()
        dest.write_bytes(b"x" * len(saved))
        self.cli(*args, ok=False)
        self.assertFalse(missing.exists())
        self.assertEqual(dest.read_bytes(), b"x" * len(saved))
        dest.unlink()
        dest.symlink_to(self.photo)
        self.cli(*args, ok=False)
        dest.unlink()
        dest.write_bytes(saved)
        companion = self.root / "a/data/B/IMG_0001.xmp"
        companion.rename(self.root / "offline")
        self.cli(*args, ok=False)
        self.assertFalse(missing.exists())
        (self.root / "offline").rename(companion)
        report = self.cli(*args, "--expect", plan["planToken"])
        self.assertEqual(report["reused"], plan["reused"])
        self.assertEqual(missing.read_bytes(), companion.read_bytes())
        self.assertEqual(dest.read_bytes(), saved)
        self.assertFalse(self.cli("verify", path)["readyForCopy"])

    def test_repair_and_resume(self):
        self.cli("export", self.job, "a")
        path = "a/Project.ml"
        self.cli("restore", path, "restored")
        (self.root / "restored/data/B/IMG_0001.xmp").unlink()
        bad = self.root / "a/data/B/IMG_0001.raw"
        bad.write_bytes(b"x" * bad.stat().st_size)
        self.assertFalse(self.cli("verify", path)["readyForCopy"])
        self.cli("restore", path, "restored", "--resume", ok=False)
        self.cli("restore", path, "restored", "--resume", "--relink", "B")
        self.assertTrue((self.root / "restored/data/B/IMG_0001.xmp").is_file())
        bad.unlink()
        bad.symlink_to(self.photo)
        self.cli("verify", path, ok=False)

    def test_missing_duplicate_and_escape(self):
        for name in ("B/missing", "B/IMG_0001.raw", "../file", ".kehpt.db"):
            self.data["files"][1]["path"] = name
            self.save()
            self.cli("export", self.job, "out", ok=False)
            self.assertFalse((self.root / "out").exists())

    def test_selection_and_other_readers(self):
        path = KIT / "examples/Two-Cards.ml"
        report = self.cli(
            "verify",
            path,
            "--select",
            "data/cut.otio",
            "--store",
            "media=" + str(KIT / "examples/complete/data"),
        )
        self.assertEqual(report["verified"], 4)
        self.assertEqual(report["totalBytes"], "114265")
        self.assertTrue(report["readyForCopy"])


if __name__ == "__main__":
    unittest.main()
