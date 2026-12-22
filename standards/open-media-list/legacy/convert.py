"""Convert one OML 0.1 or 0.2 package to a new 0.5 directory, preserving external references."""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import shutil
import sys
from tempfile import TemporaryDirectory
from uuid import uuid4

HERE = Path(__file__).resolve().parent
EDIT_EXTENSION = "x-org.example.oml03-edit"


def module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    result = importlib.util.module_from_spec(spec)
    sys.modules[name] = result
    spec.loader.exec_module(result)
    return result


def extensions(node):
    # The legacy schema guarantees opaque strings. Never treat these as links.
    return {k[4:]: v for k, v in node.items() if k.startswith("oml:x-")}


def read_source(old, package):
    with old.opened(package, old.JSON) as stream:
        raw = stream.read(old.LIMIT + 1)
    old.require(len(raw) <= old.LIMIT, "LIMIT", "metadata above 16 MiB")
    doc = old.parse(raw)
    is_v1 = isinstance(doc, dict) and doc.get("@context") == [
        "https://w3id.org/ro/crate/1.3/context",
        {"oml": "https://example.org/open-media-list/0.1#"}]
    graph = old.validate(doc, legacy=is_v1)
    with old.opened(package, old.PROFILE) as stream:
        old.require(stream.read(1), "PROFILE", "empty legacy profile")
    for node in (old.JSON, old.PROFILE):
        old.require(not extensions(graph[node]), "UNMAPPABLE_EXTENSION", node)
    for node in graph.values():
        if "oml:" + EDIT_EXTENSION in node:
            old.require(node.get("oml:role") == "edit", "RESERVED_EXTENSION", node["@id"])
    return graph


def restore_edit_fields(old, record, version):
    """Only accept this converter's edit extension in its defined schema and position."""
    raw = record.pop(EDIT_EXTENSION)
    payload = old.parse(raw.encode("utf-8"))
    allowed = {"alternative", "discovery", "method"} if version == "0.1" else {"alternative"}
    old.require(isinstance(payload, dict) and payload and payload.keys() <= allowed and
                (version != "0.1" or "discovery" in payload) and
                all(isinstance(v, str) for k, v in payload.items() if k != "alternative"),
                "RESERVED_EXTENSION", record["id"])
    # Native validation will check target IDs, cardinality, discovery and method rules.
    record.update(payload)


def transfer(reader, package, stage, node, name):
    """Only a validated embedded path can reach this function."""
    target = stage / name
    target.parent.mkdir(parents=True, exist_ok=True)
    with reader.opened(package, name) as source, target.open("xb") as sink:
        reader.check_bytes(source, node, sink)


