"""Cold local clone comparison using only the bundled synthetic fixture."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

KIT = Path(__file__).resolve().parents[1]
MEDIA = KIT / "examples/complete"
CUT = "data/cut.otio"
WAV = "data/sound/tone.wav"
# Fixed acceptance key from the source file bytes, independent of all selectors.
SHA = {
    "data/A/C0001.MP4": "5106227382dbba5ebc125d9e62496d8310b5109e7c8aaf57fbbd383b3d0c54e5",
    "data/A/C0001.XML": "5f6475733ec538d4abbc1d0c02bd660bcec706a55fd4ed2155fd35402cc5b187",
    "data/B/C0001.MP4": "88b4d9fd39b093b4b445c268d37ec3890f3bf15a0e0e4d0d3f3c1a40552c573c",
    "data/B/C0001.XML": "2ed73aeabe32b5ab573b2015c0d7467ced13ff427514dcda234d78320375acd7",
    WAV: "29064efa631f7dcaa1e429ecb662939c8528d85e5c066205b80bcf021e393adc",
    CUT: "959b6ba8f20d26202a188a9dc0af4963f349c602d300b66e805f9aaea842d4f8",
}
REVISED = "c79263664c8769c2721185288e7f542d3ff853ccbe02f366b96a9d067b5f5ca8"
CASES = ("correct", "omittedWav", "staleB")
METHODS = ("previous", "tags", "parallel", "checklist", "cache", "embedded", "direct")
sys.path.insert(0,str(KIT/'annex'))
import recover
PARSER = recover.parser()


def truth(case):
    card = "A" if case == "staleB" else "B"
    wanted = [CUT, WAV, f"data/{card}/C0001.MP4", f"data/{card}/C0001.XML"]
    return {p: REVISED if p == CUT and card == "A" else SHA[p] for p in wanted}


def need(value, message):
    if not value:
        raise RuntimeError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def run(folder, *args, allow_failure=False):
    result = subprocess.run(args, cwd=folder, env=ENV, stdin=subprocess.DEVNULL,
                            capture_output=True, timeout=120)
    if result.returncode and not allow_failure:
        raise RuntimeError(f"{args} failed: {result.stderr[-800:]!r} {result.stdout[-600:]!r}")
    return result


def git(folder, *args):
    return run(folder, "git", *args).stdout.decode().strip()


def identity(repo):
    git(repo, "config", "user.name", "Local comparison")
    git(repo, "config", "user.email", "comparison@example.invalid")


def cached(repo):
    rows = git(repo, "annex", "find", "--in=here", "--json")
    return {row["file"]: row for row in map(json.loads, rows.splitlines())}


def make_list(case, folder, cut):
    sys.path.insert(0, str(KIT / "tools"))
    import oml
    sys.path.pop(0)
    source = KIT / "examples/Two-Cards.ml"
    if case == "correct":
        return source
    graph = oml.load(source)
    project = next(r for r in graph.values() if r["kind"] == "project")
    project.update(parent=[project["revision"]], revision=oml.fresh())
    edit = next(r for r in graph.values() if r.get("path") == CUT)
    if case == "omittedWav":
        edit["requires"] = [key for key in edit["requires"] if graph[key]["path"] != WAV]
    else:
        # Revise the edit bytes and copy ID, deliberately leave B in the dependency graph.
        copy = next(r for r in graph.values() if r.get("file") == edit["id"])
        records = [r for r in graph.values() if r.get("copy") != copy["id"]]
        edit.update(id=oml.fresh(), sha256=digest(cut), sha512=hashlib.sha512(cut).hexdigest())
        copy.update(id=oml.fresh(), file=edit["id"])
        graph = {r["id"]: r for r in records}
    output = folder / (case + ".ml")
    output.write_bytes(oml.encode(graph.values()))
    return output


def prepare(folder, case):
    repo = folder / ("source-" + case)
    run(folder, "datalad", "create", str(repo))
    identity(repo)
    shutil.copytree(MEDIA / "data", repo / "data")
    cut = (repo / CUT).read_bytes()
    if case == "staleB":
        cut = cut.replace(b"B/C0001.MP4", b"A/C0001.MP4")
        (repo / CUT).write_bytes(cut)
    need(all(digest((repo / p).read_bytes()) == h for p, h in truth(case).items()), "Fixture changed")
    with (repo / ".gitattributes").open("a") as f:
        f.write("\n* annex.backend=SHA256E\n")
    run(repo, "datalad", "save", "-m", "Store the synthetic media")
    inventory = cached(repo)
    need(len(inventory) == 9 and all(r["backend"] == "SHA256E" for r in inventory.values()),
         "Expected nine SHA256E payloads")
    # These manually prepared control selections never read a list or its plan.
    selected = ["data/cut.otio", "data/B/C0001.MP4", "data/B/C0001.XML"]
    if case != "omittedWav":
        selected.append("data/sound/tone.wav")
    checklist = folder / (case + ".txt")
    checklist.write_text("\n".join(selected) + "\n", encoding="ascii")
    git(repo, "annex", "metadata", "--set", "selection=job", "--", *selected)
    return repo, git(repo, "rev-parse", "HEAD"), checklist, make_list(case, folder, cut)


def control(repo, method, checklist, out):
    if method == "parallel":
        paths = checklist.read_text(encoding="ascii").splitlines()
        event = run(repo, "git", "annex", "get", "--json", "--from=origin", "-J4", "--", *paths)
        rows = list(map(json.loads, event.stdout.splitlines()))
        need(sorted(r["file"] for r in rows if r["success"]) == sorted(paths), "Parallel get failed")
    elif method == "tags":
        event = run(repo, "git", "annex", "get", "--json", "--from=origin", "--metadata", "selection=job")
        rows = list(map(json.loads, event.stdout.splitlines()))
        need(rows and all(r["success"] for r in rows), "Incomplete tag retrieval")
        paths = [r["file"] for r in rows]
    else:
        paths = checklist.read_text(encoding="ascii").splitlines()
        event = run(repo, "datalad", "-f", "json", "get", "-s", "origin", "--", *paths)
        rows = list(map(json.loads, event.stdout.splitlines()))
        need(len(rows) == len(paths) and all(r["status"] == "ok" for r in rows), "Get failed")
    # Same ordinary file handout. Independently compare source and staged digests
    # with the annex key. No OML code or expected-path oracle here.
    stage = out.with_name("stage")
    objects = (repo / ".git/annex/objects").resolve(strict=True)
    for p in paths:
        src = (repo / p).resolve(strict=True)
        need(src.is_relative_to(objects) and src.is_file(), "Unexpected object")
        data = src.read_bytes()
        need(src.name.split(".", 1)[0] == f"SHA256E-s{len(data)}--{digest(data)}", "Bad key")
        target = stage / p
        target.parent.mkdir(exist_ok=True, parents=True)
        target.write_bytes(data)
        need(digest(target.read_bytes()) == digest(data), "Copy mismatch")
    stage.rename(out)
    return event.returncode, None


def elapsed(start):
    return round((time.perf_counter() - start) * 1000, 2)


def flat_otio_missing(edit_bytes, names):
    # Blind to the prepared selectors, answer key and OML. This diagnostic uses
    # only the two-track Clip.2 fixture and compares strings without opening URLs.
    required = set()
    for track in json.loads(edit_bytes)["tracks"]["children"]:
        for clip in track["children"]:
            media = clip["media_references"][clip["active_media_reference_key"]]
            path = "data/" + media["target_url"]
            required.add(path)
            if path.endswith(".MP4"):
                required.add(path[:-4] + ".XML")
    return sorted(required - set(names))


def compare(actual, wanted):
    return dict(missing=sorted(wanted.keys() - actual.keys()), extra=sorted(actual.keys() - wanted.keys()),
                wrong=sorted(p for p in actual.keys() & wanted.keys() if actual[p] != wanted[p]))


def trial(folder, case, method, prepared, cycle):
    origin, pin, checklist, manifest = prepared
    repo, out = folder / "receiver", folder / "output"
    start = time.perf_counter()
    run(folder, "datalad", "clone", str(origin), str(repo))
    clone_ms = elapsed(start)
    identity(repo)
    need(not cached(repo) and git(repo, "rev-parse", "HEAD") == pin, "Expected empty clone at pin")
    start = time.perf_counter()
    if method in ("previous","cache","embedded","direct"):
        args = ["recover", str(manifest), "--repo", str(repo), "--commit", pin, "--from", "origin",
                "--alias", "media", "--select", CUT, "--out", str(out), "--audit", "--paired-xml"]
        if method == "embedded":
            receipt = {}
            try:
                recover.execute(PARSER.parse_args(args), receipt)
                code = 0
            except recover.Blocked as e:
                receipt["error"] = str(e)
                code = 1
            json.dumps(receipt)
        else:
            if method == "direct":
                args.append("--direct")
            prefix = [sys.executable, "-B","-S", KIT/"comparison/previous.py"] if method == "previous" else ["sh",KIT/"oml"]
            cmd = run(folder, *prefix, *args, allow_failure=True)
            code = cmd.returncode
            receipt = json.loads(cmd.stderr if code else cmd.stdout)
        audit = receipt["audit"]
        need(receipt["preflight"] == "passed" and isinstance(audit, dict)
             and all(r["destination"] == "verified" for r in receipt["files"]), str(receipt))
    else:
        code, audit = control(repo, method, checklist, out)
    duration = elapsed(start)

    # Independent referee, outside timing. Inspect actual bytes even on a blocked publication.
    wanted = truth(case)
    annex = cached(repo)
    payload = sum(int(r["bytesize"]) for r in annex.values())
    inspected = {p: digest((repo / p).read_bytes()) for p in annex}
    output = {}
    read_bytes = payload
    edit_bytes = None
    if out.exists():
        for item in out.rglob("*"):
            need(not item.is_symlink(), "Linked output")
            if item.is_file():
                data = item.read_bytes()
                output[item.relative_to(out).as_posix()] = digest(data)
                if item.relative_to(out).as_posix() == CUT:
                    edit_bytes = data
                read_bytes += len(data)
        if method != "direct":
            need(output == inspected, "Published output differs from cache")
    guard = flat_otio_missing(edit_bytes, output) if edit_bytes else None
    extra_read = 0
    selected = checklist.read_text(encoding="ascii").splitlines()
    sources = {p:digest((origin/p).read_bytes()) for p in selected}
    need(inspected == ({} if method == "direct" else sources), "Unexpected cache")
    need(output == (sources if case == "correct" or not audit else {}), "Bad handover")
    need((output == wanted) == (case == "correct"), "Unexpected exactness")
    selected_bytes = sum((origin/p).stat().st_size for p in selected)
    if audit:
        need(audit["ok"] == (case=="correct") == (code==0), "Unexpected audit")
        extra_read = (origin/CUT).stat().st_size + len((set(audit["required"]) & sources.keys()) - {CUT})
    return dict(cycle=cycle, case=case, method=method, cloneMs=clone_ms, recoveryMs=duration,
                exitCode=code, published=out.exists(), exactTask=output == wanted,
                cachedPaths=sorted(annex), cachedErrors=compare(inspected, wanted) if method != "direct" else None,
                outputErrors=compare(output, wanted) if out.exists() else None,
                auditMissing=audit["missing"] if audit else None, flatOtioMissing=guard,
                cachedPayloadBytes=payload, selectedBytes=selected_bytes,
                stagingReadBytes=2 * selected_bytes, auditReadBytes=extra_read, refereeReadBytes=read_bytes)


def main(work, cycles):
    global ENV
    home = work / "home"
    home.mkdir()
    ENV = dict(PATH=os.environ["PATH"], HOME=str(home), TMPDIR=str(work),
               LANG="C.UTF-8", TZ="UTC", GIT_ALLOW_PROTOCOL="file", GIT_CONFIG_NOSYSTEM="1",
               GIT_CEILING_DIRECTORIES=str(work.parent), GIT_TERMINAL_PROMPT="0",
               DATALAD_LOG_LEVEL="warning", PYTHONDONTWRITEBYTECODE="1")
    (home / ".gitconfig").write_text("[user]\n name = Comparison\n email = comparison@example.invalid\n"
                                     "[init]\n defaultBranch = main\n")
    git(work, "init", "-q")
    git(work, "commit", "-q", "--allow-empty", "-m", "Isolate local work")
    tasks = {case: prepare(work, case) for case in CASES}
    results = []
    for cycle in range(cycles):
        for case in CASES:
            if cycle and case != "correct":
                continue
            for pos in range(len(METHODS)):
                method = METHODS[(pos + cycle + CASES.index(case)) % len(METHODS)]
                folder = work / str(len(results))
                folder.mkdir()
                result = trial(folder, case, method, tasks[case], cycle + 1)
                print(case, method, result["exitCode"], result["recoveryMs"], file=sys.stderr, flush=True)
                results.append(result)
    return dict(python=sys.version.split()[0], git=git(work, "--version"),
                annex=git(work, "annex", "version", "--raw"),
                datalad=run(work, "datalad", "--version").stdout.decode().strip(),
                manifestHeader=tasks["correct"][3].read_bytes().splitlines()[0].decode(),
                manifestSHA256=digest(tasks["correct"][3].read_bytes()),
                answers={case: truth(case) for case in CASES}, trials=results)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--cycles", type=int, choices=(1, 7), default=7)
    args = cli.parse_args()
    with tempfile.TemporaryDirectory(prefix="comparison-") as tmp:
        report = main(Path(tmp).resolve(), args.cycles)
    print(json.dumps(report, indent=2))
