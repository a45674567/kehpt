"""Separate acceptance checks for synthetic roadmap 08 rehearsals."""
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rehearsals import run


class Handovers(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name).resolve()

    def test_duplicate_names_sidecar_and_isolated_preview(self):
        report = run.photo(self.work)
        self.assertEqual(report["inventory"], 6)
        self.assertEqual(report["selection"]["paths"], ["data/B/IMG_0001.raw", "data/B/IMG_0001.xmp"])
        self.assertEqual(report["previewWithoutShelf"]["paths"], ["data/previews/B.png"])
        self.assertTrue(report["sameLengthWrongCardRejected"])

    def test_two_cuts_and_finishing(self):
        report = run.editorial(self.work)
        self.assertEqual((report["cutsScanned"], report["cutsRendered"]), (2, 1))
        self.assertEqual(report["captionFrameIndices"], list(range(6, 18)))
        self.assertEqual(report["timing"]["samples"], 48000)
        self.assertEqual(len(report["selection"]["paths"]), 5)
        self.assertNotIn("data/other.mlt", report["selection"]["paths"])

    def test_migration_and_restart(self):
        report = run.migration(self.work)
        self.assertEqual(len(report["stableFileIds"]), 2)
        self.assertEqual(report["simulatedStopBytes"], (self.work / "new/incomplete.bin").stat().st_size)
        self.assertEqual(report["oldVersionStatus"], "unsupported-version")
        self.assertEqual(report["verifiedStore"], "second")
        self.assertEqual(report["retryOffset"], 0)
        self.assertTrue(report["truncatedRestoreRefused"] and report["protectedSourceUnchanged"])

    def test_extra_files_and_same_size_substitution_fail_comparison(self):
        expected = {"previews/B.png": b"blue"}
        receipt = {"verified": [{"path": "data/previews/B.png"}]}
        run.put(self.work / "data/previews/B.png", b"pink")
        with self.assertRaisesRegex(RuntimeError, "substitution"):
            run.compare(self.work, "preview", expected, receipt)
        run.put(self.work / "data/previews/A.png", b"blue")
        with self.assertRaisesRegex(RuntimeError, "expected"):
            run.compare(self.work, "preview", expected, receipt)


if __name__ == "__main__":
    unittest.main()
