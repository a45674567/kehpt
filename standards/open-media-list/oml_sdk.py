"""Offline Python client and round-trip checker for trusted local directories on POSIX."""

import argparse
import hashlib
import json
import os
import subprocess
import sys
from collections import Counter
from copy import deepcopy
from pathlib import Path
from tempfile import TemporaryDirectory

from tools import oml

KIT = Path(__file__).resolve().parent
Invalid = oml.Invalid
FORMATS = ("bagit", "rocrate")


class MediaList:
    """One sealed snapshot. Only explicitly supplied local directories resolve external copies."""

    def __init__(self, manifest, *, stores=None):
        oml.require(
            hasattr(os, "O_NOFOLLOW") and os.open in os.supports_dir_fd,
            "PLATFORM",
            "POSIX required",
        )
        self._path = Path(manifest).absolute()
        self._stores = {"package": self._path.parent}
        for alias, directory in (stores or {}).items():
            oml.require(
                isinstance(alias, str)
                and oml.ALIAS.fullmatch(alias)
                and alias != "package"
                and directory,
                "STORE",
                alias,
            )
            self._stores[alias] = Path(directory).absolute()
        raw = self._read()
        self._graph = oml.validate(oml.parse(raw))
        self.version = raw.split(b"\n", 1)[0].split()[-1].decode("ascii")
        self._digest = hashlib.sha256(raw).hexdigest()

    def _read(self):
        with oml.opened(self._path.parent, self._path.name) as stream:
            return stream.read(oml.LIMIT + 1)

    def plan(self, select=None):
        """Read declarations without touching the media."""
        return deepcopy(
            dict(oml.inventory(self._graph, select), formatVersion=self.version)
        )

    def verify(self, select=None):
        """A partial receipt is never a successful verification."""
        report = oml.process(self._graph, select, self._stores)
        return dict(
            report,
            formatVersion=self.version,
            ready=not report["notChecked"] and not report["unresolved"],
        )

    def restore(self, output, *, select=None, audit_edit=False, paired_xml=False):
        receipt = oml.recover(
            self._graph,
            select,
            self._stores,
            output,
            audit_edit=audit_edit,
            paired_xml=paired_xml,
        )
        return dict(receipt, formatVersion=self.version)

    def conversion_plan(self, kind):
        oml.require(kind in FORMATS, "FORMAT", "expected bagit or rocrate")
        plan = self.plan()
        missing = sum(not f["embedded"] for f in plan["files"])
        return {
            "format": kind,
            "files": len(plan["files"]),
            "payloadBytes": plan["totalBytes"],
            "temporaryPayloadBytes": str(2 * int(plan["totalBytes"])),
            "unembeddedFiles": missing,
            "requiresLossAcceptance": kind == "rocrate",
            "declaredCoverageComplete": plan["declaredCoverageComplete"],
            "sourceTag": kind == "bagit",
            "mediaChecked": False,
        }

    def round_trip(self, kind, *, budget, allow_loss=False, work=None):
        """Run both converters in scratch storage. Compare the returned graph by identity."""
        plan = self.conversion_plan(kind)
        oml.require(
            type(budget) is int and budget >= int(plan["temporaryPayloadBytes"]),
            "BUDGET",
            "allow two payload copies",
        )
        oml.require(
            kind != "rocrate" or allow_loss is True,
            "LOSS",
            "accept the inventory-only conversion explicitly",
        )
        oml.require(
            not plan["unembeddedFiles"] and plan["declaredCoverageComplete"],
            "INCOMPLETE",
            "use a complete embedded project",
        )
        oml.require(
            hashlib.sha256(self._read()).hexdigest() == self._digest,
            "CHANGED",
            "reopen the manifest",
        )
        with TemporaryDirectory(dir=work) as folder:
            root = Path(folder).absolute()
            archive, back = root / "exchange", root / "returned"
            for direction, src, dst in (
                ("export", self._path, archive),
                ("import", archive, back),
            ):
                cmd = [
                    sys.executable,
                    "-E",
                    "-B",
                    "-S",
                    str(KIT / kind / "bridge.py"),
                    direction,
                    str(src),
                    str(dst),
                ]
                if kind == "rocrate":
                    cmd.append("--allow-loss")
                run = subprocess.run(cmd, check=False, capture_output=True, text=True)
                oml.require(
                    run.returncode == 0, "BRIDGE", run.stderr.strip() or direction
                )
            exact = False
            if kind == "bagit":
                with oml.opened(archive, "Source.ml") as f:
                    exact = (
                        hashlib.sha256(f.read(oml.LIMIT + 1)).hexdigest()
                        == self._digest
                    )
                oml.require(exact, "SOURCE", "unexpected BagIt source tag")
            returned = MediaList(back / "Project.ml")
            checked = returned.verify()
            oml.require(checked["ready"], "INCOMPLETE", "returned package")
            oml.require(
                hashlib.sha256(self._read()).hexdigest() == self._digest,
                "CHANGED",
                "source manifest changed",
            )
            details = compare(self._graph, returned._graph)
            oml.require(
                details["samePayload"], "MISMATCH", "payload path or digest changed"
            )
            return {
                "format": kind,
                "sourceManifestSha256": self._digest,
                "exactSourceTag": exact,
                "verifiedFiles": len(checked["verified"]),
                "editor": "untested",
                "senderAuthenticated": False,
                **details,
            }


