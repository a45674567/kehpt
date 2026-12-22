"""Run the kit's timeline scenarios against installed Rust commands offline."""
from hashlib import sha256
import json
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory
import unittest

from test_conversion import BINARY, KEHPT, KIT, SOURCE, load
from tools import oml
from tools.audit import audit as reference_audit

DATA = SOURCE.parent / "data"
CUT = "data/cut.otio"
TONE = "data/sound/tone.wav"
XML = "data/B/C0001.XML"


def invoke(*args):
    return subprocess.run(
        args, text=True, capture_output=True, env={"PATH": ""}, timeout=30
    )


def checked(*args, code=0):
    p = invoke(*args)
    if p.returncode != code:
        raise AssertionError((args, p.returncode, p.stdout[:800], p.stderr[:800]))
    return json.loads(p.stdout)


def scanner(fmt, reference):
    def scan(raw):
        with TemporaryDirectory() as folder:
            path = Path(folder) / ("cut." + fmt)
            path.write_bytes(raw)
            p = invoke(BINARY, "scan", path)
        try:
            expected = reference(raw)
        except ValueError:
            if p.returncode != 1:
                raise AssertionError(("Expected rejection", p.returncode, p.stderr))
            raise ValueError(p.stderr) from None
        if p.returncode != (2 if expected["issues"] else 0):
            raise AssertionError((p.returncode, p.stderr, expected))
        result = json.loads(p.stdout)
        if result != expected:
            raise AssertionError((result, expected))
        return result

    return scan


def audit(folder, edit, *, paired_xml=False):
    expected = reference_audit(folder, edit, paired_xml=paired_xml)
    flags = ["--paired-xml"] if paired_xml else []
    result = checked(BINARY, "audit", folder, "--select", edit, *flags,
                     code=int(not expected["ok"]))
    if result != expected:
        raise AssertionError((result, expected))
    return result


def load_tests(loader, tests, pattern):
    for fmt in ("otio", "mlt"):
        suite = load(KIT / "tests" / f"test_{fmt}.py")
        suite.scan = scanner(fmt, suite.scan)
        tests.addTests(loader.loadTestsFromModule(suite))
    suite = load(KIT / "tests/test_audit.py")
    suite.audit = audit
    # CLI and declared-set checks below run the actual Rust tools.
    tests.addTests(
        suite.AuditTests(name) for name in loader.getTestCaseNames(suite.AuditTests)
        if name not in ("test_plain_folder_and_cli",
                        "test_native_audit_blocks_publication_on_omission",
                        "test_resealed_graph_can_silently_omit_any_or_both_dependencies")
    )
    native = load(KIT / "tests/test_native.py")
    reference = native.cli

    def cli(name, *args, code=0):
        if name == "discover":
            return checked(BINARY, name, *args, code=code)
        return reference(name, *args, code=code)

    native.cli = cli
    tests.addTests(native.Native(case) for case in
                   ("test_missing_optional_alternative", "test_ambiguous_choice"))
    return tests


