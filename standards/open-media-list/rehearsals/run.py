"""Run the three synthetic roadmap 08 rehearsals. All writes use a temporary tree."""
from contextlib import redirect_stdout
from hashlib import sha256
import io
import json
from pathlib import Path
import platform
import struct
import subprocess
import sys
from tempfile import TemporaryDirectory
from uuid import NAMESPACE_URL, uuid5
import zlib

HERE = Path(__file__).resolve().parent
KIT = HERE.parent
sys.path.insert(0, str(KIT / "tools"))
sys.path.insert(0, str(KIT / "tests"))
import oml
import render_mlt as mlt

EXPECTED = json.loads((HERE / "expectations.json").read_bytes())


def check(value, message):
    if not value:
        raise RuntimeError(message)


def uid(key):
    return uuid5(NAMESPACE_URL, "urn:oml:synthetic:" + key).urn


def put(path, data):
    path.parent.mkdir(exist_ok=True, parents=True)
    path.write_bytes(data)


def entry(name, role, mime, *, asset=None, requires=(), derived=None, store="shelf"):
    return dict(name=name, role=role, mime=mime, asset=asset or name,
                requires=requires, derived=derived, store=store)


def manifest(folder, case, media, entries, migrated=False):
    """Author deterministic records from scenario inputs, separate from the answer key."""
    key = lambda value: uid(case + "/" + value)
    path_id = lambda value: key("file/" + value)
    project = dict(kind="project", id=key("project"), name=case, description="Synthetic rehearsal",
                   published="2026-12-17T00:00:00Z", license="Synthetic test materials",
                   revision=key("second" if migrated else "first"),
                   recovery="Map the stated local store before restoring.")
    if migrated:
        project["parent"] = [key("first")]
    records = [project]
    assets = set()
    for row in entries:
        name, asset = row["name"], row["asset"]
        if asset not in assets:
            assets.add(asset)
            records.append(dict(kind="asset", id=key("asset/" + asset), name=asset))
        data = media[name]
        f = dict(kind="file", id=path_id(name), asset=key("asset/" + asset), name=Path(name).name,
                 path="data/" + name, mime=row["mime"], role=row["role"], size=str(len(data)),
                 sha256=sha256(data).hexdigest())
        if row["role"] == "edit":
            f.update(discovery="manual", coverage="complete")
        if row["requires"]:
            f["requires"] = list(map(path_id, row["requires"]))
        if row["derived"]:
            f["derivedFrom"] = [path_id(row["derived"])]
        records.append(f)
        for store in ([row["store"], "second"] if migrated else [row["store"]]):
            slot = dict(kind="copy", id=key(store + "/" + name), file=f["id"],
                        store=store, key=f["path"] if store == "package" else name)
            if store == "old":
                slot["version"] = "revision-7"
            records.append(slot)
    file = folder / ("Moved.ml" if migrated else "Project.ml")
    file.write_bytes(oml.encode(records))
    return file


def recover(file, target, selector, stores, fail=False):
    args = [sys.executable, "-B", KIT / "tools/oml.py", "recover", file, "--out", target,
            "--select", "data/" + selector]
    for alias, path in stores.items():
        args.extend(["--store", f"{alias}={path}"])
    proc = subprocess.run(args, capture_output=True, timeout=30)
    check(proc.returncode == int(fail), f"Unexpected recovery result {proc.stderr!r}")
    check(target.exists() != fail, "Unexpected output publication")
    return json.loads(proc.stderr if fail else proc.stdout)


def compare(target, case, media, receipt):
    paths = sorted(p.relative_to(target).as_posix() for p in target.rglob("*") if p.is_file())
    expected = EXPECTED[case]
    check(paths == sorted(expected), f"{case} expected {expected}, got {paths}")
    check(sorted(x["path"] for x in receipt["verified"]) == paths, "Unexpected verified set")
    for path in paths:
        check((target / path).read_bytes() == media[path[5:]], "Byte substitution: " + path)
    return dict(paths=paths, verifiedBytes=sum(len(media[p[5:]]) for p in paths),
                sha256={p: sha256(media[p[5:]]).hexdigest() for p in paths},
                missing=[], extra=[], substitutions=[])


def png(rgb):
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 8, 8, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress((b"\0" + bytes(rgb) * 8) * 8)) + chunk(b"IEND", b""))


