"""Self-contained regression tests. Run python3 legacy/test_convert.py from the release."""
from hashlib import sha256, sha512
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from uuid import UUID

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import convert
import export

native = convert.module("_native_for_tests", HERE.parent / "tools/oml.py")
META, PROFILE = "ro-crate-metadata.json", "open-media-list.html"
PROJECT, REV, PRIOR, ASSET, EDIT, MEDIA, LOCAL, REMOTE, HIST = (
    UUID(int=n, version=4).urn for n in range(9))
PATH = "data/cut.mlt"
FRAGMENT = "#file-" + MEDIA[9:]
BYTES = b"<mlt/>\r\n"
EXT = "oml:x-org.example.note"
TEXT = "  Édit " + FRAGMENT + "  "


BINARY = os.environ.get("OML_CONVERT_BIN")


def cli(action, *args):
    if BINARY:
        command = [BINARY, "legacy", action]
    else:
        script = "convert.py" if action == "import" else "export.py"
        command = [sys.executable, "-B", HERE / script]
    result = subprocess.run([*command, *args], capture_output=True, text=True,
                            check=False, timeout=30, env={"PATH": ""} if BINARY else None)
    if result.returncode == 1:
        raise ValueError(result.stderr)
    if result.returncode:
        raise AssertionError(result.stderr)
    return json.loads(result.stdout)


def import_package(source, target):
    return cli("import", source, target) if BINARY else convert.convert(source, target)


def export_package(source, target, version):
    if BINARY:
        return cli("export", source, target, "--version", version)
    return export.export(source, target, version)


def ref(key):
    return {"@id": key}


def fixture(version):
    """An embedded edit and a version-pinned external original."""
    raw = b"external"
    nodes = [
        {"@id": META, "@type": "CreativeWork", "about": ref("./"),
         "conformsTo": ref("https://w3id.org/ro/crate/1.3")},
        {"@id": PROFILE, "@type": ["CreativeWork", "Profile", "File"],
         "name": "Open Media List", "version": version, "encodingFormat": "text/html"},
        {"@id": "./", "@type": "Dataset", "name": "Demo", "description": "Test",
         "license": "Test only", "datePublished": "2021-01-01T00:00:00Z", "identifier": PROJECT,
         "conformsTo": ref(PROFILE), "oml:revision": REV, "oml:previous": [PRIOR],
         "oml:recovery": "Map shelf separately", "oml:assets": [ref(ASSET)],
         "hasPart": [ref(PATH), ref(FRAGMENT), ref(PROFILE)]},
        {"@id": ASSET, "@type": "oml:Asset", "name": "Cut",
         "oml:representations": [ref(PATH), ref(FRAGMENT)]},
        {"@id": PATH, "@type": "File", "identifier": EDIT, "name": "Edit", "localPath": PATH,
         "contentSize": str(len(BYTES)), "encodingFormat": "application/xml",
         "sha256": sha256(BYTES).hexdigest(), "oml:sha512": sha512(BYTES).hexdigest(),
         "oml:role": "edit", "oml:coverage": "complete", "oml:requires": [ref(FRAGMENT)],
         "oml:copies": [ref(LOCAL)]},
        {"@id": FRAGMENT, "@type": "File", "identifier": MEDIA, "name": "Movie",
         "localPath": "data/in.mov", "contentSize": str(len(raw)), "encodingFormat": "video/quicktime",
         "sha256": sha256(raw).hexdigest(), "oml:role": "original", "oml:copies": [ref(REMOTE)]},
        {"@id": LOCAL, "@type": "oml:Copy", "oml:store": "package", "oml:key": PATH},
        {"@id": REMOTE, "@type": "oml:Copy", "oml:store": "shelf", "oml:key": "in.mov",
         "oml:domain": "nas", "oml:objectVersion": "v2", "oml:events": [ref(HIST)]},
        {"@id": HIST, "@type": "oml:Observation", "oml:at": "2020-12-31T23:59:59Z",
         "oml:outcome": "missing", "oml:agent": "operator"},
    ]
    if version == "0.2":
        nodes[4].update({"oml:discovery": "scan", "oml:method": "test scanner"})
    for node in nodes[2:]:
        node[EXT] = TEXT
    return {"@context": ["https://w3id.org/ro/crate/1.3/context",
                         {"oml": f"https://example.org/open-media-list/{version}#"}],
            "@graph": nodes}