def compare(before, after):
    """Count actual changes without copying file names, private paths or tag values to logs."""

    def payload(g):
        return {
            r["path"]: (r["size"], r["sha256"])
            for r in g.values()
            if r["kind"] == "file"
        }

    def facts(g):
        items = Counter()
        for key, r in g.items():
            kind = r["kind"]
            items[(kind + "Ids", key)] += 1
            if kind in ("file", "asset"):
                items[(kind + "Names", key, r["name"])] += 1
            if kind == "file":
                for prop in (
                    "asset",
                    "role",
                    "mime",
                    "sha512",
                    "coverage",
                    "discovery",
                    "method",
                    "sourcePath",
                ):
                    if prop in r:
                        items[(prop, key, r[prop])] += 1
                for prop in ("requires", "alternative", "derivedFrom", "unresolved"):
                    for target in r.get(prop, []):
                        items[(prop, key, target)] += 1
            elif kind == "copy":
                items[
                    (
                        "packageCopies"
                        if r["store"] == "package"
                        else "externalCopies",
                        key,
                    )
                ] += 1
            for prop, value in r.items():
                if prop.startswith("x-"):
                    items[("extensions", key, prop, value)] += 1
        return items

    def count(values):
        counts = Counter()
        for entry, n in values.items():
            counts[entry[0]] += n
        return dict(sorted(counts.items()))

    def project(graph):
        return next(r for r in graph.values() if r["kind"] == "project")

    x, y = facts(before), facts(after)
    first, last = project(before), project(after)
    role_conflicts = sum(
        1
        for key, r in before.items()
        if r["kind"] == "file" and key in after and after[key].get("role") != r["role"]
    )
    linked = first["revision"] in last.get("parent", [])
    if linked:
        oml.relink(before, after)
    return {
        "samePayload": payload(before) == payload(after),
        "retainedFileIdsWithChangedRole": role_conflicts,
        "revisionContinuity": "validated" if linked else "independent inventory",
        "newRevision": first["revision"] != last["revision"],
        "recordsParent": linked,
        "projectFieldsChanged": sorted(
            k
            for k in first.keys() | last.keys()
            if first.get(k) != last.get(k) and not k.startswith("x-")
        ),
        "retained": count(x & y),
        "removed": count(x - y),
        "added": count(y - x),
    }


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("manifest", type=Path)
    cli.add_argument("format", choices=FORMATS)
    cli.add_argument(
        "--budget",
        type=int,
        help="Run the conversion with room for this many temporary payload bytes",
    )
    cli.add_argument(
        "--allow-loss",
        action="store_true",
        help="Accept inventory-only RO-Crate projection",
    )
    cli.add_argument(
        "--work",
        type=Path,
        help="Existing trusted scratch directory outside the project",
    )
    args = cli.parse_args()
    package = MediaList(args.manifest)
    if args.budget is None:
        result = package.conversion_plan(args.format)
    else:
        result = package.round_trip(
            args.format, budget=args.budget, allow_loss=args.allow_loss, work=args.work
        )
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    try:
        main()
    except (Invalid, OSError, RecursionError) as exc:
        sys.exit(str(exc))
