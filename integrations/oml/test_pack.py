"""Cross-check standalone Rust authoring and recovery against the OML kit."""
import json
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from test_conversion import BINARY, KEHPT, KIT, SOURCE, load

DATA = SOURCE.parent / "data"
CORPUS = KIT / "conformance"
CUT = "data/cut.otio"
sys.path.insert(0, str(KIT / "tools"))
import oml
import pack


def invoke(args, *, cwd=None):
    p = subprocess.run(args, cwd=cwd, env={"PATH": ""}, text=True,
                       capture_output=True, timeout=30)
    if p.returncode not in (0, 1, 2):
        raise AssertionError((args, p.returncode, p.stderr))
    return p


def cli(*args, code=0, cwd=None, integrated=False):
    prefix = [KEHPT, "oml", "convert"] if integrated else [BINARY]
    p = invoke([*prefix, *args], cwd=cwd)
    if p.returncode != code:
        raise AssertionError((args, p.returncode, p.stdout[:900], p.stderr[:900]))
    return json.loads(p.stderr if code == 1 else p.stdout)


def corpus_cases(tests):
    suite = json.loads((CORPUS / "cases.json").read_text())
    faults = json.loads((CORPUS / "faults.json").read_text())
    fixtures = {c["id"]: c["file"] for c in suite["cases"]}
    runner = load(CORPUS / "run.py")

    def manifest(case):
        path = CORPUS / case["file"]
        if not path.is_file():
            raise AssertionError(path)
        result = cli("validate", path, code=0 if case["valid"] else 1)
        if not case["valid"]:
            if not result["error"]:
                raise AssertionError("Missing diagnostic")
            return
        args = ["--select", case["select"]] if case["select"] else []
        result = cli("plan", path, *args,
                     code=0 if case["plan"]["declaredCoverageComplete"] else 2)
        for key, value in case["plan"].items():
            if result[key] != value:
                raise AssertionError((case["id"], key, result[key], value))

    def rust_main(receipt):
        # Reuse the kit's unmodified mutations, file snapshots and assertions.
        p = invoke([BINARY, *sys.argv[1:]])
        if p.returncode == 1:
            report = json.loads(p.stderr)
            receipt.update(report)
            raise ValueError(report["error"])
        print(p.stdout)
        return p.returncode

    def fault(case):
        with TemporaryDirectory() as tmp, patch.object(runner.oml, "main", rust_main):
            runner.fault(case, faults, Path(tmp), fixtures)

    for kind, cases, function in [("manifest", suite, manifest), ("fault", faults, fault)]:
        for case in cases["cases"]:
            if kind == "fault" and case["id"] in {"interrupt", "damaged-stage"}:
                # Native writer injection lives in src/native/transfer.rs.
                continue
            tests.addTest(unittest.FunctionTestCase(
                lambda c=case, f=function: f(c), description=kind + " " + case["id"]
            ))


def load_tests(loader, tests, pattern):
    corpus_cases(tests)
    suite = load(KIT / "tests/test_native.py")

    def dispatch(cmd, *args, code=0):
        prefix = [] if cmd == "oml" else [cmd]
        return cli(*prefix, *args, code=code)

    suite.cli = dispatch
    for name in ("test_detach_and_rebuild", "test_mapping", "test_failure_receipt",
                 "test_independent_writer", "test_missing_optional_alternative",
                 "test_ambiguous_choice"):
        tests.addTest(suite.Native(name))
    standalone = load(KIT / "tests/test_offline.py")
    standalone.plain_cli = lambda folder, *args, code=0: cli(*args, cwd=folder, code=code)
    tests.addTests(loader.loadTestsFromModule(standalone))
    return tests