def photo(folder):
    media, entries = {}, []
    for card, (r, g, b) in [("A", (220, 60, 20)), ("B", (20, 60, 220))]:
        raw, side, thumb = card + "/IMG_0001.raw", card + "/IMG_0001.xmp", "previews/" + card + ".png"
        media[raw] = (bytes((r, g)) * 8 + bytes((g, b)) * 8) * 8
        media[side] = ('<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF '
                       'xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">'
                       '<rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" '
                       f'xmp:Label="Card {card}"/></rdf:RDF></x:xmpmeta>').encode()
        media[thumb] = png((r, g, b))
        entries.extend([entry(raw, "original", "application/octet-stream", asset=card, requires=[side]),
                        entry(side, "sidecar", "application/rdf+xml", asset=card),
                        entry(thumb, "preview", "image/png", asset=card, derived=raw, store="package")])
        put(folder / "data" / thumb, media[thumb])
    file = manifest(folder, "photography", media, entries)
    index = oml.inventory(oml.load(file))
    check({x["localPath"] for x in index["files"]} == {"data/" + p for p in media}, "Incomplete index")
    # No original or XMP file exists on disk when the preview is requested.
    preview = folder / "preview"
    receipt = recover(file, preview, "previews/B.png", {})
    small = compare(preview, "preview", media, receipt)
    shelf = folder / "shelf"
    for path, data in media.items():
        if not path.startswith("previews/"):
            put(shelf / path, data)
    target = folder / "photo"
    raw = "B/IMG_0001.raw"
    bad = folder / "wrong"
    put(bad / raw, media["A/IMG_0001.raw"])
    refused = recover(file, target, raw, {"shelf": bad}, fail=True)
    check("MISMATCH" in refused["error"], "Wrong card passed")
    receipt = recover(file, target, raw, {"shelf": shelf})
    return dict(inventory=len(index["files"]), previewWithoutShelf=small,
                sameLengthWrongCardRejected=True, selection=compare(target, "photo", media, receipt))


def finish(root, label):
    def render(filters):
        return mlt.run(root, "ffmpeg", "-nostdin", "-loglevel", "error", "-xerror",
                       "-protocol_whitelist", "file", "-i", label + ".mkv", "-an",
                       "-filter_threads", "1", "-vf", filters, "-pix_fmt", "rgb24",
                       "-f", "rawvideo", "pipe:1")

    plain = render("format=rgb24")
    look = "format=rgb24,lut3d=" + label + "/finish/look.cube"
    graded = render(look)
    captioned = render(look + ",subtitles=" + label + "/finish/caption.srt")
    size = 320 * 180 * 3
    check(len(plain) == len(graded) == len(captioned) == 24 * size, "Wrong finishing frame count")
    check(plain != graded, "LUT did not affect the picture")
    changed = [i for i in range(24) if graded[i*size:(i+1)*size] != captioned[i*size:(i+1)*size]]
    check(changed == list(range(6, 18)), f"Unexpected caption timing {changed}")
    return captioned, changed


