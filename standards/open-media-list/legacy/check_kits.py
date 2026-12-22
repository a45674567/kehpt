"""Integration test. Use only trusted unpacked original release directories."""
import argparse
import json
import shutil
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

import convert
import export

native = convert.module("_comparison", convert.HERE.parent / "tools/oml.py")


def run(args, expected):
    result = subprocess.run(args, capture_output=True, text=True, encoding="utf-8")
    if result.returncode != expected:
        raise AssertionError((args, result.returncode, expected, result.stderr))
    return json.loads(result.stdout)


def durable(graph):
    local = {k for k, r in graph.items() if r.get("store") == "package"}
    return {key: {k: v for k, v in record.items() if k not in {"revision", "published", "parent"}}
            for key, record in graph.items() if key not in local and record.get("copy") not in local}


def check(source, version, kit, *, importer=convert.convert, exporter=export.export):
    g, source_version = native.load_versioned(source)
    inventory = native.inventory(g)
    with TemporaryDirectory() as tmp:
        dest = Path(tmp) / "legacy"
        restored = Path(tmp) / "roundtrip"
        report = exporter(source, dest, version)
        if (report["sourceVersion"], report["targetVersion"]) != (source_version, version):
            raise AssertionError("Wrong version in export receipt")
        python = [sys.executable, "-B", kit / "tools/oml.py"]
        run([*python, "validate", dest], 0)
        partial = not inventory["declaredCoverageComplete"]
        verify = run([*python, "verify", dest], 2 if partial or report["externalOnlyFiles"] else 0)
        if {v["copy"] for v in verify["verified"]} != set(report["verified"]):
            raise AssertionError("Verified instances changed")
        plan = run(["node", kit / "tools/read.mjs", dest], 2 if version == "0.2" and partial else 0)
        for name in ("selected", "totalBytes", "externalBytes", "projectId"):
            if plan[name] != inventory[name]:
                raise AssertionError((name, plan[name], inventory[name]))
        if importer(dest, restored)["targetVersion"] != "0.5":
            raise AssertionError("Wrong native target version")
        after = native.load(restored / "Project.ml")
        if durable(g) != durable(after):
            raise AssertionError("Changed logical records")
        print(version, source.relative_to(convert.HERE.parent), "pass", flush=True)


def check_import(source, *, importer=convert.convert):
    """Import a real early package, then check its embedded file contents."""
    with TemporaryDirectory() as tmp:
        dest = Path(tmp) / "converted"
        report = importer(source, dest)
        g, version = native.load_versioned(dest / "Project.ml")
        checked = native.process(g, None, {"package": dest})
        if version != "0.5" or version != report["targetVersion"]:
            raise AssertionError("Unexpected import version")
        if {c["copy"] for c in checked["verified"]} != set(report["verified"]):
            raise AssertionError("Imported copy verification differs")
        for row in checked["verified"]:
            path = row["path"]
            with native.opened(source, path) as before, native.opened(dest, path) as after:
                while True:
                    block = before.read(1024 * 1024)
                    if block != after.read(1024 * 1024):
                        raise AssertionError("Changed embedded file " + path)
                    if not block:
                        break
        print(source, report["sourceVersion"], "->", version, "import pass", flush=True)
        return len(checked["verified"])


def check_native(source, source_version, target_version, kit, *, switch=None):
    """Compare the converted manifest with its target release's original readers."""
    g, version = native.load_versioned(source)
    if version != source_version:
        raise AssertionError((source, version, source_version))
    inventory = native.inventory(g)
    with TemporaryDirectory() as tmp:
        folder = Path(tmp)
        # Work on a disposable fixture replica. Never modify either release.
        original = folder / "input.ml"
        shutil.copyfile(source, original)
        for record in g.values():
            if record.get("store") == "package":
                dest = folder / record["key"]
                dest.parent.mkdir(parents=True, exist_ok=True)
                with native.opened(source.parent, record["key"]) as src, dest.open("xb") as out:
                    shutil.copyfileobj(src, out)
        other = folder / "other.ml"
        restored = folder / "back.ml"
        if switch is None:
            switch = [sys.executable, "-B", "-S", convert.HERE.parent / "tools/reframe.py"]
        receipt = run([*switch, original, other, "--version", target_version], 0)
        if (receipt["sourceVersion"], receipt["targetVersion"]) != (source_version, target_version):
            raise AssertionError("Wrong version in conversion receipt")
        run([*switch, other, restored, "--version", source_version], 0)
        if restored.read_bytes() != source.read_bytes() or native.load_versioned(other) != (g, target_version):
            raise AssertionError("Changed native record bytes or graph")
        python = [sys.executable, "-B", "-S", kit / "tools/oml.py"]
        run([*python, "validate", other], 0)
        partial = not inventory["declaredCoverageComplete"]
        expected = {c["id"] for c in g.values() if c.get("store") == "package"}
        verify = run([*python, "verify", other], 2 if partial or len(expected) < len(inventory["files"]) else 0)
        if {v["copy"] for v in verify["verified"]} != expected:
            raise AssertionError("Wrong native copy verification")
        plan = run(["node", kit / "node/read.mjs", other], 2 if partial else 0)
        for name in ("selected", "totalBytes", "externalBytes", "projectId", "revision"):
            if plan[name] != inventory[name]:
                raise AssertionError((name, plan[name], inventory[name]))
        print(source, source_version, "->", target_version, "->", source_version, "pass", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kit01", type=Path)
    parser.add_argument("kit02", type=Path)
    parser.add_argument("kit03", type=Path, nargs="?", help="also test original 0.3 readers")
    parser.add_argument("kit04", type=Path, nargs="?", help="also test original 0.4 readers")
    args = parser.parse_args()
    counts = dict(legacyImports=0, importedPayloads=0, legacyRoundTrips=0, nativeRoundTrips=0)
    for version, kit in (("0.1", args.kit01), ("0.2", args.kit02)):
        for doc in sorted((kit / "examples").rglob("ro-crate-metadata.json")):
            counts["importedPayloads"] += check_import(doc.parent)
            counts["legacyImports"] += 1
        for source in sorted((convert.HERE.parent / "examples").rglob("*.ml")):
            check(source, version, kit)
            counts["legacyRoundTrips"] += 1
    releases = {"0.3": args.kit03, "0.4": args.kit04, "0.5": convert.HERE.parent}
    for version, release in releases.items():
        if not release:
            continue
        for source in sorted((release / "examples").rglob("*.ml")):
            for target, kit in releases.items():
                if kit and target != version:
                    check_native(source, version, target, kit)
                    counts["nativeRoundTrips"] += 1
    print(json.dumps(counts))