class Migration(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.src = Path(tmp.name) / "old"
        self.dst = Path(tmp.name) / "new"
        (self.src / "data").mkdir(parents=True)
        (self.src / PROFILE).write_text("<html>Profile</html>")
        (self.src / PATH).write_bytes(BYTES)
        self.write(fixture("0.2"))

    def write(self, doc):
        (self.src / META).write_text(json.dumps(doc), encoding="utf8")

    def test_supported_versions(self):
        for version in ("0.1", "0.2"):
            with self.subTest(version=version):
                doc = fixture(version)
                doc["@graph"].reverse()
                self.write(doc)
                before = (self.src / META).read_bytes()
                dest = self.dst.with_name(version)
                report = cli("import", self.src, dest)
                self.assertEqual(report["sourceVersion"], version)
                self.assertEqual(report["targetVersion"], "0.5")
                self.assertTrue((dest / "Project.ml").read_bytes().startswith(b"Open Media List 0.5\n"))
                self.assertEqual(report["sourceParents"], [PRIOR])
                self.assertEqual(report["externalUnchecked"], [REMOTE])
                self.assertEqual(report["retiredWithExtensions"], [LOCAL])
                self.assertEqual(before, (self.src / META).read_bytes())
                self.assertEqual({x.name for x in dest.iterdir()}, {"Project.ml", "data"})
                self.assertEqual((dest / PATH).read_bytes(), BYTES)
                graph = native.load(dest / "Project.ml")
                self.assertEqual(graph[PROJECT]["parent"], [REV])
                self.assertNotIn(graph[PROJECT]["revision"], {REV, PRIOR})
                self.assertEqual(graph[EDIT]["requires"], [MEDIA])
                self.assertEqual(graph[EDIT]["discovery"], "scan" if version == "0.2" else "unspecified")
                self.assertEqual(graph[REMOTE]["version"], "v2")
                self.assertEqual(graph[REMOTE]["domain"], "nas")
                self.assertEqual(graph[HIST]["outcome"], "missing")
                self.assertEqual(graph[HIST]["copy"], REMOTE)
                for key in (PROJECT, ASSET, EDIT, MEDIA, REMOTE, HIST):
                    self.assertEqual(graph[key][EXT[4:]], TEXT)
                self.assertNotIn(LOCAL, graph)
                cid, = report["verified"]
                self.assertEqual(graph[cid]["file"], EDIT)
                event, = [e for e in graph.values() if e.get("copy") == cid]
                self.assertEqual(event["outcome"], "verified")
                self.assertNotIn(EXT[4:], graph[cid])

    def test_reverse_roundtrip(self):
        # The edit has one active dependency and one inactive alternate.
        import_package(self.src, self.dst)
        source = self.dst / "Project.ml"
        g = native.load(source)
        alt = UUID(int=300, version=4).urn
        alt_copy = UUID(int=301, version=4).urn
        g[alt] = dict(g[MEDIA], id=alt, path="data/alt.mov")
        g[alt_copy] = dict(g[REMOTE], id=alt_copy, file=alt, key="alt.mov")
        g[EDIT]["alternative"] = [alt]
        source.write_bytes(native.encode(reversed(g.values())))
        for version in ("0.1", "0.2"):
            with self.subTest(version=version):
                legacy = self.dst.with_name("export-" + version)
                back = self.dst.with_name("back-" + version)
                report = cli("export", source, legacy, "--version", version)
                self.assertEqual(report["extendedEdits"], [EDIT])
                self.assertEqual(report["sourceVersion"], "0.5")
                self.assertEqual(report["targetVersion"], version)
                self.assertEqual(set(report["externalUnchecked"]), {REMOTE, alt_copy})
                self.assertEqual((legacy / PROFILE).read_bytes(),
                                 (HERE / "profiles" / (version + ".html")).read_bytes())
                doc = json.loads((legacy / META).read_bytes())
                nodes = {n["@id"]: n for n in doc["@graph"]}
                self.assertEqual(nodes["./"]["oml:previous"], [g[PROJECT]["revision"]])
                self.assertEqual(nodes[PATH]["oml:requires"], [ref(FRAGMENT)])
                self.assertEqual("oml:discovery" in nodes[PATH], version == "0.2")
                cid, = report["verified"]
                self.assertNotIn(cid, g)
                event, = nodes[cid]["oml:events"]
                self.assertEqual(nodes[event["@id"]]["oml:outcome"], "verified")
                self.assertEqual(nodes[HIST]["oml:outcome"], "missing")
                import_package(legacy, back)
                reopened = native.load(back / "Project.ml")
                self.assertEqual((back / PATH).read_bytes(), BYTES)
                self.assertEqual(reopened[PROJECT]["parent"], [report["revision"]])
                self.assertNotIn(cid, reopened)
                for key in (ASSET, EDIT, MEDIA, alt, alt_copy, REMOTE, HIST):
                    self.assertEqual(reopened[key], g[key])
                for k in g[PROJECT].keys() - {"parent", "revision", "published"}:
                    self.assertEqual(g[PROJECT][k], reopened[PROJECT][k])

    def test_original_native_export(self):
        import_package(self.src, self.dst)
        path = self.dst / "Project.ml"
        records = path.read_bytes()[:-70].split(b"\n", 1)[1]
        for prior in ("0.3", "0.4"):
            body = f"Open Media List {prior}\n".encode() + records
            raw = body + b"seal\t" + sha256(body).hexdigest().encode() + b"\n"
            path.write_bytes(raw)
            for version in ("0.1", "0.2"):
                with self.subTest(source=prior, target=version):
                    old = self.dst.with_name(f"old-{prior}-{version}")
                    report = export_package(path, old, version)
                    self.assertEqual(report["sourceVersion"], prior)
                    self.assertEqual(report["targetVersion"], version)
                    self.assertEqual(path.read_bytes(), raw)
                    back = self.dst.with_name(f"back-{prior}-{version}")
                    restored = import_package(old, back)
                    self.assertEqual(restored["targetVersion"], "0.5")
                    self.assertEqual((back / PATH).read_bytes(), BYTES)
                    self.assertEqual(native.load(back / "Project.ml")[EDIT], native.load(path)[EDIT])

    def test_reverse_refusal(self):
        import_package(self.src, self.dst)
        source = self.dst / "Project.ml"
        target = self.dst.with_name("blocked")
        g = native.load(source)
        g[EDIT][convert.EDIT_EXTENSION] = "unrelated application data"
        source.write_bytes(native.encode(g.values()))
        with self.assertRaisesRegex(ValueError, "RESERVED_EXTENSION"):
            export_package(source, target, "0.1")
        self.assertFalse(target.exists())
        del g[EDIT][convert.EDIT_EXTENSION]
        source.write_bytes(native.encode(g.values()))
        (self.dst / PATH).write_bytes(b"tampered")
        with self.assertRaisesRegex(ValueError, "MISMATCH"):
            export_package(source, target, "0.2")
        self.assertFalse(target.exists())

    def test_reserved_extension(self):
        for invalid in ("opaque text", '{"discovery":"scan"}', '{"requires":[]}',
                        '{"alternative":["bad ID"]}'):
            doc = fixture("0.2")
            doc["@graph"][4]["oml:" + convert.EDIT_EXTENSION] = invalid
            self.write(doc)
            self.rejected()

    def rejected(self):
        with self.assertRaises((ValueError, OSError)):
            import_package(self.src, self.dst)
        self.assertFalse(self.dst.exists())

    def test_lost_extension(self):
        for index in (0, 1):
            doc = fixture("0.2")
            doc["@graph"][index][EXT] = TEXT
            self.write(doc)
            self.rejected()

    def test_invalid_old_fields(self):
        doc = fixture("0.2")
        doc["@graph"][4].pop("oml:discovery")
        self.write(doc)
        self.rejected()
        doc = fixture("0.1")
        doc["@graph"][4]["oml:discovery"] = "manual"
        self.write(doc)
        self.rejected()

    def test_integrity(self):
        (self.src / PATH).write_bytes(b"tampered")
        self.rejected()
        (self.src / PATH).write_bytes(BYTES)
        doc = fixture("0.2")
        doc["@graph"][4]["oml:sha512"] = "0" * 128
        self.write(doc)
        self.rejected()

    def test_symlink(self):
        outside = self.dst.with_name("outside")
        (self.src / PATH).rename(outside)
        (self.src / PATH).symlink_to(outside)
        self.rejected()

    def test_destination(self):
        self.dst.mkdir()
        for path in (self.dst, self.src / "child"):
            with self.assertRaises((ValueError, OSError)):
                import_package(self.src, path)
        self.assertFalse(list(self.dst.iterdir()))
        self.assertFalse((self.src / "child").exists())


if __name__ == "__main__":
    unittest.main()
