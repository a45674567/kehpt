"""Offline DataLad interoperability exercise for this kit's trusted fixture only."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

KIT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(KIT / "tools"))
import oml

SOURCE = KIT / "examples/complete"
EDIT = "data/cut.otio"
EXPECTED = ["data/B/C0001.MP4", "data/B/C0001.XML", EDIT, "data/sound/tone.wav"]
ALL = sorted(EXPECTED + ["data/A/C0001.MP4", "data/A/C0001.XML", "data/cut.mlt",
                         "data/proxies/A.mp4", "data/proxies/B.mp4"])
COMMAND = "sha256sum -- {inputs} > {outputs}"
RECEIPT = "receipt.sha256"


def expect(condition, message):
    if not condition:
        raise RuntimeError(message)


def exercise(work):
    # Keep even Git's parent-repository discovery inside the temporary area.
    home = work / "home"
    home.mkdir()
    (home / ".gitconfig").write_text(
        "[user]\n name = DataLad fixture\n email = fixture@example.invalid\n"
        "[init]\n defaultBranch = main\n", encoding="utf-8")
    env = dict(PATH=os.environ["PATH"], HOME=str(home), LANG="C.UTF-8", TZ="UTC",
               TMPDIR=str(work), XDG_CACHE_HOME=str(home / ".cache"),
               GIT_ALLOW_PROTOCOL="file", GIT_TERMINAL_PROMPT="0", GIT_CONFIG_NOSYSTEM="1",
               GIT_CEILING_DIRECTORIES=str(work.parent), DATALAD_LOG_LEVEL="warning",
               DATALAD_CHECK_FOR_UPDATES="false", PYTHONDONTWRITEBYTECODE="1")

    def command(cwd, *args, code=0):
        proc = subprocess.run(args, cwd=cwd, env=env, stdin=subprocess.DEVNULL,
                              timeout=120, capture_output=True)
        if proc.returncode != code:
            raise RuntimeError(f"{args}: {proc.stdout[-1500:]!r} {proc.stderr[-1500:]!r}")
        return proc.stdout

    def rows(cwd, *args):
        return [json.loads(line) for line in command(cwd, *args).splitlines() if line]

    def dl(cwd, *args):
        return rows(cwd, "datalad", "-f", "json", *args)

    def git(cwd, *args):
        return command(cwd, "git", *args).decode().strip()

    def here(cwd):
        return {r["file"]: int(r["bytesize"]) for r in
                rows(cwd, "git", "annex", "find", "--in=here", "--json")}

    def status(events, action):
        return [e["status"] for e in events if e["action"] == action]

    def fetched(cwd, events):
        return sorted(Path(e["path"]).relative_to(cwd).as_posix() for e in events
                      if e["action"] == "get" and e["status"] == "ok")

    git(work, "init", "-q")
    git(work, "commit", "-q", "--allow-empty", "-m", "Isolate the exercise")
    versions = dict(python=sys.version.split()[0], git=git(work, "--version"),
                    annex=git(work, "annex", "version", "--raw"),
                    datalad=command(work, "datalad", "--version").decode().strip())

    src, clone, replay, plain = [work / n for n in ("src", "clone", "replay", "plain")]
    dl(work, "create", str(src))
    # Check the shipped files before copying. Never clone or execute supplied repositories.
    graph = oml.load(SOURCE / "Project.ml")
    files, pending = oml.select(graph)
    expect(not pending and [r["path"] for r in files] == ALL, "Unexpected fixture inventory")
    for record in files:
        path = record["path"]
        (src / path).parent.mkdir(parents=True, exist_ok=True)
        with oml.opened(SOURCE, path) as inp, (src / path).open("xb") as out:
            oml.check_bytes(inp, record, out)
    manifest = (SOURCE / "Project.ml").read_bytes()
    (src / "Project.ml").write_bytes(manifest)
    external = (KIT / "examples/Two-Cards.ml").read_bytes()
    (src / "Two-Cards.ml").write_bytes(external)
    with (src / ".gitattributes").open("a", encoding="ascii") as config:
        config.write("\n* annex.backend=SHA256E\n/Project.ml annex.largefiles=nothing -text -filter\n"
                     "/Two-Cards.ml annex.largefiles=nothing -text -filter\n")
    saved = dl(src, "save", "-m", "Save fixture and readable inventory")
    expect(status(saved, "save") == ["ok"], "Missing save")
    sizes = here(src)
    expect(sizes == {r["path"]: int(r["size"]) for r in files}, "Unexpected annex inventory")
    for path in ALL:
        expect(git(src, "annex", "lookupkey", path).startswith("SHA256E-"), "Wrong backend")

    dl(work, "clone", str(src), str(clone))
    before = here(clone)
    expect(not before, "Clone already has payloads")
    # Redirect only this disposable clone to an absent local origin.
    git(clone, "remote", "set-url", "origin", str(work / "missing"))
    attempt = json.loads(command(clone, "datalad", "-f", "json", "get", "--", EDIT, code=1))
    expect(attempt["status"] == "error" and not here(clone), "Unexpected offline retrieval")
    blob = command(clone, "git", "show", "HEAD:Project.ml")
    expect(blob == manifest and (clone / "Project.ml").read_bytes() == blob
           and not (clone / "Project.ml").is_symlink(), "List must survive in ordinary Git")
    outside = command(clone, "git", "show", "HEAD:Two-Cards.ml")
    expect(outside == external and (clone / "Two-Cards.ml").read_bytes() == outside
           and not (clone / "Two-Cards.ml").is_symlink(), "External list differs")
    # Use only ordinary list bytes with the clone's origin still unavailable.
    plain.mkdir()
    (plain / "Project.ml").write_bytes(blob)
    local_graph = oml.load(plain / "Project.ml")
    (plain / "Two-Cards.ml").write_bytes(outside)
    external_graph = oml.load(plain / "Two-Cards.ml")
    oml.relink(local_graph, external_graph)
    selected, gaps = oml.select(external_graph, EDIT)
    package_files, package_gaps = oml.select(local_graph, EDIT)
    expect(not package_gaps and [r["id"] for r in selected] == [r["id"] for r in package_files],
           "Revisions disagree about the selected representations")
    expect(all(r.get("store") != "package" for r in external_graph.values()), "Expected external copies")
    paths = [f["path"] for f in selected]
    # Allow only these literal fixture paths as command inputs to DataLad run.
    expect(not gaps and paths == EXPECTED, "Selection differs from the independent answer key")

    git(clone, "remote", "set-url", "origin", str(src))
    first = dl(clone, "get", "--", EDIT)
    one = here(clone)
    expect(fetched(clone, first) == [EDIT] and one == {EDIT: sizes[EDIT]}, "Edit-only get")
    more = dl(clone, "get", "--", *paths)
    present = here(clone)
    expect(fetched(clone, more) == sorted(set(paths) - {EDIT}), "Wrong additional paths")
    expect(present == {p: sizes[p] for p in paths}, "Wrong final selection")

    # The native recovery reader rejects symlinks. Materialize regular files only
    # from the private annex created above, then check them without an annex.
    objects = (clone / ".git/annex/objects").resolve(strict=True)
    verified = []
    for record in selected:
        path = record["path"]
        target = (clone / path).resolve(strict=True)
        expect(target.is_relative_to(objects) and target.is_file(), "Unexpected annex target")
        scratch_file = work / "staged" / path
        scratch_file.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(target, scratch_file)
        with oml.opened(work / "staged", path) as stream:
            oml.check_bytes(stream, record)
        verified.append(path)

    # A new clone receives the run record but starts without its inputs or receipt.
    inputs = [arg for path in paths for arg in ("-i", path)]
    executed = dl(src, "run", "-m", "Digest the selected files", *inputs, "-o", RECEIPT, COMMAND)
    expect(status(executed, "run") == ["ok"] and status(executed, "save") == ["ok"],
           "Expected a saved run")
    run_id = git(src, "rev-parse", "HEAD")
    expected = "".join(f'{f["sha256"]}  {f["path"]}\n' for f in selected).encode()
    expect((src / RECEIPT).read_bytes() == expected, "Receipt mismatch")
    dl(work, "clone", str(src), str(replay))
    expect(not here(replay) and git(replay, "rev-parse", "HEAD") == run_id,
           "Expected fresh replay clone")
    entry, = dl(replay, "rerun", "--report", "HEAD")
    info = entry["run_info"]
    expect(entry["rerun_action"] == "run" and info["cmd"] == COMMAND and info["inputs"] == paths
           and info["outputs"] == [RECEIPT] and info["pwd"] == "." and info["exit"] == 0
           and not info["extra_inputs"], "Refusing an unexpected recorded command")
    again = dl(replay, "rerun", "HEAD")
    expect(status(again, "run") == ["ok"] and fetched(replay, again) == paths,
           "Wrong replay inputs")
    expect((replay / RECEIPT).read_bytes() == expected and
           here(replay) == {**present, RECEIPT: len(expected)}, "Unexpected replay result")
    unchanged = git(replay, "rev-parse", "HEAD") == run_id
    expect(unchanged and not git(replay, "status", "--porcelain"), "Unexpected changes")
    return {
        "versions": versions,
        "save": {"status": status(saved, "save"), "backend": "SHA256E",
                 "dataFiles": len(sizes), "dataBytes": sum(sizes.values())},
        "clone": {"header": blob.splitlines()[0].decode(), "plainGitBlobMatches": blob == manifest,
                  "manifestSHA256": hashlib.sha256(blob).hexdigest(), "annexFilesHere": len(before)},
        "originUnavailable": {"getStatus": attempt["status"], "externalGitBlobMatches": outside == external,
                              "externalSHA256": hashlib.sha256(outside).hexdigest(),
                              "matchingSelectionAcrossRevisions": True},
        "editGet": one,
        "selectedGet": {"additionalPaths": fetched(clone, more), "totalBytesHere": sum(present.values()),
                        "plainVerified": verified},
        "run": {k: info[k] for k in ("cmd", "inputs", "outputs", "exit")},
        "rerun": {"getPaths": fetched(replay, again), "runStatus": status(again, "run"),
                  "saveStatus": status(again, "save"), "sameCommit": unchanged,
                  "sameReceipt": (replay / RECEIPT).read_bytes() == expected,
                  "receiptSHA256": hashlib.sha256(expected).hexdigest()}
    }


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="oml-datalad-") as folder:
        results = exercise(Path(folder).resolve())
    print(json.dumps(results, indent=2))
