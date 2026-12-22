"""Convert a native OML manifest between 0.3, 0.4 and 0.5 without changing record bytes."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import sys
from tempfile import NamedTemporaryFile

import oml

HEADERS = {v: f"Open Media List {v}\n".encode("ascii") for v in ("0.3", "0.4", "0.5")}
FOOTER_SIZE = len(b"seal\t") + 64 + 1


def reframe(source, target, version="0.5"):
    """Keep all IDs and relative package bindings. Never copy or read media."""
    source, target = Path(source), Path(target)
    oml.require(version in HEADERS, "VERSION", version)
    oml.require(hasattr(os, "O_NOFOLLOW") and os.open in os.supports_dir_fd,
                "PLATFORM", "POSIX required")
    oml.require(target.parent.is_dir() and not target.parent.is_symlink()
                and not os.path.lexists(target), "OUTPUT", "new file under a trusted directory required")
    with oml.opened(source.parent, source.name) as stream:
        raw = stream.read(oml.LIMIT + 1)
    graph = oml.validate(oml.parse(raw))
    old_version = next((v for v, header in HEADERS.items() if raw.startswith(header)), None)
    oml.require(old_version is not None, "HEADER", "expected OML 0.3, 0.4 or 0.5")
    embedded = sum(r.get("store") == "package" for r in graph.values())
    oml.require(not embedded or source.parent.samefile(target.parent),
                "PACKAGE", "keep a manifest with package copies beside the source manifest")

    # Re-encoding records could reorder interleaved repeated fields.
    records = raw[len(HEADERS[old_version]):-FOOTER_SIZE]
    body = HEADERS[version] + records
    result = body + b"seal\t" + hashlib.sha256(body).hexdigest().encode("ascii") + b"\n"
    # Publish only a complete, rechecked file. A concurrent target or symlink
    # makes link() fail without replacing the existing directory entry.
    with NamedTemporaryFile(dir=target.parent, prefix=".oml-") as staged:
        staged.write(result)
        staged.flush()
        os.fsync(staged.fileno())
        staged.seek(0)
        saved = staged.read(oml.LIMIT + 1)
        oml.require(saved == result and oml.validate(oml.parse(saved)) == graph,
                    "MISMATCH", "staged manifest failed read-back")
        os.link(staged.name, target)
    project = next(r for r in graph.values() if r["kind"] == "project")
    return dict(sourceVersion=old_version, targetVersion=version, projectId=project["id"],
                revision=project["revision"], records=len(graph), packageCopies=embedded,
                recordBytesUnchanged=True, media="unchecked")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="existing 0.3, 0.4 or 0.5 manifest")
    parser.add_argument("target", type=Path, help="new manifest beside the source if media is embedded")
    parser.add_argument("--version", default="0.5", choices=HEADERS, help="output version (default 0.5)")
    args = parser.parse_args()
    try:
        report = reframe(args.source, args.target, args.version)
    except (OSError, ValueError, RecursionError) as exc:
        print(json.dumps({"error": str(exc)}), file=sys.stderr)
        return 1
    print(json.dumps(report, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
