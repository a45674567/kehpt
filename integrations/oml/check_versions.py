"""Test the Rust converter using trusted, unpacked 0.3, 0.4 and 0.5 readers."""

import argparse
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "standards/open-media-list/legacy"))
from check_kits import check_native


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "binary", type=Path, help="Path to the built oml-convert executable"
    )
    for v in ("03", "04", "05"):
        parser.add_argument("kit" + v, type=Path)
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
    print(json.dumps({"pairs": counts, "nativeRoundTrips": sum(counts.values())}))


if __name__ == "__main__":
    main()
