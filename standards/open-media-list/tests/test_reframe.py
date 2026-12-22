"""Native 0.3/0.4/0.5 frame conversions require only the Python standard library."""
from hashlib import sha256
from itertools import permutations
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import oml
import reframe


def sealed(body):
    return body + b"seal\t" + sha256(body).hexdigest().encode() + b"\n"


class Reframe(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.source = self.root / "source.ml"
        self.output = self.root / "new.ml"
        self.source.write_bytes((ROOT / "examples/Single.ml").read_bytes())

    def test_exact_roundtrip(self):
        # Interleaving repeated fields defeats a dict-based rewrite. The inner
        # header-like string, non-ASCII value and significant spaces must survive.
        payload = self.source.read_bytes().split(b"\n", 1)[1][:-70]
        marker = ("parent\t" + oml.fresh() + "\n"
                  "x-org.example.note\t  東京 • Open Media List 0.3  \n"
                  "parent\t" + oml.fresh() + "\n").encode()
        payload = payload.replace(b"end\n", marker + b"end\n", 1)
        for prior, target in permutations(("0.3", "0.4", "0.5"), 2):
            with self.subTest(source=prior, target=target):
                raw = sealed(f"Open Media List {prior}\n".encode() + payload)
                self.source.write_bytes(raw)
                elsewhere = self.root / f"{prior}-to-{target}"
                elsewhere.mkdir()
                new = elsewhere / "new.ml"
                back = elsewhere / "restored.ml"
                result = subprocess.run([sys.executable, "-B", "-S", ROOT / "tools/reframe.py",
                                         self.source, new, "--version", target],
                                        capture_output=True, text=True)
                self.assertEqual(result.returncode, 0, result.stderr)
                receipt = json.loads(result.stdout)
                self.assertEqual(receipt["sourceVersion"], prior)
                self.assertEqual(receipt["targetVersion"], target)
                self.assertEqual(receipt["packageCopies"], 0)
                self.assertEqual(receipt["media"], "unchecked")
                self.assertEqual(new.read_bytes(), sealed(f"Open Media List {target}\n".encode() + payload))
                self.assertEqual(oml.load(self.source), oml.load(new))
                reframe.reframe(new, back, prior)
                self.assertEqual(self.source.read_bytes(), raw)
                self.assertEqual(back.read_bytes(), raw)
                self.assertEqual(back.stat().st_nlink, 1)

    def test_default_version(self):
        self.assertEqual(oml.load_versioned(self.source)[1], "0.5")
        older = self.root / "older.ml"
        reframe.reframe(self.source, older, "0.4")
        run = subprocess.run([sys.executable, "-B", "-S", ROOT / "tools/reframe.py",
                              older, self.output], capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual(json.loads(run.stdout)["targetVersion"], "0.5")
        self.assertEqual(self.output.read_bytes(), self.source.read_bytes())

    def test_package_binding(self):
        self.source.write_bytes((ROOT / "examples/complete/Project.ml").read_bytes())
        elsewhere = self.root / "other"
        elsewhere.mkdir()
        with self.assertRaisesRegex(ValueError, "PACKAGE"):
            reframe.reframe(self.source, elsewhere / "bad.ml", "0.3")
        self.assertFalse(list(elsewhere.iterdir()))
        # Only the manifest changes. Absent payloads are not checked or claimed.
        result = reframe.reframe(self.source, self.output, "0.3")
        self.assertGreater(result["packageCopies"], 0)
        self.assertEqual(result["media"], "unchecked")
        self.assertEqual(oml.load(self.source), oml.load(self.output))
        self.assertFalse((self.root / "data").exists())

    def test_invalid_manifest(self):
        raw = self.source.read_bytes()
        _, records = raw[:-70].split(b"\n", 1)
        bad_graph = records.replace(b"role\toriginal", b"role\tproxy", 1)
        self.assertNotEqual(records, bad_graph)
        for bad in (raw[:-1], raw + b"\n", raw.replace(b"role", b"Role", 1),
                    sealed(b"Open Media List 0.6\n" + records),
                    sealed(b"Open Media List 0.50\n" + records),
                    sealed(b"Open Media List 0.2\n" + records),
                    sealed(b"Open Media List 0.3\n" + bad_graph)):
            self.source.write_bytes(bad)
            with self.assertRaises(ValueError):
                reframe.reframe(self.source, self.output, "0.4")
            self.assertEqual(self.source.read_bytes(), bad)
            self.assertFalse(self.output.exists())

    def test_never_overwrite(self):
        raw = self.source.read_bytes()
        self.output.write_bytes(b"keep")
        for path in (self.source, self.output):
            with self.assertRaises(ValueError):
                reframe.reframe(self.source, path, "0.4")
        self.assertEqual(self.output.read_bytes(), b"keep")
        self.assertEqual(self.source.read_bytes(), raw)

    def test_output_appears_late(self):
        original = os.link

        def race(source, target):
            target.write_bytes(b"concurrent")
            original(source, target)

        with patch.object(os, "link", race), self.assertRaises(FileExistsError):
            reframe.reframe(self.source, self.output, "0.4")
        self.assertEqual(self.output.read_bytes(), b"concurrent")
        self.assertEqual(set(self.root.iterdir()), {self.source, self.output})

    def test_linked_inputs_and_outputs(self):
        alias = self.root / "alias"
        alias.symlink_to(self.source)
        with self.assertRaises((ValueError, OSError)):
            reframe.reframe(alias, self.output, "0.3")
        self.assertFalse(self.output.exists())
        self.output.symlink_to(self.root / "missing")
        with self.assertRaises(ValueError):
            reframe.reframe(self.source, self.output, "0.3")
        self.assertTrue(self.output.is_symlink())
        self.assertFalse((self.root / "missing").exists())


if __name__ == "__main__":
    unittest.main()