def migrate(old, native, graph, package, stage, report):
    root = graph["./"]
    project = dict(kind="project", id=root["identifier"], name=root["name"],
                   description=root["description"], license=root["license"],
                   revision=uuid4().urn, parent=[root["oml:revision"]],
                   recovery=root["oml:recovery"], **extensions(root))
    records = [project]
    report.update(sourceVersion=graph[old.PROFILE]["version"], targetVersion="0.5",
                  sourceRevision=root["oml:revision"], sourceParents=root.get("oml:previous", []),
                  projectId=project["id"], revision=project["revision"],
                  retired=[], retiredWithExtensions=[], verified=[], externalUnchecked=[])
    for aid in old.ids(root, "oml:assets"):
        asset = graph[aid]
        records.append(dict(kind="asset", id=aid, name=asset["name"], **extensions(asset)))
        for legacy_id in old.ids(asset, "oml:representations"):
            node = graph[legacy_id]
            fid = node["identifier"]
            f = dict(kind="file", id=fid, asset=aid, name=node["name"],
                     path=node["localPath"], mime=node["encodingFormat"],
                     size=node["contentSize"], sha256=node["sha256"],
                     role=node["oml:role"], **extensions(node))
            for field in ("sha512", "sourcePath", "coverage", "discovery", "method", "unresolved"):
                if "oml:" + field in node:
                    f[field] = node["oml:" + field]
            if EDIT_EXTENSION in f:
                restore_edit_fields(old, f, report["sourceVersion"])
            if f["role"] == "edit":
                f.setdefault("discovery", "unspecified")
            for field in ("requires", "derivedFrom"):
                links = old.ids(node, "oml:" + field)
                if links:
                    f[field] = [graph[key]["identifier"] for key in links]
            records.append(f)
            for cid in old.ids(node, "oml:copies"):
                copy = graph[cid]
                events = old.ids(copy, "oml:events")
                if copy["oml:store"] == "package":
                    transfer(old, package, stage, node, node["localPath"])
                    # The old physical instance and its observations stay in the source.
                    for key in [cid, *events]:
                        report["retired"].append(key)
                        if extensions(graph[key]):
                            report["retiredWithExtensions"].append(key)
                    new_id = uuid4().urn
                    records.append(dict(kind="copy", id=new_id, file=fid,
                                        store="package", key=f["path"]))
                else:
                    c = dict(kind="copy", id=cid, file=fid, store=copy["oml:store"],
                             key=copy["oml:key"], **extensions(copy))
                    for field, key in (("version", "oml:objectVersion"), ("domain", "oml:domain")):
                        if key in copy:
                            c[field] = copy[key]
                    records.append(c)
                    report["externalUnchecked"].append(cid)
                    for eid in events:
                        e = graph[eid]
                        records.append(dict(kind="event", id=eid, copy=cid, at=e["oml:at"],
                                            outcome=e["oml:outcome"], agent=e["oml:agent"],
                                            **extensions(e)))
    # Reopen the destinations through the native reader. Never carry verification
    # over from the old physical copies or invent checks on external stores.
    project["published"] = old.now()
    check = native.process(native.validate(records), None, {"package": stage})
    for result in check["verified"]:
        cid = result["copy"]
        records.append(dict(kind="event", id=uuid4().urn, copy=cid,
                            at=result["checkedAt"], outcome="verified", agent="OML 0.5 converter"))
        report["verified"].append(cid)
    report["externalOnlyFiles"] = check["notChecked"]
    report["unresolved"] = check["unresolved"]
    project["published"] = old.now()
    return records


def destinations(old, package, target):
    old.require(hasattr(os, "O_NOFOLLOW") and os.open in os.supports_dir_fd,
                "PLATFORM", "POSIX required")
    for folder in (package, target.parent):
        old.require(folder.is_dir() and not folder.is_symlink(), "DIRECTORY", folder)
    old.require(not os.path.lexists(target) and not target.resolve().is_relative_to(package.resolve()),
                "OUTPUT", "need a new directory outside the source")


def publish(stage, target, manifest):
    # POSIX rename alone could replace an empty directory created concurrently.
    # Reserve the name exclusively, and publish the manifest last.
    target.mkdir(mode=0o700)
    try:
        for child in list(stage.iterdir()):
            if child.name != manifest:
                child.rename(target / child.name)
        (stage / manifest).rename(target / manifest)
    except BaseException:
        shutil.rmtree(target)
        raise


def convert(package, target):
    old = module("_oml_legacy", HERE / "tools/oml.py")
    native = module("_oml_native", HERE.parent / "tools/oml.py")
    destinations(old, package, target)
    graph = read_source(old, package)
    report = {"editor": "untested"}
    with TemporaryDirectory(dir=target.parent) as tmp:
        stage = Path(tmp)
        records = migrate(old, native, graph, package, stage, report)
        manifest = stage / "Project.ml"
        with manifest.open("xb") as sink:
            sink.write(native.encode(records))
        _, written_version = native.load_versioned(manifest)
        old.require(written_version == report["targetVersion"], "VERSION", written_version)
        publish(stage, target, manifest.name)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("old_package", type=Path)
    parser.add_argument("new_directory", type=Path)
    args = parser.parse_args()
    try:
        report = convert(args.old_package, args.new_directory)
    except (ValueError, OSError, RecursionError, ImportError) as exc:
        print(json.dumps({"error": str(exc)}), file=sys.stderr)
        return 1
    print(json.dumps(report, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
