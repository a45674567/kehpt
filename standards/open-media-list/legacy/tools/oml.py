"""Open Media List 0.2 sample validator, reader and local recovery tool (Python 3.10+, POSIX)."""
import argparse
from collections import Counter
from contextlib import contextmanager
from datetime import datetime, timezone
from graphlib import TopologicalSorter, CycleError
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import sys
from tempfile import TemporaryDirectory
import jsonschema

BASE = Path(__file__).resolve().parents[1]
SCHEMA = json.loads((BASE / "schema/open-media-list.schema.json").read_text(encoding="utf-8"))
JSON = "ro-crate-metadata.json"
PROFILE = "open-media-list.html"
LIMIT = 16 * 1024 * 1024


class Invalid(ValueError):
    pass


def require(ok, code, detail):
    if not ok:
        raise Invalid(f"{code}: {detail}")


def unique(pairs):
    obj = {}
    for k, v in pairs:
        require(k not in obj, "DUPLICATE_KEY", k)
        obj[k] = v
    return obj


def parse(data):
    def bad(number):
        raise Invalid("NUMBER: " + number[:24])
    obj = json.loads(data.decode("utf-8"), object_pairs_hook=unique,
                     parse_constant=bad, parse_int=bad, parse_float=bad)
    # Disallow unpaired surrogate escapes too.
    json.dumps(obj, ensure_ascii=False).encode("utf-8")
    return obj


def ids(node, prop):
    return [r["@id"] for r in node.get(prop, [])]


def check_path(path):
    parts = path.split("/")
    require(len(path) <= 1024, "PATH", path)
    for s in parts:
        require(len(s) <= 200 and not s.endswith(".") and
                not re.fullmatch(r"CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9]", s.split(".")[0], re.I),
                "PATH", path)


def timestamp(value):
    try:
        datetime.strptime(value, "%Y-%m-%dT%H:%M:%SZ")
    except ValueError as e:
        raise Invalid("TIME: " + value) from e


def validate(obj, legacy=False):
    """Check shape, reference types, ownership, identity, paths and graph invariants."""
    # JSON Schema's $ anchor can match before a trailing newline in some engines.
    schema = json.loads((BASE / "schema/legacy-0.1.schema.json").read_text()) if legacy else SCHEMA
    for err in jsonschema.Draft202012Validator(schema).iter_errors(obj):
        loc = err.json_path
        if err.context and isinstance(err.instance, dict):
            loc += " " + str(err.instance.get("@id", ""))[:120]
        raise Invalid("SHAPE: " + loc + " fails " + str(err.validator))
    graph = {}
    for node in obj["@graph"]:
        key = node["@id"]
        require(key not in graph, "DUPLICATE_ID", key)
        graph[key] = node
        for k, v in node.items():
            require(not re.search(r"[\x00-\x1f\x7f]", k), "CONTROL", k)
            for part in (v if isinstance(v, list) else [v]):
                if isinstance(part, dict):
                    part = part["@id"]
                require(not re.search(r"[\x00-\x1f\x7f]", part), "CONTROL", k)
    require({"./", JSON, PROFILE} <= graph.keys(), "ENVELOPE", "missing fixed node")
    root = graph["./"]
    timestamp(root["datePublished"])
    identities = [root["identifier"], root["oml:revision"], *root.get("oml:previous", [])]
    groups = {t: {} for t in ("oml:Asset", "File", "oml:Copy", "oml:Observation")}
    for key, node in graph.items():
        if key in ("./", JSON, PROFILE):
            continue
        groups[node["@type"]][key] = node
        identities.append(node.get("identifier", key))
    require(len(set(identities)) == len(identities), "IDENTITY", "reused UUID")
    assets, files, copies, events = groups.values()
    for parents, field, children in [
            ([root], "oml:assets", assets),
            ([root], "hasPart", [PROFILE, *files]),
            (assets.values(), "oml:representations", files),
            (files.values(), "oml:copies", copies),
            (copies.values(), "oml:events", events)]:
        refs = Counter(k for parent in parents for k in ids(parent, field))
        require(refs == Counter(list(children)), "MEMBERSHIP", field)
    owner = {k: a for a in assets for k in ids(assets[a], "oml:representations")}
    destinations, slots, edges, extra_digests = set(), {}, {}, {}
    for key, f in files.items():
        path = f["localPath"]
        check_path(path)
        require(path.lower() not in destinations, "COLLISION", path)
        destinations.add(path.lower())
        require(len(f["contentSize"]) <= 20 and int(f["contentSize"]) < 2**64,
                "SIZE", key)
        external = key.startswith("#")
        require(key == ("#file-" + f["identifier"][9:] if external else path),
                "BINDING", key)
        local = 0
        for cid in ids(f, "oml:copies"):
            c = copies[cid]
            store, name = c["oml:store"], c["oml:key"]
            check_path(name)
            if store == "package":
                local += 1
                require(name == path and "oml:objectVersion" not in c, "BINDING", cid)
            slot = (store, name, c.get("oml:objectVersion"))
            signature = (f["sha256"], f["contentSize"])
            if slot in slots:
                require(slots[slot] == signature, "LOCATOR", cid)
            slots[slot] = signature
            if not legacy and "oml:sha512" in f:
                require(extra_digests.setdefault(slot, f["oml:sha512"]) == f["oml:sha512"], "LOCATOR", cid)
        require(local == (0 if external else 1), "BINDING", key)
        role = f["oml:role"]
        src, deps = ids(f, "oml:derivedFrom"), ids(f, "oml:requires")
        require(all(k in files for k in src+deps), "REFERENCE", key)
        require(bool(src) == (role in ("proxy","preview","derivative")), "SOURCE", key)
        if role in ("proxy","preview"):
            require(len(src) == 1 and owner[src[0]] == owner[key] and
                    files[src[0]]["oml:role"] in ("original","derivative"), "SOURCE", key)
        require(("oml:coverage" in f) == (role == "edit"), "COVERAGE", key)
        require(("oml:discovery" in f) == (role == "edit" and not legacy), "DISCOVERY", key)
        require(("oml:method" in f) == (f.get("oml:discovery") in ("scan","mixed")), "METHOD", key)
        if role == "edit":
            cov = f["oml:coverage"]
            if cov == "complete":
                require(deps and "oml:unresolved" not in f, "COVERAGE", key)
            if cov == "partial":
                require("oml:unresolved" in f, "COVERAGE", key)
        edges[key] = src + deps
    for path in destinations:
        parts = path.split("/")
        require(not any("/".join(parts[:i]) in destinations for i in range(1,len(parts))),
                "COLLISION", path)
    try:
        list(TopologicalSorter(edges).static_order())
    except CycleError as e:
        raise Invalid("CYCLE: " + str(e.args[1][:3])) from e
    for ev in events.values():
        timestamp(ev["oml:at"])
        require(ev["oml:at"] <= root["datePublished"], "TIME", ev["@id"])
    return graph