class Handover(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.work = Path(tmp.name)

    def test_discover_independent_inventory_recovery_and_resume(self):
        for fmt in ("otio", "mlt"):
            edit = "cut." + fmt
            pair = self.work / fmt
            report = checked(KEHPT, "oml", "convert", "discover", DATA / edit, pair,
                             "--name", "Demo", "--terms", "Test only", "--paired-xml")
            self.assertEqual(report["coverage"], "complete")
            self.assertEqual(report["verifiedFiles"], 4)
            child = pair / "offline/Project.ml"
            folder = pair / "complete"
            before, after = oml.load(folder / "Project.ml"), oml.load(child)
            oml.relink(before, after)
            self.assertEqual(report["offlinePlan"], oml.inventory(after, "data/" + edit))
            for g in [before, after]:
                project = next(r for r in g.values() if r["kind"] == "project")
                self.assertEqual((project["name"], project["license"]), ("Demo", "Test only"))
            result = oml.process(after, None, {"package": child.parent, "shelf": folder / "data"})
            self.assertEqual(len(result["verified"]), 4)
            self.assertEqual(list((child.parent / "data").iterdir()), [child.parent / "data" / edit])
            target = self.work / ("restored-" + fmt)
            cmd = [KEHPT, "oml", "restore", child, target, "--select", "data/" + edit,
                   "--store", "shelf=" + str(folder / "data")]
            if fmt == "otio":
                cmd.extend(["--audit", "--paired-xml"])
            plan = checked(*cmd, "--dry-run")
            self.assertFalse(target.exists())
            result = checked(*cmd, "--expect", plan["planToken"])
            if fmt == "otio":
                self.assertTrue(result["audit"]["ok"])
                self.assertTrue(checked(*cmd, "--resume", "--reuse-verified")["audit"]["ok"])
            for name in ("B/C0001.MP4", "B/C0001.XML", "sound/tone.wav", edit):
                self.assertEqual((target / "data" / name).read_bytes(), (DATA / name).read_bytes())
            self.assertFalse((target / "data/A").exists())

    def test_omitted_dependency_fails_audit_even_with_local_file(self):
        for i, omitted in enumerate(([TONE], [XML], [TONE, XML])):
            g = oml.load(SOURCE)
            for item in g.values():
                if "requires" in item:
                    keep = [k for k in item.pop("requires") if g[k]["path"] not in omitted]
                    if keep:
                        item["requires"] = keep
            draft = self.work / "cut.ml"
            draft.write_bytes(oml.encode(g.values()))
            self.assertTrue(oml.inventory(oml.load(draft), CUT)["declaredCoverageComplete"])
            r = checked(BINARY, "audit", SOURCE.parent, "--select", CUT, "--list", draft,
                        "--paired-xml", code=1)
            self.assertFalse(r["missing"])
            self.assertEqual(r["undeclared"], sorted(omitted))
            target = self.work / str(i)
            cmd = [KEHPT, "oml", "restore", draft, target, "--select", CUT,
                   "--relink", DATA, "--audit", "--paired-xml"]
            for flags in ([], ["--dry-run"]):
                p = invoke(*cmd, *flags)
                self.assertEqual(p.returncode, 1)
                self.assertIn("OTIO audit blocked", p.stderr)
                self.assertFalse(target.exists())

    def test_sidecar_policy_is_bound_to_plan(self):
        target = self.work / "restored"
        cmd = [KEHPT, "oml", "restore", SOURCE, target, "--select", CUT, "--audit"]
        plan = checked(*cmd, "--dry-run")
        p = invoke(*cmd, "--paired-xml", "--expect", plan["planToken"])
        self.assertIn("Transfer plan changed", p.stderr)
        self.assertFalse(target.exists())

    def test_blender_report_is_local_bound_and_redacted(self):
        src = self.work / "source"
        src.mkdir()
        edit = src / "test.blend"
        edit.write_bytes(b"synthetic opaque bytes")
        (src / "a.wav").write_bytes(b"sample")
        report = self.work / "report.json"
        scan = dict(refs=["a.wav", "a.wav", "../private.mov"], issues=["PRIVATE"],
                    sha256=sha256(edit.read_bytes()).hexdigest())
        report.write_text(json.dumps(scan))
        output = self.work / "project"
        cmd = [BINARY, "discover", edit, output, "--blender-report", report]
        receipt = checked(*cmd, code=2)
        self.assertEqual(receipt["coverage"], "partial")
        self.assertEqual(receipt["verifiedFiles"], 2)
        self.assertNotIn("private", json.dumps(receipt).lower())
        edit.write_bytes(b"different")
        cmd[3] = self.work / "refused"
        self.assertEqual(invoke(*cmd).returncode, 1)
        self.assertFalse(cmd[3].exists())

    def test_sidecar_unavailable_or_nonregular(self):
        src = self.work / "src"
        shutil.copytree(DATA, src)
        sidecar = src / "B/C0001.XML"
        sidecar.unlink()
        out = self.work / "out"
        cmd = [BINARY, "discover", src / "cut.otio", out, "--paired-xml"]
        receipt = checked(*cmd, code=2)
        self.assertIn("Required XML sidecar missing", receipt["offlinePlan"]["unresolved"])
        self.assertFalse(audit(out / "complete", CUT, paired_xml=True)["ok"])
        sidecar.symlink_to(DATA / "B/C0001.XML")
        cmd[3] = self.work / "unsafe"
        self.assertEqual(invoke(*cmd).returncode, 1)
        self.assertFalse(cmd[3].exists())


if __name__ == "__main__":
    unittest.main()