class Exchange(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.work = Path(tmp.name)

    def test_python_and_rust_interchange(self):
        for rust_first in [True, False]:
            base = self.work / str(rust_first)
            base.mkdir()
            detached, rebuilt = base / "offline", base / "rebuilt"

            def run(rust, *args):
                if rust:
                    return cli("pack", *args, integrated=True)
                p = subprocess.run([sys.executable, "-B", "-S", KIT / "tools/pack.py", *args],
                                   check=True, capture_output=True, timeout=30)
                return json.loads(p.stdout)

            out = run(rust_first, "detach", SOURCE, detached)
            self.assertEqual(len(out["storedChecks"]), 9)
            child = detached / "Project.ml"
            cli("validate", child, "--parent", SOURCE, integrated=True)
            result = run(not rust_first, "embed", child, rebuilt, "--store", f"media={DATA}")
            self.assertEqual(len(result["verified"]), 9)
            self.assertEqual(len(result["storedChecks"]), 9)
            after = rebuilt / "Project.ml"
            before, middle, final = map(oml.load, [SOURCE, child, after])
            oml.relink(before, middle)
            oml.relink(middle, final)
            cli("validate", after, "--parent", child)
            self.assertIn("PARENT", cli("validate", after, "--parent", SOURCE, code=1)["error"])
            plan = cli("plan", after)
            self.assertEqual(plan.pop("formatVersion"), "0.5")
            self.assertEqual(plan, oml.inventory(final))
            self.assertEqual(plan["externalBytes"], "0")
            for path in DATA.rglob("*"):
                if path.is_file():
                    self.assertEqual(path.read_bytes(), (rebuilt / "data" / path.relative_to(DATA)).read_bytes())

    def test_three_readers_select_the_same_photo_and_companions(self):
        shoot, target = self.work / "shoot", self.work / "pkg"
        (shoot / ".greycard").mkdir(parents=True)
        for name in ("a.CR3", "a.jpg", "a.xmp", ".greycard/a.CR3.gcd",
                     "a.CR3.gcd.other", "a.jpg.gcd", "orphan.gcd"):
            (shoot / name).write_bytes(name.encode())
        cli("pack", "inventory", shoot, target, "--photo-sidecars", integrated=True)
        manifest = target / "Project.ml"
        graph = oml.load(manifest)
        for photo, count in (("data/a.CR3", 4), ("data/a.jpg", 3)):
            with self.subTest(photo=photo):
                rust = cli("plan", manifest, "--select", photo)
                self.assertEqual(rust.pop("formatVersion"), "0.5")
                self.assertEqual(len(rust["selected"]), count)
                self.assertEqual(rust, oml.inventory(graph, photo))
                node = json.loads(subprocess.check_output(
                    ["node", KIT / "node/read.mjs", manifest, photo], timeout=30))
                self.assertEqual(node, {k: rust[k] for k in node})

    def test_remaps_match_python_for_case_and_prefix_conflicts(self):
        folder = self.work / "input"
        paths = ["A", "a/image.jpg", "CARD/source.tif", "card", "c.mov", "C.mov",
                 "東京.mov", "space here.wav", "NUL.wav", "_mapped/keep.txt", ".hidden"]
        for name in paths:
            f = folder / name
            f.parent.mkdir(parents=True, exist_ok=True)
            f.write_bytes(name.encode())
        target = self.work / "output"
        report = cli("pack", "inventory", folder, target, "--terms", "Rights retained")
        graph = oml.load(target / "Project.ml")
        expected = pack.map_names(paths)
        self.assertEqual(report["mappedNames"], sum("data/" + n != p for n, p in expected.items()))
        actual = {f["name"]: f["path"] for f in graph.values() if f["kind"] == "file"}
        self.assertEqual(actual, expected)
        self.assertEqual(len(cli("verify", target / "Project.ml")["verified"]), len(paths))
        for name, path in actual.items():
            self.assertEqual((target / path).read_bytes(), name.encode())

    def test_audit_halts_on_omitted_dependency(self):
        copy = self.work / "in"
        shutil.copytree(SOURCE.parent, copy)
        manifest = copy / SOURCE.name
        graph = oml.load(manifest)
        cut = next(r for r in graph.values() if r.get("path") == CUT)
        cut["requires"] = [i for i in cut["requires"] if graph[i]["path"] != "data/sound/tone.wav"]
        manifest.write_bytes(oml.encode(graph.values()))
        target = self.work / "restored"
        result = cli("recover", manifest, "--select", CUT, "--out", target,
                     "--audit", "--paired-xml", code=1)
        self.assertEqual(result["audit"]["undeclared"], ["data/sound/tone.wav"])
        self.assertFalse(target.exists())

    def test_moved_media_and_standalone_executable_only(self):
        recipient = self.work / "recipient"
        recipient.mkdir()
        binary = recipient / "oml-convert"
        shutil.copy2(BINARY, binary)
        with TemporaryDirectory() as source:
            original = Path(source) / "project"
            shutil.copytree(SOURCE.parent, original)
            detached = self.work / "detached"
            cli("pack", "detach", original / "Project.ml", detached)
            shutil.copyfile(detached / "Project.ml", recipient / "cut.ml")
            shutil.copytree(original / "data", recipient / "remounted")
        self.assertFalse(original.exists())
        self.assertEqual({p.name for p in recipient.iterdir()}, {"remounted", "cut.ml", "oml-convert"})
        result = invoke([binary, "recover", "cut.ml", "--out", "back", "--select", CUT,
                         "--store", "media=remounted", "--audit", "--paired-xml"], cwd=recipient)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(json.loads(result.stdout)["audit"]["ok"])
        actual = {f.relative_to(recipient / "back").as_posix(): f.read_bytes()
                  for f in (recipient / "back").rglob("*") if f.is_file()}
        expected = {path: (SOURCE.parent / path).read_bytes() for path in
                    ("data/B/C0001.MP4", "data/B/C0001.XML", CUT, "data/sound/tone.wav")}
        self.assertEqual(actual, expected)

    def test_no_fallback_after_local_damage(self):
        folder = self.work / "copy"
        shutil.copytree(SOURCE.parent, folder)
        (folder / "data/B/C0001.MP4").write_bytes(b"bad")
        target = self.work / "out"
        report = cli("pack", "embed", folder / SOURCE.name, target, "--store", f"shelf={DATA}", code=1)
        copies = {c["store"]: c["outcome"] for c in report["copies"] if c["path"] == "data/B/C0001.MP4"}
        self.assertEqual(copies, {"package": "mismatch", "shelf": "unchecked"})
        self.assertFalse(target.exists())

    def test_changed_copy_version_and_lost_extension_are_rejected(self):
        for action in ("version", "extension"):
            graph = oml.load(SOURCE)
            project = next(r for r in graph.values() if r["kind"] == "project")
            project.update(parent=[project["revision"]], revision=oml.fresh())
            if action == "version":
                record = next(r for r in graph.values() if r.get("store") == "shelf")
                record["version"] = "replacement"
            else:
                del project["x-org.example.department"]
            path = self.work / "changed.ml"
            path.write_bytes(oml.encode(graph.values()))
            cli("validate", path)
            expected = "REUSE" if action == "version" else "EXTENSION"
            self.assertIn(expected, cli("validate", path, "--parent", SOURCE, code=1)["error"])


if __name__ == "__main__":
    unittest.main()