@contextmanager
def opened(root, name):
    """Open a validated relative path beneath a trusted directory. Never follow links."""
    parts = name.split("/")
    require(all(s not in ("", ".", "..") and "\\" not in s for s in parts), "PATH", name)
    flags = os.O_RDONLY | os.O_NOFOLLOW
    fd = os.open(root, flags | os.O_DIRECTORY)
    try:
        for s in parts[:-1]:
            sub = os.open(s, flags | os.O_DIRECTORY, dir_fd=fd)
            os.close(fd)
            fd = sub
        with os.fdopen(os.open(parts[-1], flags | os.O_NONBLOCK, dir_fd=fd), "rb") as stream:
            require(stat.S_ISREG(os.fstat(stream.fileno()).st_mode) and os.fstat(stream.fileno()).st_nlink == 1, "TYPE", name)
            yield stream
    finally:
        os.close(fd)


def load(root):
    with opened(root, JSON) as f:
        raw = f.read(LIMIT+1)
    require(len(raw) <= LIMIT, "LIMIT", "sample reader metadata limit is 16 MiB")
    graph = validate(parse(raw))
    with opened(root, PROFILE) as f:
        require(f.read(1), "PROFILE", "empty profile")
    for k, f in graph.items():
        if f["@type"] == "File" and not k.startswith("#"):
            with opened(root, k):
                pass
    return graph


def select(g, path=None):
    files = {k:f for k,f in g.items() if f["@type"]=="File"}
    todo = [k for k,f in files.items() if path is None or path==f["localPath"]]
    require(todo, "SELECTION", path)
    chosen = set()
    while todo:
        k = todo.pop()
        if k not in chosen:
            chosen.add(k)
            todo.extend(ids(files[k], "oml:requires"))
    chosen = sorted(chosen, key=lambda k: files[k]["localPath"])
    pending = []
    for k in chosen:
        f = files[k]
        pending.extend(f.get("oml:unresolved", []))
        if f.get("oml:coverage","complete") != "complete":
            pending.append(f["localPath"]+" coverage "+f["oml:coverage"])
    return [files[k] for k in chosen], pending


def inventory(g, path=None):
    files, pending = select(g,path)
    return {"projectId":g["./"]["identifier"], "revision":g["./"]["oml:revision"],
            "edits":[{"path":f["localPath"], "coverage":f["oml:coverage"], "discovery":f["oml:discovery"],
                      "method":f.get("oml:method")} for f in files if f["oml:role"]=="edit"],
            "declaredCoverageComplete":not pending,
            "unresolved":pending, "totalBytes":str(sum(int(f["contentSize"]) for f in files)),
            "externalBytes":str(sum(int(f["contentSize"]) for f in files if f["@id"].startswith("#"))),
            "files":[{"localPath":f["localPath"],"identifier":f["identifier"],"role":f["oml:role"],
                      "embedded":not f["@id"].startswith("#"),
                      "stores":sorted(g[c]["oml:store"] for c in ids(f,"oml:copies"))} for f in files]}


