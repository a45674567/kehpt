"""Run from the kit root using python -B mhl/test_convert.py."""
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from convert import convert, oml

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "examples/complete/Project.ml"


class MHLTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name)
        self.data = self.folder / "exchange/data"
        self.result = self.folder / "result"
        convert("export", SOURCE, self.data.parent)

    def reject(self):
        with self.assertRaises((OSError, ValueError)):
            convert("import", self.data, self.result)
        self.assertFalse(self.result.exists())

    def test_inventory_projection(self):
        before = oml.load(SOURCE)
        convert("import", self.data, self.result)
        after = oml.load(self.result / "Project.ml")
        self.assertTrue(set(before).isdisjoint(after))
        files = [r for r in after.values() if r["kind"] == "file"]
        expected = {r["path"]: r["sha256"] for r in before.values() if r["kind"] == "file"}
        self.assertEqual(expected, {r["path"]: r["sha256"] for r in files})
        for f in files:
            self.assertEqual(f["role"], "document")
            with oml.opened(self.result, f["path"]) as stream:
                oml.check_bytes(stream, f)

    def test_same_size_change(self):
        file = self.data / "B/C0001.XML"
        file.write_bytes(b"!" * file.stat().st_size)
        self.reject()

    def test_chain_mismatch(self):
        file = next((self.data / "ascmhl").glob("*.mhl"))
        file.write_bytes(file.read_bytes() + b"\n")
        self.reject()

    def test_unknown_history_or_file(self):
        (self.data / "new.wav").write_bytes(b"")
        self.reject()
        (self.data / "new.wav").rename(self.data / "ascmhl/0002_extra.mhl")
        self.reject()

    def test_blocked_xml_and_links(self):
        (self.data / "ascmhl/ascmhl_chain.xml").write_bytes(b'<!DOCTYPE x><x/>')
        self.reject()
        (self.data / "linked").symlink_to(SOURCE)
        with self.assertRaisesRegex(ValueError, "link or special"):
            convert("import", self.data, self.result)

    def test_export_requires_embedded_files(self):
        with self.assertRaises((OSError, ValueError)):
            convert("export", ROOT / "examples/otio-offline/Project.ml", self.result)
        self.assertFalse(self.result.exists())

    def test_loss_consent(self):
        for action, source in [("import", self.data), ("export", SOURCE)]:
            run = subprocess.run([sys.executable, "-B", ROOT / "mhl/convert.py",
                                  action, source, self.result], capture_output=True)
            self.assertEqual(run.returncode, 2)
            self.assertIn(b"--allow-loss", run.stderr)
            self.assertFalse(self.result.exists())


if __name__ == "__main__":
    unittest.main(verbosity=2)
