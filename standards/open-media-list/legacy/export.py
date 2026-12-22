"""Write an isolated 0.1 or 0.2 package from a validated Open Media List 0.3, 0.4 or 0.5 file."""
import argparse
from collections import defaultdict
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from uuid import uuid4

from convert import (EDIT_EXTENSION, HERE, destinations, module, publish,
                     read_source, transfer)


def ref(value):
    return {"@id": value}


def extensions(record):
    return {"oml:" + k: v for k, v in record.items() if k.startswith("x-")}


def export_file(f, addresses, version, report):
    node = {"@type": "File", "@id": addresses[f["id"]], "identifier": f["id"],
            "name": f["name"], "localPath": f["path"], "encodingFormat": f["mime"],
            "contentSize": f["size"], "sha256": f["sha256"], "oml:role": f["role"],
            "oml:copies": [], **extensions(f)}
    fields = ("sha512", "coverage", "sourcePath", "unresolved")
    if version == "0.2":
        fields += ("discovery", "method")
    for field in fields:
        if field in f:
            node["oml:" + field] = f[field]
    for field in ("requires", "derivedFrom"):
        if field in f:
            node["oml:" + field] = [ref(addresses[key]) for key in f[field]]
    extras = {k: f[k] for k in ("alternative", "discovery", "method") if k in f and k not in fields}
    if extras:
        node["oml:" + EDIT_EXTENSION] = json.dumps(extras, ensure_ascii=False, separators=(",", ":"))
        report["extendedEdits"].append(f["id"])
    return node


def export_snapshot(old, native, source, graph, stage, version, report):
    groups = defaultdict(list)
    events = defaultdict(list)
    for record in graph.values():
        old.require(EDIT_EXTENSION not in record, "RESERVED_EXTENSION", record["id"])
        groups[record["kind"]].append(record)
        if record["kind"] == "event":
            events[record["copy"]].append(record)
    project, = groups["project"]
    report.update(targetVersion=version, projectId=project["id"],
                  sourceRevision=project["revision"], sourceParents=project.get("parent", []),
                  revision=uuid4().urn, retired=[], retiredWithExtensions=[], verified=[],
                  externalUnchecked=[], extendedEdits=[], editor="untested")
    embedded = {c["file"] for c in groups["copy"] if c["store"] == "package"}
    addresses = {f["id"]: f["path"] if f["id"] in embedded else "#file-" + f["id"][9:]
                 for f in groups["file"]}
    desc = {"@id": old.JSON, "@type": "CreativeWork", "about": ref("./"),
            "conformsTo": ref("https://w3id.org/ro/crate/1.3")}
    profile = {"@id": old.PROFILE, "@type": ["CreativeWork", "Profile", "File"],
               "name": "Open Media List", "version": version, "encodingFormat": "text/html"}
    root = {"@id": "./", "@type": "Dataset", "name": project["name"],
            "description": project["description"], "license": project["license"],
            "identifier": project["id"], "conformsTo": ref(old.PROFILE),
            "oml:revision": report["revision"], "oml:previous": [project["revision"]],
            "oml:recovery": project["recovery"],
            "hasPart": [ref(old.PROFILE), *map(ref, addresses.values())],
            "oml:assets": [ref(a["id"]) for a in groups["asset"]], **extensions(project)}
    assets = {a["id"]: {"@id": a["id"], "@type": "oml:Asset", "name": a["name"],
                         "oml:representations": [], **extensions(a)} for a in groups["asset"]}
    files = {}
    for f in groups["file"]:
        files[f["id"]] = export_file(f, addresses, version, report)
        assets[f["asset"]]["oml:representations"].append(ref(addresses[f["id"]]))
    nodes = [desc, profile, root, *assets.values(), *files.values()]
    for c in groups["copy"]:
        cid = c["id"]
        if c["store"] == "package":
            transfer(native, source.parent, stage, graph[c["file"]], c["key"])
            for retired in (c, *events[cid]):
                report["retired"].append(retired["id"])
                if extensions(retired):
                    report["retiredWithExtensions"].append(retired["id"])
            item = {"@id": uuid4().urn, "@type": "oml:Copy",
                    "oml:store": "package", "oml:key": c["key"]}
        else:
            report["externalUnchecked"].append(cid)
            item = {"@id": cid, "@type": "oml:Copy", "oml:store": c["store"],
                    "oml:key": c["key"], **extensions(c)}
            if "version" in c:
                item["oml:objectVersion"] = c["version"]
            if "domain" in c:
                item["oml:domain"] = c["domain"]
            for e in events[cid]:
                item.setdefault("oml:events", []).append(ref(e["id"]))
                nodes.append({"@id": e["id"], "@type": "oml:Observation",
                              "oml:at": e["at"], "oml:agent": e["agent"],
                              "oml:outcome": e["outcome"], **extensions(e)})
        nodes.append(item)
        files[c["file"]]["oml:copies"].append(ref(item["@id"]))
    doc = {"@context": ["https://w3id.org/ro/crate/1.3/context",
                        {"oml": f"https://example.org/open-media-list/{version}#"}],
           "@graph": nodes}
    root["datePublished"] = old.now()
    legacy_graph = old.validate(doc, legacy=version == "0.1")
    checks = old.process(legacy_graph, None, {"package": stage})
    for checked in checks["verified"]:
        cid, eid = checked["copy"], uuid4().urn
        report["verified"].append(cid)
        legacy_graph[cid]["oml:events"] = [ref(eid)]
        nodes.append({"@id": eid, "@type": "oml:Observation",
                      "oml:agent": "OML 0.5 legacy exporter",
                      "oml:at": checked["checkedAt"], "oml:outcome": "verified"})
    report["externalOnlyFiles"] = checks["notChecked"]
    report["unresolved"] = checks["unresolved"]
    root["datePublished"] = old.now()
    return doc


def export(source, target, version):
    old = module("_oml_legacy", HERE / "tools/oml.py")
    native = module("_oml_native", HERE.parent / "tools/oml.py")
    old.require(version in ("0.1", "0.2"), "VERSION", version)
    destinations(old, source.parent, target)
    graph, source_version = native.load_versioned(source)
    report = {"sourceVersion": source_version}
    with TemporaryDirectory(dir=target.parent) as tmp:
        stage = Path(tmp)
        doc = export_snapshot(old, native, source, graph, stage, version, report)
        (stage / old.PROFILE).write_bytes((HERE / "profiles" / (version + ".html")).read_bytes())
        (stage / old.JSON).write_bytes((json.dumps(doc, ensure_ascii=False, indent=2) + "\n").encode())
        read_source(old, stage)
        publish(stage, target, old.JSON)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=Path)
    parser.add_argument("new_directory", type=Path)
    parser.add_argument("--version", choices=["0.1", "0.2"], required=True)
    args = parser.parse_args()
    try:
        report = export(args.manifest, args.new_directory, args.version)
    except (ValueError, OSError, RecursionError, ImportError) as exc:
        print(json.dumps({"error": str(exc)}), file=sys.stderr)
        return 1
    print(json.dumps(report, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
