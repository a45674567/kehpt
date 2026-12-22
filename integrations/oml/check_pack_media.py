"""Run the photography, editorial and archive rehearsals using Rust recovery."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from test_conversion import KIT, load
from test_pack import cli
from adapters import mlt

runner = load(KIT / "rehearsals/run.py")
author = runner.manifest


def manifest(folder, case, media, entries, migrated=False):
    path = author(folder, case, media, entries, migrated)
    opts = ["--parent", folder / "Project.ml"] if migrated else []
    cli("validate", path, *opts)
    expected = runner.oml.inventory(runner.oml.load(path))
    result = cli("plan", path)
    if result.pop("formatVersion") != "0.5" or result != expected:
        raise ValueError(f"Inventory disagreement for {case}")
    return path


def recover(file, target, selector, stores, fail=False):
    args = ["recover", file, "--out", target, "--select", "data/" + selector]
    for alias, path in stores.items():
        args.extend(["--store", f"{alias}={path}"])
    receipt = cli(*args, code=int(fail))
    if target.exists() == fail:
        raise ValueError("Unexpected output publication")
    return receipt


def scan(data):
    with TemporaryDirectory() as tmp:
        edit = Path(tmp) / "cut.mlt"
        edit.write_bytes(data)
        return cli("scan", edit)


if __name__ == "__main__":
    with patch.object(runner, "recover", recover), patch.object(runner, "manifest", manifest), \
            patch.object(mlt, "scan", scan):
        result = runner.run()
    result["implementation"] = "oml-convert (Rust) validation, planning, MLT scan and recovery"
    print(json.dumps(result, indent=2))
