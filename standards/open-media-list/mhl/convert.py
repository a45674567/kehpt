"""Local ASC MHL 2.0 single-generation C4 inventory bridge. See README.md."""
import argparse
from datetime import datetime, timezone
import hashlib
import os
from pathlib import Path
import re
import stat
import sys
import tempfile
from xml.etree import ElementTree as ET

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import oml

MHL = "urn:ASC:MHL:v2.0"
CHAIN = "urn:ASC:MHL:DIRECTORY:v2.0"
INDEX = "ascmhl_chain.xml"
ALPHABET = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"


def check(ok, message="unsupported ASC MHL structure"):
    if not ok:
        raise ValueError(message)


def c4(digest):
    number = int.from_bytes(digest, "big")
    result = ""
    while number:
        number, digit = divmod(number, 58)
        result = ALPHABET[digit] + result
    return "c4" + result.rjust(88, "1")


def tree(root, importing):
    """Inventory a quiescent trusted local tree. Reject links and extra files."""
    files, dirs = set(), set()
    check(stat.S_ISDIR(root.lstat().st_mode), "expected local data directory")
    def fail(error):
        raise error
    for folder, names, leaves in os.walk(root, onerror=fail):
        for name in names + leaves:
            item = Path(folder) / name
            mode = item.lstat().st_mode
            check(stat.S_ISDIR(mode) or stat.S_ISREG(mode), "link or special file")
            key = item.relative_to(root).as_posix()
            if importing and key == "ascmhl" and stat.S_ISDIR(mode):
                names.remove(name)
                continue
            oml.check_path("data/" + key)
            check(name.lower() != "ascmhl", "reserved or nested history")
            (dirs if stat.S_ISDIR(mode) else files).add(key)
    check(files and {p.as_posix() for k in files for p in Path(k).parents if p.parts} == dirs,
          "empty tree or empty directory")
    return files, dirs


def transfer(root, dest, key):
    target = dest / key
    target.parent.mkdir(parents=True, exist_ok=True)
    a, b = hashlib.sha256(), hashlib.sha512()
    size = 0
    with oml.opened(root, key) as source, target.open("xb") as sink:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            a.update(chunk)
            b.update(chunk)
            size += sink.write(chunk)
    fields = dict(size=str(size), sha256=a.hexdigest(), sha512=b.hexdigest())
    with oml.opened(dest, key) as stream:
        oml.check_bytes(stream, dict(fields, path=key))
    return fields, c4(b.digest())


def serialize(root):
    ET.indent(root)
    return (b'<?xml version="1.0" encoding="UTF-8"?>\n' +
            ET.tostring(root, encoding="utf-8") + b"\n")


def export_list(source, dest):
    graph = oml.load(source)
    local = {r["file"] for r in graph.values() if r["kind"] == "copy" and r["store"] == "package"}
    lookup = {r["path"][5:]: r for r in graph.values() if r["kind"] == "file"}
    root = source.parent / "data"
    keys, dirs = tree(root, False)
    check(keys == lookup.keys() and len(local) == len(keys), "need exact, fully embedded data tree")
    manifest = ET.Element("hashlist", version="2.0", xmlns=MHL)
    creator = ET.SubElement(manifest, "creatorinfo")
    now = datetime.now(timezone.utc)
    stamp = now.isoformat(timespec="seconds")
    ET.SubElement(creator, "creationdate").text = stamp
    ET.SubElement(creator, "hostname").text = "redacted"
    ET.SubElement(creator, "tool", version="0.5").text = "Open Media List"
    ET.SubElement(ET.SubElement(manifest, "processinfo"), "process").text = "in-place"
    hashes = ET.SubElement(manifest, "hashes")
    def modified(key):
        return datetime.fromtimestamp((dest / key).stat().st_mtime, timezone.utc).isoformat()
    for key in sorted(keys):
        fields, digest = transfer(root, dest, key)
        check(all(lookup[key].get(k, v) == v for k, v in fields.items()), "source mismatch")
        entry = ET.SubElement(hashes, "hash")
        ET.SubElement(entry, "path", size=fields["size"], lastmodificationdate=modified(key)).text = key
        ET.SubElement(entry, "c4", action="original", hashdate=datetime.now(timezone.utc).isoformat()).text = digest
    for key in sorted(dirs):
        entry = ET.SubElement(hashes, "directoryhash")
        ET.SubElement(entry, "path", lastmodificationdate=modified(key)).text = key
        ET.SubElement(entry, "content")
        ET.SubElement(entry, "structure")
    name = now.strftime("0001_data_%Y-%m-%d_%H%M%SZ.mhl")
    data = serialize(manifest)
    check(len(data) <= oml.LIMIT, "manifest exceeds 16 MiB")
    history = dest / "ascmhl"
    history.mkdir()
    (history / name).write_bytes(data)
    chain = ET.Element("ascmhldirectory", xmlns=CHAIN)
    item = ET.SubElement(chain, "hashlist", sequencenr="1")
    ET.SubElement(item, "path").text = name
    ET.SubElement(item, "c4").text = c4(hashlib.sha512(data).digest())
    (history / INDEX).write_bytes(serialize(chain))
    return len(keys)


