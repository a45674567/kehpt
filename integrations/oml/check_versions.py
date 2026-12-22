"""Test the Rust converter using trusted, unpacked original readers."""

import argparse
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "standards/open-media-list/legacy"))
from check_kits import check, check_import, check_native


def legacy(binary, folder, version):
    def run(*args):
        proc = subprocess.run(
            [binary, "legacy", *args],
            check=True,
            stdout=subprocess.PIPE,
            text=True,
            env={"PATH": ""},
            timeout=60,
        )
        return json.loads(proc.stdout)

    def importer(source, dest):
        return run("import", source, dest)

    def exporter(source, dest, target):
        return run("export", source, dest, "--version", target)

    originals = sorted((folder / "examples").rglob("ro-crate-metadata.json"))
    if not originals:
        raise SystemExit(f"No legacy fixtures in {folder}")
    payloads = sum(check_import(p.parent, importer=importer) for p in originals)
    native = sorted((ROOT / "standards/open-media-list/examples").rglob("*.ml"))
    for source in native:
        check(source, version, folder, importer=importer, exporter=exporter)
        # Omit one override at a time to exercise the original Python bridge.
        check(source, version, folder, importer=importer)
        check(source, version, folder, exporter=exporter)
    return {
        "imports": len(originals),
        "verifiedFiles": payloads,
        "roundTrips": len(native),
        "pythonToRust": len(native),
        "rustToPython": len(native),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "binary", type=Path, help="Path to the built oml-convert executable"
    )
    for v in ("03", "04", "05"):
        parser.add_argument("kit" + v, type=Path)
    parser.add_argument("--kit01", type=Path, help="Also run the 0.1 package reader")
    parser.add_argument("--kit02", type=Path, help="Also run the 0.2 package reader")
    args = parser.parse_args()
    readers = {"0.3": args.kit03, "0.4": args.kit04, "0.5": args.kit05}
    switch = [args.binary.resolve(strict=True), "reframe"]
    counts = {}
    for prior, folder in readers.items():
        fixtures = sorted((folder / "examples").rglob("*.ml"))
        if not fixtures:
            raise SystemExit(f"No sample lists in {folder / 'examples'}")
        for target, kit in readers.items():
            if prior == target:
                continue
            for source in fixtures:
                check_native(source, prior, target, kit, switch=switch)
            counts[f"{prior} to {target}"] = len(fixtures)
    report = {"pairs": counts, "nativeRoundTrips": sum(counts.values())}
    for version, folder in (("0.1", args.kit01), ("0.2", args.kit02)):
        if folder:
            report[version] = legacy(switch[0], folder, version)
    print(json.dumps(report))


if __name__ == "__main__":
    main()
