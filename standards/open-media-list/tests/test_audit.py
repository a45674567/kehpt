"""Exercise audits against ordinary folders and deliberately incomplete, valid manifests."""
import json
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from tools import oml
from tools.audit import audit

SOURCE = ROOT / "examples/complete"
CUT = "data/cut.otio"
VIDEO = "data/B/C0001.MP4"
SIDE = "data/B/C0001.XML"
TONE = "data/sound/tone.wav"


class AuditTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name)
        for name in (CUT, VIDEO, SIDE, TONE):
            path = self.folder / name
            path.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(SOURCE / name, path)
        self.edit = self.folder / CUT
        self.document = json.loads(self.edit.read_text())
        self.clip = self.document["tracks"]["children"][0]["children"][0]

    def changed(self, **options):
        self.edit.write_text(json.dumps(self.document))
        return audit(self.folder, CUT, **options)

    def test_plain_folder_and_cli(self):
        self.assertFalse((self.folder / "Project.ml").exists())
        for code in (0, 1):
            if code:
                (self.folder / TONE).unlink()
            p = subprocess.run([sys.executable, "-B", ROOT / "tools/audit.py", self.folder,
                                "--select", CUT, "--paired-xml"], capture_output=True, timeout=20)
            self.assertEqual(p.returncode, code, p.stderr)
            report = json.loads(p.stdout)
            self.assertEqual(report["required"], sorted([CUT, VIDEO, TONE, SIDE]))
            self.assertEqual(report["ok"], code == 0)
            self.assertEqual(report["missing"], [TONE] if code else [])

    def test_resealed_graph_can_silently_omit_any_or_both_dependencies(self):
        for index, omitted in enumerate(([TONE], [SIDE], [TONE, SIDE])):
            with self.subTest(omitted=omitted):
                graph = oml.load(SOURCE / "Project.ml")
                for row in graph.values():
                    if "requires" in row:
                        keep = [i for i in row.pop("requires") if graph[i]["path"] not in omitted]
                        if keep:
                            row["requires"] = keep
                manifest = self.folder / "changed.ml"
                manifest.write_bytes(oml.encode(graph.values()))
                graph = oml.load(manifest)
                plan = oml.inventory(graph, CUT)
                self.assertTrue(plan["declaredCoverageComplete"])
                stage = self.folder / f"stage-{index}"
                stage.mkdir()
                receipt = oml.process(graph, CUT, {"package": SOURCE}, output=stage)
                self.assertFalse(receipt["unresolved"] or receipt["notChecked"])
                declared = [f["localPath"] for f in plan["files"]]
                report = audit(stage, CUT, paired_xml=True, declared=declared)
                self.assertFalse(report["ok"])
                self.assertEqual(report["missing"], sorted(omitted))
                self.assertEqual(report["undeclared"], sorted(omitted))
                # A coincidental local copy cannot fix the missing graph edge.
                report = audit(self.folder, CUT, paired_xml=True, declared=declared)
                self.assertFalse(report["ok"] or report["missing"])
                self.assertEqual(report["undeclared"], sorted(omitted))

    def test_native_audit_blocks_publication_on_omission(self):
        graph = oml.load(SOURCE / "Project.ml")
        cut = next(r for r in graph.values() if r.get("path") == CUT)
        project = self.folder / "Project.ml"
        for omit in (False, True):
            if omit:
                cut["requires"] = [i for i in cut["requires"] if graph[i]["path"] != TONE]
            project.write_bytes(oml.encode(graph.values()))
            out = self.folder / ("refused" if omit else "accepted")
            p = subprocess.run([sys.executable, "-B", ROOT / "tools/oml.py", "recover", project,
                                "--select", CUT, "--out", out, "--audit", "--paired-xml"],
                               capture_output=True, timeout=30)
            self.assertEqual(p.returncode, int(omit), p.stderr)
            report = json.loads(p.stderr if omit else p.stdout)["audit"]
            self.assertEqual(report["ok"], not omit)
            self.assertEqual(report["missing"], [TONE] if omit else [])
            self.assertEqual(out.exists(), not omit)

    def test_sidecar_is_explicit(self):
        (self.folder / SIDE).rename(self.folder / "data/B/other.XML")
        self.assertTrue(audit(self.folder, CUT)["ok"])
        report = audit(self.folder, CUT, paired_xml=True)
        self.assertFalse(report["ok"])
        self.assertEqual(report["missing"], [SIDE])

    def test_inactive_missing_alternate_then_manual_switch(self):
        self.clip["media_references"]["other"] = {
            "OTIO_SCHEMA": "ExternalReference.1", "target_url": "A/C0001.MP4"}
        report = self.changed(paired_xml=True)
        self.assertTrue(report["ok"])
        self.assertEqual(report["alternatives"], ["data/A/C0001.MP4"])
        self.clip["active_media_reference_key"] = "other"
        report = self.changed(paired_xml=True)
        self.assertFalse(report["ok"])
        self.assertEqual(report["alternatives"], [VIDEO])
        self.assertEqual(report["missing"], ["data/A/C0001.MP4", "data/A/C0001.XML"])

    def test_unknown_key_never_selects_fallback(self):
        self.clip["active_media_reference_key"] = "unknown"
        report = self.changed()
        self.assertFalse(report["ok"])
        self.assertTrue(report["issues"])
        self.assertEqual(report["alternatives"], [VIDEO])
        self.assertNotIn(VIDEO, report["required"])

    def test_reject_links_and_empty_files(self):
        path = self.folder / TONE
        path.unlink()
        path.symlink_to(SOURCE / TONE)
        self.assertEqual(audit(self.folder, CUT)["invalid"], [TONE])
        path.unlink()
        path.touch()
        self.assertEqual(audit(self.folder, CUT)["invalid"], [TONE])
        self.edit.unlink()
        self.edit.symlink_to(SOURCE / CUT)
        self.assertEqual(audit(self.folder, CUT)["invalid"], [CUT])

    def test_nested_relative_edit(self):
        (self.folder / "data").rename(self.folder / "scene")
        (self.folder / "data").mkdir()
        (self.folder / "scene").rename(self.folder / "data/scene")
        report = audit(self.folder, "data/scene/cut.otio", paired_xml=True)
        self.assertTrue(report["ok"])
        self.assertIn("data/scene/B/C0001.XML", report["required"])

    def test_unsupported_active_targets_fail_without_echoing_external_paths(self):
        for value in ("../private.wav", "/private.wav", "https://private/tone.wav", "clip.unsupported"):
            self.clip["media_references"]["DEFAULT_MEDIA"]["target_url"] = value
            report = self.changed()
            self.assertFalse(report["ok"])
            self.assertTrue(report["issues"])
            self.assertNotIn("private", json.dumps(report))

    def test_unknown_structures_and_malformed_edits_fail_closed(self):
        self.clip["effects"] = [{"OTIO_SCHEMA": "Effect.1"}]
        self.assertFalse(self.changed()["ok"])
        self.edit.write_bytes(b'{"bad":1,"bad":2}')
        self.assertFalse(audit(self.folder, CUT)["ok"])
        self.assertFalse(audit(self.folder, "data/../cut.otio")["ok"])
        self.assertFalse(audit(self.folder, "data/cut.mlt")["ok"])


if __name__ == "__main__":
    unittest.main()
