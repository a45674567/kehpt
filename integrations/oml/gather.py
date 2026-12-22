"""Turn one completed local Kehpt album gather into an external OML inventory."""
import argparse
import json
import os
from pathlib import Path
import re
import sys
import tempfile

KIT = Path(__file__).resolve().parents[2] / "standards/open-media-list"
sys.path.insert(0, str(KIT / "tools"))
import oml  # noqa: E402

TYPES = {
    ".jpg": "image/jpeg", ".jpeg": "image/jpeg", ".png": "image/png",
    ".webp": "image/webp", ".tif": "image/tiff", ".tiff": "image/tiff",
    ".mov": "video/quicktime", ".mp4": "video/mp4", ".wav": "audio/wav",
}


def unique_keys(pairs):
    data = dict(pairs)
    if len(data) != len(pairs):
        raise ValueError("Duplicate JSON keys")
    return data


def export(receipt, output):
    """Inputs must be in stable, trusted local directories. Never read source paths."""
    root = receipt.parent.resolve(strict=True)
    output = output.parent.resolve(strict=True) / output.name
    if output.suffix != ".ml" or output.is_relative_to(root):
        raise ValueError("Choose a new .ml file outside the gathered folder")
    if not re.fullmatch(r"kehpt-gather-[0-9a-f]{32}\.json", receipt.name):
        raise ValueError("Expected a Kehpt gather receipt")
    with oml.opened(root, receipt.name) as src:
        raw = src.read(oml.LIMIT + 1)
    if len(raw) > oml.LIMIT:
        raise ValueError("Receipt exceeds 16 MiB")
    job = json.loads(raw.decode("utf-8"), object_pairs_hook=unique_keys)
    if (not isinstance(job, dict) or job.get("completed") is not True
            or job.get("error", True) is not None
            or job.get("manifest") != str(root / receipt.name)):
        raise ValueError("Use a completed gather at its original destination")
    entries = job.get("entries")
    if not isinstance(entries, list) or not entries:
        raise ValueError("No gathered files")
    rows = [dict(kind="project", id=oml.fresh(), revision=oml.fresh(),
                 name="Gathered album", published=oml.now(),
                 description="File inventory only. Companion and edit dependencies unassessed.",
                 license="No rights granted by this list.",
                 recovery="Map gathered to the folder containing the listed drive directories.")]
    copied = 0
    for entry in entries:
        if not isinstance(entry, dict) or type(entry.get("copied")) is not bool:
            raise ValueError("Invalid transfer entry")
        copied += int(entry["copied"])
        size, digest = entry["bytes"], entry["sha256"]
        if (type(size) is not int or not 0 <= size < 2**64
                or not re.fullmatch("[0-9a-f]{64}", digest)):
            raise ValueError("Invalid byte count or SHA-256")
        relative = Path(entry["dest"]).relative_to(root)
        key = relative.as_posix()
        oml.check_path(key)
        if len(relative.parts) < 2 or not re.fullmatch("drive-[0-9]+", relative.parts[0]):
            raise ValueError("Expected a gathered file inside a drive directory")
        asset, fid = oml.fresh(), oml.fresh()
        # The transfer report does not establish original/derivative relationships.
        rows.extend([dict(kind="asset", id=asset, name=relative.name),
                     dict(kind="file", id=fid, asset=asset, path="data/" + key,
                          role="document", name=relative.name, size=str(size), sha256=digest,
                          mime=TYPES.get(relative.suffix.lower(), "application/octet-stream")),
                     dict(kind="copy", id=oml.fresh(), file=fid, store="gathered", key=key)])
    for name, count in [("copied", copied), ("already_present", len(entries) - copied)]:
        if type(job.get(name)) is not int or job[name] != count:
            raise ValueError("Receipt totals disagree")
    payload = oml.encode(rows)
    for row in rows:
        if row["kind"] == "file":
            with oml.opened(root, row["path"][5:]) as stream:
                oml.check_bytes(stream, row)
    # Link publishes a fully written new file and refuses an existing destination.
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        stage = Path(tmp) / "snapshot.ml"
        stage.write_bytes(payload)
        oml.load(stage)
        os.link(stage, output)
    return {"files_checked": len(entries), "dependencies": "unassessed",
            "scope": "inventory", "store": "gathered"}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("receipt", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        print(json.dumps(export(args.receipt, args.output)))
    except (ValueError, TypeError, OSError, KeyError, RecursionError) as exc:
        parser.exit(1, f"Cannot export gather: {exc}\n")
