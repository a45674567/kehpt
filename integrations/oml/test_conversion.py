"""Cross-check the native converters against the independent kit and its tests."""

import importlib.util
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
KIT = ROOT / "standards/open-media-list"
SOURCE = KIT / "examples/complete/Project.ml"
KEHPT = Path(os.environ.get("KEHPT_BIN", ROOT / "target/debug/kehpt")).resolve()
BINARY = Path(
    os.environ.get("OML_CONVERT_BIN", KEHPT.with_name("oml-convert"))
).resolve()
sys.path.insert(0, str(KIT))
import oml_sdk


def load(path):
    spec = importlib.util.spec_from_file_location(path.stem, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def native(*args, integrated=False):
    command = [KEHPT, "oml", "convert"] if integrated else [BINARY]
    process = subprocess.run(
        [*command, *args],
        check=False,
        capture_output=True,
        text=True,
        env={"PATH": ""},
        timeout=30,
    )
    if process.returncode == 1:
        raise ValueError(process.stderr)
    if process.returncode != 0:
        raise AssertionError((process.returncode, process.stderr))
    return json.loads(process.stdout)


def bridge_tests(fmt):
    # Run the same scenarios against the real CLI, leaving the reference
    # reader and its graph and payload assertions unchanged.
    def convert(action, source, target, allow_loss=False):
        flags = ["--allow-loss"] if allow_loss else []
        return native(fmt, action, source, target, *flags)

    bridge = load(KIT / fmt / "bridge.py")
    bridge.convert = convert
    with patch.dict(sys.modules, bridge=bridge):
        module = load(KIT / fmt / "test_bridge.py")
    return unittest.defaultTestLoader.loadTestsFromModule(module)


class Exchange(unittest.TestCase):
    def exercise(self, fmt, rust_export):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            archive = root / "archive"
            restored = root / "restored"
            reference = load(KIT / fmt / "bridge.py")
            flags = ["--allow-loss"] if fmt == "rocrate" else []
            kwargs = {"allow_loss": True} if flags else {}
            if rust_export:
                native(fmt, "export", SOURCE, archive, *flags, integrated=True)
                reference.convert("import", archive, restored, **kwargs)
            else:
                reference.convert("export", SOURCE, archive, **kwargs)
                native(fmt, "import", archive, restored, *flags, integrated=True)
            if fmt == "bagit":
                self.assertEqual(
                    (archive / "Source.ml").read_bytes(), SOURCE.read_bytes()
                )
            result = restored / "Project.ml"
            self.assertTrue(oml_sdk.MediaList(result).verify()["ready"])
            compare = oml_sdk.compare(
                reference.oml.load(SOURCE), reference.oml.load(result)
            )
            expected = json.loads((KIT / "report" / f"sdk-{fmt}.json").read_text())
            self.assertEqual(compare, {key: expected[key] for key in compare})

    def test_bag_rust_to_python(self):
        self.exercise("bagit", True)

    def test_bag_python_to_rust(self):
        self.exercise("bagit", False)

    def test_crate_rust_to_python(self):
        self.exercise("rocrate", True)

    def test_crate_python_to_rust(self):
        self.exercise("rocrate", False)

    def test_compare_receipts(self):
        for fmt in ("bagit", "rocrate"):
            for source in (SOURCE, KIT / "examples/Two-Cards.ml"):
                self.assertEqual(
                    native(fmt, "plan", source, integrated=True),
                    oml_sdk.MediaList(source).conversion_plan(fmt),
                )
            flags = ["--allow-loss"] if fmt == "rocrate" else []
            self.assertEqual(
                native(fmt, "round-trip", SOURCE, "--budget", "337560", *flags),
                oml_sdk.MediaList(SOURCE).round_trip(
                    fmt, budget=337560, allow_loss=True
                ),
            )


def load_tests(loader, tests, pattern):
    for fmt in ("bagit", "rocrate"):
        tests.addTests(bridge_tests(fmt))
    return tests


if __name__ == "__main__":
    unittest.main()