def editorial(folder):
    sys.path.insert(0, str(KIT))
    try:
        from adapters.mlt import scan
    finally:
        sys.path.pop(0)
    source = KIT / "examples/complete/data"
    media = {name: (source / name).read_bytes() for name in mlt.HASHES}
    check(all(sha256(data).hexdigest() == mlt.HASHES[p] for p, data in media.items()), "Unknown edit input")
    a, b, tone = mlt.CARD_A, mlt.CARD_B, mlt.TONE
    edit, alt, sub, cube = "cut.mlt", "other.mlt", "finish/caption.srt", "finish/look.cube"
    media[alt] = media[edit].replace(b"cardB", b"cardA").replace(b"B/C0001", b"A/C0001")
    media[sub] = b"1\n00:00:00,250 --> 00:00:00,750\nCard B\n\n"
    media[cube] = b"LUT_3D_SIZE 2\n0 0 0\n0.7 0 0\n0 1 0\n0.7 1 0\n0 0 1\n0.7 0 1\n0 1 1\n0.7 1 1\n"
    for name, video in [(edit, b), (alt, a)]:
        check(scan(media[name]) == {"refs": [video, tone], "issues": []}, "Unexpected MLT dependencies")
    entries = [entry(name, "original", "video/mp4") for name in (a, b)] + [
        entry(tone, "original", "audio/wav"), entry(sub, "document", "application/x-subrip"),
        entry(cube, "document", "text/plain"),
        entry(alt, "edit", "application/xml", requires=[a, tone], store="package"),
        entry(edit, "edit", "application/xml", requires=[b, tone, sub, cube], store="package")]
    shelf = folder / "shelf"
    for row in entries:
        name = row["name"]
        put((folder / "data" if row["store"] == "package" else shelf) / name, media[name])
    file = manifest(folder, "editorial", media, entries)
    output = folder / "selected"
    receipt = recover(file, output, edit, {"shelf": shelf})
    selection = compare(output, "cut", media, receipt)
    render = folder / "render"
    render.mkdir()
    checks = io.StringIO()
    with redirect_stdout(checks):
        mlt.verify(render, source, output / "data")
    for name in (sub, cube):
        put(render / "original" / name, media[name])
        put(render / "restored" / name, (output / "data" / name).read_bytes())
    baseline, frames = finish(render, "original")
    restored, times = finish(render, "restored")
    check(baseline == restored and frames == times, "Finishing comparison failed")
    timing = dict(fps=24, frames=len(restored) // (320*180*3), samples=mlt.SAMPLES, captionFrames=len(times))
    check(timing == EXPECTED["render"], "Unexpected timing")
    return dict(selection=selection, cutsScanned=2, cutsRendered=1, timing=timing,
                renderer=mlt.run(render, "melt", "--version").decode().splitlines()[0],
                ffmpeg=mlt.run(render, "ffmpeg", "-version").decode().splitlines()[0],
                comparison=checks.getvalue().splitlines(), finishedRGB=sha256(restored).hexdigest(),
                captionFrameIndices=times)


def migration(folder):
    master, notes = "archive/master.bin", "archive/notes.txt"
    media = {master: bytes(range(256)) * 10240, notes: b"Synthetic master, take B.\n"}
    entries = [entry(master, "original", "application/octet-stream", requires=[notes], store="old"),
               entry(notes, "sidecar", "text/plain", store="old", asset=master)]
    first = manifest(folder, "migration", media, entries)
    moved = manifest(folder, "migration", media, entries, migrated=True)
    before, after = oml.load(first), oml.load(moved)
    oml.relink(before, after)
    check(all(after[k] == row for k, row in before.items() if row["kind"] != "project"),
          "File, asset or original copy identity changed")
    old, second, output = folder / "old", folder / "new", folder / "restored"
    # Leave a newer object at the old key. Never substitute it for revision-7.
    put(old / master, b"unrelated current version")
    unavailable = recover(first, output, master, {"old": old}, fail=True)
    check(sorted(unavailable["notChecked"]) == sorted(EXPECTED["archive"])
          and all(x.get("reason") == "unsupported-version" for x in unavailable["copies"]),
          "Requested version was silently substituted")
    # A separately protected source supplies the migration copy.
    seed = folder / "preserved"
    for path, data in media.items():
        put(seed / path, data)
    put(second / notes, media[notes])
    first_block = 1024 * 1024
    try:
        with (seed / master).open("rb") as src, (second / master).open("xb") as dest:
            dest.write(src.read(first_block))
            raise InterruptedError("Simulated transfer stop")
    except InterruptedError:
        check((second / master).stat().st_size == first_block, "No partial transfer")
    stores = {"old": old, "second": second}
    partial = recover(moved, output, master, stores, fail=True)
    check("MISMATCH" in partial["error"], "Partial transfer went undetected")
    # Preserve the failed artifact and retry from offset zero into a fresh file.
    (second / master).rename(second / "incomplete.bin")
    retry = second / "fresh.bin"
    with (seed / master).open("rb") as src, retry.open("xb") as dst:
        for block in iter(lambda: src.read(first_block), b""):
            dst.write(block)
    check(retry.read_bytes() == media[master], "Restarted transfer mismatch")
    retry.rename(second / master)
    receipt = recover(moved, output, master, stores)
    check({x["store"] for x in receipt["verified"]} == {"second"}, "Unexpected copy source")
    check(all((seed / name).read_bytes() == data for name, data in media.items()), "Seed changed")
    return dict(selection=compare(output, "archive", media, receipt), stableFileIds=sorted(
        k for k, row in before.items() if row["kind"] == "file"),
        oldVersion="revision-7", oldVersionStatus="unsupported-version",
        oldOnlyRecoveryRefused=True, simulatedStopBytes=first_block, truncatedRestoreRefused=True,
        retryOffset=0, verifiedStore="second", protectedSourceUnchanged=True,
        copyOutcomes=[{k: row[k] for k in ("path", "store", "outcome", "reason") if k in row}
                      for row in receipt["copies"]])


def run():
    check(oml.MAGIC == b"Open Media List 0.5\n", "Expected OML 0.5")
    result = dict(profile="0.5", scope="Synthetic local rehearsals only", python=platform.python_version(),
                  platform=platform.system(), expectationsSha256=sha256((HERE / "expectations.json").read_bytes()).hexdigest())
    for key, scenario in [("photography", photo), ("editorial", editorial), ("migration", migration)]:
        with TemporaryDirectory(prefix="oml-rehearsal-") as tmp:
            result[key] = scenario(Path(tmp).resolve())
    return result


if __name__ == "__main__":
    print(json.dumps(run(), indent=2))