def check_bytes(stream, f, sink=None):
    h = hashlib.sha256()
    extra = hashlib.sha512() if "oml:sha512" in f else None
    n = 0
    for block in iter(lambda: stream.read(1024*1024), b""):
        n += len(block)
        require(n <= int(f["contentSize"]), "MISMATCH", f["localPath"])
        h.update(block)
        if extra:
            extra.update(block)
        if sink is not None:
            sink.write(block)
    require(str(n)==f["contentSize"] and h.hexdigest()==f["sha256"] and
            (not extra or extra.hexdigest()==f["oml:sha512"]), "MISMATCH", f["localPath"])


def now():
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def process(g, path, stores, output=None, receipt=None):
    files, pending = select(g, path)
    result = {} if receipt is None else receipt
    result.update(verified=[], notChecked=[], unresolved=pending, editor="untested",
                  copies=[], staged=[], selected=[f["localPath"] for f in files])
    choices = []
    for f in files:
        candidates = []
        for cid in ids(f,"oml:copies"):
            c = g[cid]
            alias = c["oml:store"]
            row = dict(path=f["localPath"], copy=cid, store=alias, outcome="unchecked")
            result["copies"].append(row)
            if alias in stores and "oml:objectVersion" not in c:
                candidates.append((alias != "package",alias,c["oml:key"],cid,row))
        if candidates:
            choices.append((f,min(candidates)))
        else:
            result["notChecked"].append(f["localPath"])
    if output:
        require(not pending and not result["notChecked"], "INCOMPLETE",pending+result["notChecked"])
    for f, (_, alias, key, cid, row) in choices:
        path = f["localPath"]
        sink = None
        if output:
            final = output / path
            final.parent.mkdir(parents=True,exist_ok=True)
            sink = final.open("xb")
        try:
            with opened(stores[alias],key) as source:
                check_bytes(source,f,sink)
        except Invalid as err:
            row["outcome"] = "mismatch" if str(err).startswith("MISMATCH:") else "unreachable"
            raise Invalid(f"{err} (copy {cid})") from err
        except OSError as err:
            row["outcome"] = "missing" if isinstance(err, FileNotFoundError) else "unreachable"
            if not err.filename:
                row["outcome"] = "unchecked"
            raise OSError(f"{row['outcome'].upper()}: {cid} ({err})") from err
        else:
            row["outcome"] = "verified"
        finally:
            row["checkedAt"] = now()
            if sink:
                sink.close()
        result["verified"].append(dict(path=path,copy=cid,store=alias,checkedAt=row["checkedAt"]))
        if output:
            with opened(output,path) as saved:
                check_bytes(saved,f)
            result["staged"].append(dict(path=path,checkedAt=now()))
    return result


def main(receipt):
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("action", choices=["validate","plan","verify","recover"])
    p.add_argument("package",type=Path)
    p.add_argument("--select",metavar="LOCAL_PATH")
    p.add_argument("--store",action="append",default=[],metavar="ALIAS=DIRECTORY")
    p.add_argument("--out",type=Path,help="New folder under a trusted existing parent")
    args=p.parse_args()
    require(hasattr(os,"O_NOFOLLOW") and os.open in os.supports_dir_fd,"PLATFORM","POSIX required")
    require((args.action=="recover")==bool(args.out), "USAGE","only recover requires --out")
    require(args.action!="validate" or not args.select,"USAGE","validate always checks the entire package")
    stores={"package":args.package}
    for spec in args.store:
        alias,sep,folder=spec.partition("=")
        require(args.action in ("verify","recover") and sep and folder and alias not in stores and
                re.fullmatch("[a-z][a-z0-9-]{0,62}",alias),"STORE",alias)
        stores[alias]=Path(folder)
    g=load(args.package)
    if args.action=="validate":
        result={"structure":"pass","bytes":"unchecked","editor":"untested"}
    elif args.action=="plan":
        result=inventory(g,args.select)
    elif args.action=="verify":
        result=process(g,args.select,stores,receipt=receipt)
    else:
        target=args.out.absolute()
        require(not os.path.lexists(target) and target.parent.is_dir(),"OUTPUT","need a new destination")
        require(all(not target.resolve().is_relative_to(r.resolve()) for r in stores.values()),
                "OUTPUT","destination cannot be inside an input tree")
        with TemporaryDirectory(dir=target.parent) as tmp:
            stage=Path(tmp)/"stage"
            stage.mkdir(mode=0o700)
            result=process(g,args.select,stores,stage,receipt)
            require(not result["notChecked"],"INCOMPLETE",result["notChecked"])
            require(not os.path.lexists(target),"OUTPUT","destination appeared")
            stage.rename(target)
        result["output"]=str(target)
    print(json.dumps(result,indent=2))
    return 2 if result.get("notChecked") or result.get("unresolved") else 0


if __name__=="__main__":
    receipt = {}
    try:
        sys.exit(main(receipt))
    except (ValueError, OSError, RecursionError) as e:
        print(json.dumps({**receipt,"error":str(e)}),file=sys.stderr)
        sys.exit(1)
