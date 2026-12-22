"""Cross-check the native converters against the independent kit and its tests."""

import hashlib
import importlib.util
import itertools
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

    def test_integrated_legacy_exchange(self):
        for version in ("0.1", "0.2"):
            with self.subTest(version=version), tempfile.TemporaryDirectory() as work:
                archive = Path(work) / "archive"
                restored = Path(work) / "restored"
                before = native(
                    "legacy", "export", SOURCE, archive, "--version", version,
                    integrated=True,
                )
                after = native("legacy", "import", archive, restored, integrated=True)
                self.assertEqual(after["sourceVersion"], version)
                self.assertEqual(after["sourceRevision"], before["revision"])
                self.assertEqual(after["externalUnchecked"], before["externalUnchecked"])
                self.assertEqual(len(before["verified"]), 9)
                self.assertTrue(set(before["verified"]).issubset(after["retired"]))
                result = oml_sdk.MediaList(restored / "Project.ml")
                self.assertTrue(result.verify()["ready"])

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


class Offload(unittest.TestCase):
    def exercise(self, rust_export):
        reference = load(KIT / "mhl/convert.py")
        with tempfile.TemporaryDirectory() as folder:
            exchange = Path(folder) / "offload"
            result = Path(folder) / "imported"
            if rust_export:
                native(
                    "mhl", "export", SOURCE, exchange, "--allow-loss", integrated=True
                )
                count = reference.convert("import", exchange / "data", result)
            else:
                reference.convert("export", SOURCE, exchange)
                report = native(
                    "mhl",
                    "import",
                    exchange / "data",
                    result,
                    "--allow-loss",
                    integrated=True,
                )
                self.assertTrue(report["lossy"])
                count = report["verifiedFiles"]
            self.assertEqual(count, 9)
            project = result / "Project.ml"
            self.assertTrue(oml_sdk.MediaList(project).verify()["ready"])
            after = reference.oml.load(project)
            before = reference.oml.load(SOURCE)
            self.assertTrue(set(after).isdisjoint(before))
            differences = oml_sdk.compare(before, after)
            report = native(
                "mhl", "round-trip", SOURCE, "--allow-loss", "--budget", "337560"
            )
            self.assertEqual(differences, {k: report[k] for k in differences})
            for record in after.values():
                if record["kind"] == "file":
                    original = (SOURCE.parent / record["path"]).read_bytes()
                    self.assertEqual(
                        record["sha512"], hashlib.sha512(original).hexdigest()
                    )
                    self.assertEqual((result / record["path"]).read_bytes(), original)

    def test_mhl_rust_to_python(self):
        self.exercise(True)

    def test_mhl_python_to_rust(self):
        self.exercise(False)

    def test_mhl_calculates_missing_sha512_from_the_media(self):
        source = ROOT / "examples/oml-review/Project.ml"
        reference = load(KIT / "mhl/convert.py")
        self.assertNotIn(b"sha512\t", source.read_bytes())
        with tempfile.TemporaryDirectory() as folder:
            exchange = Path(folder) / "offload"
            output = Path(folder) / "returned"
            native("mhl", "export", source, exchange, "--allow-loss")
            count = reference.convert("import", exchange / "data", output)
            self.assertEqual(count, 2)
            self.assertTrue(oml_sdk.MediaList(output / "Project.ml").verify()["ready"])
            folder_list = output / "Project.ml"
            # Export refuses undeclared files even when the declared bytes are intact.
            (output / "data/extra").write_bytes(b"undeclared")
            rejected = Path(folder) / "invalid"
            with self.assertRaisesRegex(ValueError, "exact"):
                native("mhl", "export", folder_list, rejected, "--allow-loss")
            self.assertFalse(rejected.exists())

    def test_changed_manifest_with_matching_chain(self):
        reference = load(KIT / "mhl/convert.py")
        with tempfile.TemporaryDirectory() as folder:
            target = Path(folder) / "offload"
            result = Path(folder) / "imported"
            reference.convert("export", SOURCE, target)
            history = target / "data/ascmhl"
            manifest = next(history.glob("*.mhl"))
            chain = history / "ascmhl_chain.xml"
            body = manifest.read_bytes()
            original = chain.read_bytes()

            def c4(data):
                return reference.c4(hashlib.sha512(data).digest()).encode()

            for old, new in [
                (b'action="original"', b'action="verified"'),
                (b"<content />", b"<content>unexpected</content>"),
                (
                    b"<process>in-place</process>",
                    b"<process>in-place</process><ignore><pattern>private</pattern></ignore>",
                ),
                (b"B/C0001.XML", b"A/C0001.XML"),
                (b"B/C0001.XML", b"../outside"),
                (b"<hashes>", b"<hashes><!-- ignored? -->"),
                (b"<hashes>", b"<hashes>extra text"),
                (b"<hashes>", b'<hashes xmlns="urn:other">'),
            ]:
                changed = body.replace(old, new, 1)
                self.assertNotEqual(changed, body)
                manifest.write_bytes(changed)
                chain.write_bytes(original.replace(c4(body), c4(changed)))
                with self.assertRaises(ValueError) as exc:
                    native("mhl", "import", target / "data", result, "--allow-loss")
                self.assertNotIn("Manifest C4 mismatch", str(exc.exception))
                self.assertFalse(result.exists())

    def test_native_versions_match_reference_byte_for_byte(self):
        reference = load(KIT / "tools/reframe.py")
        fixture = (KIT / "examples/Single.ml").read_bytes()
        marker = (
            "parent\t" + reference.oml.fresh() + "\n"
            "x-org.example.note\t  東京 • Open Media List 0.3  \n"
            "parent\t" + reference.oml.fresh() + "\n"
        ).encode()
        records = (
            fixture[:-70].split(b"\n", 1)[1].replace(b"end\n", marker + b"end\n", 1)
        )
        for prior, target in itertools.product(("0.3", "0.4", "0.5"), repeat=2):
            with (
                self.subTest(prior=prior, target=target),
                tempfile.TemporaryDirectory() as folder,
            ):
                root = Path(folder)
                source = root / "source.ml"
                body = f"Open Media List {prior}\n".encode() + records
                source.write_bytes(
                    body + b"seal\t" + hashlib.sha256(body).hexdigest().encode() + b"\n"
                )
                first, second, back = (
                    root / "rust.ml",
                    root / "reference.ml",
                    root / "back.ml",
                )
                report = native(
                    "reframe", source, first, "--version", target, integrated=True
                )
                self.assertEqual(report, reference.reframe(source, second, target))
                self.assertEqual(first.read_bytes(), second.read_bytes())
                native("reframe", first, back, "--version", prior)
                self.assertEqual(back.read_bytes(), source.read_bytes())


def mhl_tests():
    reference = load(KIT / "mhl/convert.py")

    def convert(action, source, target):
        return native("mhl", action, source, target, "--allow-loss")["verifiedFiles"]

    reference.convert = convert
    with patch.dict(sys.modules, convert=reference):
        module = load(KIT / "mhl/test_convert.py")
    # The consent case directly invokes the Python CLI. Rust tests check
    # consent separately on the native executable.
    return (
        module.MHLTests(name)
        for name in unittest.defaultTestLoader.getTestCaseNames(module.MHLTests)
        if name != "test_loss_consent"
    )


def load_tests(loader, tests, pattern):
    for fmt in ("bagit", "rocrate"):
        tests.addTests(bridge_tests(fmt))
    tests.addTests(mhl_tests())
    return tests


if __name__ == "__main__":
    unittest.main()
