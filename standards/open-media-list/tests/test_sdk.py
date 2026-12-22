"""Detached receiver and measured conversion losses. No optional dependencies."""

import json
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

KIT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(KIT))
from oml_sdk import Invalid, MediaList

FULL = KIT / "examples/complete"
EXTERNAL = KIT / "examples/Two-Cards.ml"
CUT = "data/cut.otio"


class Client(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = Path(tmp.name)
        self.out = self.tmp / "Recovered"

    def test_receiver_without_checkout_packages_or_tools(self):
        kit = self.tmp / "isolated"
        for name in (
            "oml_sdk.py",
            "try_sdk.py",
            "tools/oml.py",
            "tools/audit.py",
            "adapters/otio.py",
            "examples/Two-Cards.ml",
            "bagit/bridge.py",
            "rocrate/bridge.py",
        ):
            (kit / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(KIT / name, kit / name)
        shutil.copytree(FULL, kit / "examples/complete")

        def run(*args):
            return json.loads(
                subprocess.check_output(
                    [sys.executable, "-B", "-S", *args],
                    cwd=self.tmp,
                    env={"PATH": "", "HOME": str(self.tmp), "LC_ALL": "C"},
                    text=True,
                )
            )

        result = run(kit / "try_sdk.py", self.out)
        self.assertTrue(result["audit"])
        self.assertEqual(result["bytes"], "114265")
        self.assertEqual(result["readBack"], 4)
        self.assertEqual(result["verified"], 4)
        self.assertEqual(result["editor"], "untested")
        self.assertEqual(
            {
                p.relative_to(self.out).as_posix()
                for p in self.out.rglob("*")
                if p.is_file()
            },
            {"data/B/C0001.MP4", "data/B/C0001.XML", CUT, "data/sound/tone.wav"},
        )
        for fmt in ("bagit", "rocrate"):
            args = [kit / "oml_sdk.py", kit / "examples/complete/Project.ml", fmt]
            self.assertFalse(run(*args)["mediaChecked"])
            self.assertTrue(
                run(*args, "--budget", "500000", "--allow-loss")["samePayload"]
            )

    def test_plan_missing_store_and_no_override(self):
        src = MediaList(EXTERNAL)
        plan = src.plan(CUT)
        self.assertEqual(plan["externalBytes"], "114265")
        plan["files"].clear()
        self.assertEqual(len(src.plan(CUT)["files"]), 4)
        report = src.verify(CUT)
        self.assertFalse(report["ready"])
        self.assertEqual(len(report["notChecked"]), 4)
        with self.assertRaisesRegex(Invalid, "INCOMPLETE"):
            src.restore(self.out, select=CUT)
        self.assertFalse(self.out.exists())
        for alias in ("package", "ftp://server", "A", ""):
            with self.assertRaisesRegex(Invalid, "STORE"):
                MediaList(EXTERNAL, stores={alias: FULL})

    def test_restore_rechecks_after_preview(self):
        shutil.copytree(FULL, self.tmp / "input")
        source = self.tmp / "input"
        obj = MediaList(source / "Project.ml")
        self.assertTrue(obj.verify(CUT)["ready"])
        f = source / "data/B/C0001.XML"
        f.write_bytes(b"!" * f.stat().st_size)
        with self.assertRaisesRegex(Invalid, "MISMATCH"):
            obj.restore(self.out, select=CUT)
        self.assertFalse(self.out.exists())
        self.assertEqual(list(self.tmp.iterdir()), [source])
        self.out.mkdir()
        with self.assertRaisesRegex(Invalid, "OUTPUT"):
            obj.restore(self.out)
        with self.assertRaisesRegex(Invalid, "OUTPUT"):
            obj.restore(source / "data/nested")
        with self.assertRaisesRegex(Invalid, "AUDIT"):
            obj.restore(self.tmp / "bad", select="data/B/C0001.MP4", audit_edit=True)

    def test_two_distinct_conversion_profiles(self):
        package = MediaList(FULL / "Project.ml")
        report = package.round_trip("bagit", budget=500000, work=self.tmp)
        self.assertTrue(
            report["samePayload"]
            and report["recordsParent"]
            and report["exactSourceTag"]
        )
        self.assertEqual(report["revisionContinuity"], "validated")
        self.assertEqual(report["retained"]["requires"], 6)
        self.assertEqual(report["retained"]["assetIds"], 5)
        self.assertEqual(report["retained"]["externalCopies"], 5)
        self.assertEqual(report["removed"]["packageCopies"], 9)
        self.assertEqual(report["added"]["eventIds"], 9)
        crate = package.round_trip(
            "rocrate", budget=500000, work=self.tmp, allow_loss=True
        )
        self.assertTrue(crate["samePayload"])
        self.assertFalse(crate["recordsParent"] or crate["exactSourceTag"])
        self.assertEqual(crate["removed"]["requires"], 6)
        self.assertEqual(crate["removed"]["derivedFrom"], 2)
        self.assertEqual(crate["removed"]["sha512"], 9)
        self.assertEqual(crate["removed"]["extensions"], 3)
        self.assertEqual(crate["retained"]["fileIds"], 9)
        self.assertEqual(crate["retainedFileIdsWithChangedRole"], 9)
        self.assertEqual(crate["added"]["assetIds"], 9)
        self.assertNotIn("C0001", json.dumps(crate))
        self.assertFalse(list(self.tmp.iterdir()))

    def test_conversion_refuses_missing_budget_changed_list_and_corruption(self):
        obj = MediaList(FULL / "Project.ml")
        for kind, budget, problem in (
            ("bagit", 1, "BUDGET"),
            ("rocrate", 500000, "LOSS"),
            ("other", 500000, "FORMAT"),
        ):
            with self.assertRaisesRegex(Invalid, problem):
                obj.round_trip(kind, budget=budget, work=self.tmp)
        with self.assertRaisesRegex(Invalid, "INCOMPLETE"):
            MediaList(EXTERNAL).round_trip("bagit", budget=500000, work=self.tmp)
        self.assertFalse(list(self.tmp.iterdir()))
        source = self.tmp / "source"
        shutil.copytree(FULL, source)
        obj = MediaList(source / "Project.ml")
        (source / "data/B/C0001.XML").write_bytes(b"wrong")
        with self.assertRaisesRegex(Invalid, "BRIDGE"):
            obj.round_trip("bagit", budget=500000, work=self.tmp)
        self.assertEqual(list(self.tmp.iterdir()), [source])
        (source / "Project.ml").write_bytes(b"replaced")
        with self.assertRaisesRegex(Invalid, "CHANGED"):
            obj.round_trip("bagit", budget=500000, work=self.tmp)


if __name__ == "__main__":
    unittest.main()