def xml(history, name, namespace):
    with oml.opened(history, name) as stream:
        data = stream.read(oml.LIMIT + 1)
    check(len(data) <= oml.LIMIT, "oversize XML")
    text = data.decode("utf-8")
    body = text.removeprefix('<?xml version="1.0" encoding="UTF-8"?>')
    check(not any(token in body for token in ("<!", "<?", "\0", "&")), "blocked XML")
    root = ET.fromstring(body)
    allowed = {"hashlist": {"version"} if namespace == MHL else {"sequencenr"},
               "tool": {"version"}, "path": {"size", "lastmodificationdate"} if namespace == MHL else set(),
               "c4": {"action", "hashdate"} if namespace == MHL else set()}
    containers = {"ascmhldirectory", "hashlist", "creatorinfo", "processinfo", "ignore",
                  "hashes", "hash", "directoryhash"}
    for node in root.iter():
        check(node.tag.startswith("{" + namespace + "}"))
        node.tag = node.tag.split("}", 1)[1]
        check(not (set(node.attrib) - allowed.get(node.tag, set())))
        check(not (node.tail or "").strip())
        if node.tag in containers:
            check(not (node.text or "").strip())
        else:
            check(len(node) == 0)
    return root, c4(hashlib.sha512(data).digest())


def tags(node):
    return [child.tag for child in node]


def read_history(history, keys, dirs):
    chain, _ = xml(history, INDEX, CHAIN)
    check(chain.tag == "ascmhldirectory" and tags(chain) == ["hashlist"])
    item = chain[0]
    check(item.attrib == {"sequencenr": "1"} and tags(item) == ["path", "c4"])
    name = item[0].text or ""
    check(re.fullmatch(r"0001_[a-zA-Z0-9_.~-]+_[0-9]{4}-[0-9]{2}-[0-9]{2}_[0-9]{6}Z\.mhl", name))
    check({p.name for p in history.iterdir()} == {INDEX, name}, "unexpected history files")
    doc, digest = xml(history, name, MHL)
    check(item[1].text == digest, "manifest C4 mismatch")
    check(doc.tag == "hashlist" and doc.attrib == {"version": "2.0"})
    check(tags(doc) == ["creatorinfo", "processinfo", "hashes"])
    creator, process, hashes = doc
    check(tags(creator) == ["creationdate", "hostname", "tool"])
    check(tags(process) in (["process"], ["process", "ignore"]) and process[0].text == "in-place")
    if len(process) == 2:
        check(tags(process[1]) == ["pattern"] * 3 and
              [p.text for p in process[1]] == [".DS_Store", "ascmhl", "ascmhl/"])
    expected, folders = {}, set()
    for entry in hashes:
        check(len(entry) and all(len(child) == 0 for child in entry))
        key = entry[0].text
        if entry.tag == "directoryhash":
            check(tags(entry) == ["path", "content", "structure"] and key not in folders)
            check(not entry[1].text and not entry[2].text)
            folders.add(key)
        else:
            check(entry.tag == "hash" and tags(entry) == ["path", "c4"])
            check(entry[1].get("action") == "original" and key not in expected)
            expected[key] = (entry[0].get("size"), entry[1].text)
    check(expected.keys() == keys and folders == dirs, "unexpected or missing path")
    return expected


def import_list(root, dest):
    keys, dirs = tree(root, True)
    expected = read_history(root / "ascmhl", keys, dirs)
    records = [dict(kind="project", id=oml.fresh(), revision=oml.fresh(), published=oml.now(),
                    name="ASC MHL inventory", description="Verified file bytes only. Roles unknown.",
                    license="Rights unspecified. Obtain permission before use.",
                    recovery="Verify every local file. Rebuild creative dependencies separately.")]
    for key in sorted(keys):
        fields, digest = transfer(root, dest, key)
        check((fields["size"], digest) == expected[key], "media size or C4 mismatch")
        asset, file = oml.fresh(), oml.fresh()
        path = "data/" + key
        records.extend([dict(kind="asset", id=asset, name=key),
                        dict(kind="file", id=file, asset=asset, path=path, name=key,
                             role="document", mime="application/octet-stream", **fields),
                        dict(kind="copy", id=oml.fresh(), file=file, store="package", key=path)])
    (dest.parent / "Project.ml").write_bytes(oml.encode(records))
    return len(keys)


def convert(action, source, output):
    check(action in ("export", "import"))
    check(not os.path.lexists(output), "destination exists")
    base = source.parent if action == "export" else source
    check(not output.resolve().is_relative_to(base.resolve()), "output inside source")
    with tempfile.TemporaryDirectory(dir=output.parent) as parent:
        package = Path(parent) / "result"
        count = (export_list if action == "export" else import_list)(source, package / "data")
        check(not os.path.lexists(output), "destination exists")
        package.rename(output)
    return count


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("action", choices=["import", "export"])
    cli.add_argument("source", type=Path)
    cli.add_argument("output", type=Path)
    cli.add_argument("--allow-loss", required=True, action="store_true",
                     help="Project identity, roles, dependency graph and history do not transfer")
    args = cli.parse_args()
    try:
        n = convert(args.action, args.source, args.output)
    except (ValueError, OSError, ET.ParseError) as error:
        cli.exit(1, f"Conversion failed: {error}\n")
    print(f"{n} files verified. Inventory only. Creative metadata and history omitted.")
