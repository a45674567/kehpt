"""Offline receiver example. Pass a new output folder outside this kit."""

import argparse
import json
from pathlib import Path

from oml_sdk import MediaList

ROOT = Path(__file__).resolve().parent


def recover_cut(output):
    cut = "data/cut.otio"
    package = MediaList(
        ROOT / "examples/Two-Cards.ml",
        stores={"media": ROOT / "examples/complete/data"},
    )
    plan = package.plan(cut)
    check = package.verify(cut)
    if not check["ready"]:
        raise ValueError("Unresolved selection. Review copies and edit coverage")
    receipt = package.restore(output, select=cut, audit_edit=True, paired_xml=True)
    return {
        "formatVersion": package.version,
        "selected": receipt["selected"],
        "bytes": plan["totalBytes"],
        "verified": len(check["verified"]),
        "readBack": len(receipt["staged"]),
        "audit": receipt["audit"]["ok"],
        "editor": receipt["editor"],
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        print(json.dumps(recover_cut(args.output), indent=2))
    except (OSError, ValueError) as error:
        parser.error(str(error))
