"""Verify the kit's sparse boundary fixture with the standalone Rust executable."""
import argparse
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from unittest.mock import patch

from test_conversion import BINARY, KIT, load


def exercise(folder, size):
    reference = load(KIT / "tests/large_stream.py")

    def verify(graph, selection, stores):
        if selection is not None:
            raise ValueError("Expected full verification")
        cmd = [BINARY, "verify", folder / "stream.ml", "--store", f"scratch={stores['scratch']}"]
        result = subprocess.run(cmd, text=True, env={"PATH": ""}, timeout=600, capture_output=True)
        if result.returncode == 0:
            return json.loads(result.stdout)
        if result.returncode == 1:
            report = json.loads(result.stderr)
            if report["copies"][0]["outcome"] == "mismatch":
                raise reference.oml.Invalid(report["error"])
        raise AssertionError((result.returncode, result.stdout, result.stderr))

    with patch.object(reference.oml, "process", verify):
        return reference.exercise(folder, size)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--50gb", dest="full", action="store_true",
                        help="Read a 50,000,000,000-byte sparse file twice")
    args = parser.parse_args()
    with TemporaryDirectory() as temp:
        print(json.dumps(exercise(Path(temp), 50_000_000_000 if args.full else 8_000_000), indent=2))
