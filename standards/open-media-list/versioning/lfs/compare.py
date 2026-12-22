"""Offline control experiment for ordinary Git and Git LFS using the OML Two-Cards fixture."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
import oml

MANIFEST = "Two-Cards.ml"
EDIT = "data/cut.otio"
EXAMPLES = ROOT / "examples"


def check(condition, detail):
    if not condition:
        raise AssertionError(detail)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def inspect(repo, files):
    """Report logical file lengths. Git packs and filesystem allocation are out of scope."""
    actual, pointers = [], []
    pointer_bytes = payload_bytes = 0
    for name, f in sorted(files.items()):
        data = (repo / name).read_bytes()
        if digest(data) == f["sha256"]:
            check(len(data) == int(f["size"]), name)
            actual.append(name)
            payload_bytes += len(data)
        else:
            expected = ("version https://git-lfs.github.com/spec/v1\n"
                        f"oid sha256:{f['sha256']}\nsize {f['size']}\n").encode()
            check(data == expected, "Neither valid pointer nor media at " + name)
            pointers.append(name)
            pointer_bytes += len(data)
    cache = [p for p in (repo / ".git/lfs/objects").rglob("*") if p.is_file()]
    for item in cache:
        check(digest(item.read_bytes()) == item.name, "Corrupt LFS cache object")
    return dict(mediaFiles=len(actual), mediaBytes=payload_bytes, mediaPaths=actual,
                pointers=len(pointers), pointerBytes=pointer_bytes,
                cacheObjects=len(cache), cacheBytes=sum(p.stat().st_size for p in cache),
                cacheOids=sorted(item.name for item in cache))


def experiment(work):
    # Discard inherited repository settings, identity, credential and server configuration.
    env = dict(PATH=os.environ["PATH"], HOME=str(work), XDG_CONFIG_HOME=str(work / "config"),
               TMPDIR=str(work), GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull,
               GIT_ALLOW_PROTOCOL="file", GIT_TERMINAL_PROMPT="0", LC_ALL="C",
               GIT_AUTHOR_NAME="Local fixture", GIT_COMMITTER_NAME="Local fixture",
               GIT_AUTHOR_EMAIL="test@example.invalid", GIT_COMMITTER_EMAIL="test@example.invalid")

    def git(cwd, *args, skip=False, expect_failure=False):
        cmd_env = dict(env, GIT_LFS_SKIP_SMUDGE="1") if skip else env
        result = subprocess.run(["git", *args], cwd=cwd, env=cmd_env, timeout=60,
                                capture_output=True, text=True)
        check(bool(result.returncode) == expect_failure, (args, result.stdout, result.stderr))
        return result.stdout.strip()

    source = EXAMPLES / MANIFEST
    graph = oml.load(source)
    files = {f["path"]: f for f in graph.values() if f["kind"] == "file"}
    check(len(files) == 9, "Expected nine fixture files")
    check(len(oml.process(graph, None, {"media": EXAMPLES / "complete/data"})["verified"]) == 9,
          "Incomplete source fixture")
    report = dict(git=git(work, "version"), gitLfs=git(work, "lfs", "version"),
                  fixture=MANIFEST, manifestBytes=source.stat().st_size,
                  manifestSha256=digest(source.read_bytes()), selection=EDIT, network="none")

    for mode in ("ordinaryGit", "gitLfsDefault", "gitLfsSkipped"):
        lfs = mode != "ordinaryGit"
        skip = mode == "gitLfsSkipped"
        case = work / mode
        case.mkdir()
        author, remote, client = case / "author", case / "origin.git", case / "client"
        git(case, "init", "-b", "main", "--bare", remote)
        git(case, "init", "-b", "main", author)
        if lfs:
            git(author, "lfs", "install", "--local")
            git(author, "lfs", "track", "data/**")
        shutil.copyfile(source, author / MANIFEST)
        for name in files:
            (author / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(EXAMPLES / "complete" / name, author / name)
        git(author, "add", ".")
        git(author, "commit", "-m", "One sealed list and its nine payloads")
        git(author, "remote", "add", "origin", remote.as_uri())
        git(author, "push", "origin", "main")
        # Ensure the bare LFS remotes really contain all nine payloads.
        objects = [p for p in (remote / "lfs/objects").rglob("*") if p.is_file()]
        if lfs:
            check(sorted(p.name for p in objects) == sorted(f["sha256"] for f in files.values()),
                  "Bare remote is missing LFS objects")
            check(all(p.name == digest(p.read_bytes()) for p in objects), "Bad object on remote")
        config = ["-c", "filter.lfs.process=git-lfs filter-process",
                  "-c", "filter.lfs.required=true"] if lfs else []
        git(case, "clone", "--no-local", *config, remote.as_uri(), client, skip=skip)
        if lfs:
            git(client, "lfs", "install", "--local", *(["--skip-smudge"] if skip else []))
        check((client / MANIFEST).read_bytes() == source.read_bytes(), "Manifest differs")
        cloned = oml.load(client / MANIFEST)
        check(cloned == graph, "Changed OML graph")
        plan = oml.inventory(cloned, EDIT)
        selection = sorted(f["localPath"] for f in plan["files"])
        check(len(selection) == 4 and plan["declaredCoverageComplete"], "Unexpected dependency set")
        state = report[mode] = dict(manifestIdentical=True, clone=inspect(client, files))
        check(not git(client, "status", "--porcelain"), "Fresh clone unexpectedly dirty")
        state["gitStatusCleanAtClone"] = True
        state["remoteLfsObjects"] = len(objects)
        state["remoteLfsBytes"] = sum(p.stat().st_size for p in objects)
        if not skip:
            check(state["clone"]["cacheObjects"] == (9 if lfs else 0), "Unexpected initial LFS cache")
            check(state["clone"]["mediaPaths"] == sorted(files), "Git did not deliver all files")
            check(len(oml.process(cloned, None, {"media": client / "data"})["verified"]) == 9,
                  "Incomplete full checkout")
        else:
            check(state["clone"]["cacheObjects"] == state["clone"]["mediaFiles"] == 0,
                  "LFS clone was already hydrated")
            try:
                oml.process(cloned, EDIT, {"media": client / "data"})
            except oml.Invalid as error:
                check(str(error).startswith("MISMATCH:"), str(error))
                state["pointersRejectedByOML"] = True
            else:
                raise AssertionError("Pointer-only files passed media verification")
            git(client, "lfs", "fetch", "--include=" + ",".join(selection), "--exclude=", "origin", "main")
            fetched = state["afterFetch"] = inspect(client, files)
            check(fetched["mediaFiles"] == 0, "Fetch unexpectedly updated the checkout")
            check(fetched["cacheOids"] == sorted(files[n]["sha256"] for n in selection),
                  "LFS fetch returned the wrong objects")
            git(client, "lfs", "checkout", *selection)
            hydrated = state["afterCheckout"] = inspect(client, files)
            check(hydrated["mediaPaths"] == selection and hydrated["cacheOids"] == fetched["cacheOids"],
                  "LFS checkout changed more than the selection")
            # A local file transfer can share an inode. Never imply physical independence.
            state["cacheObjectsSharingRemoteInode"] = sum(
                (client / ".git" / p.relative_to(remote)).samefile(p)
                for p in objects if p.name in fetched["cacheOids"])
            # Disconnect this disposable local remote. A cached selection still works.
            remote.rename(case / "offline.git")
            git(client, "lfs", "fetch", "--include=data/A/C0001.MP4", "--exclude=",
                "origin", "main", expect_failure=True)
            check(inspect(client, files) == hydrated, "Disconnected remote delivered new bytes")
            state["uncachedFetchFailedWithoutRemote"] = True

        results = oml.process(cloned, EDIT, {"media": client / "data"})
        check(sorted(v["path"] for v in results["verified"]) == selection, "Selection mismatch")
        check(not git(client, "status", "--porcelain"), "Unexpected worktree changes")
        state["gitStatusCleanAfterSelection"] = True
        state["verifiedSelection"] = len(results["verified"])
        state["omlVerifiedSha512"] = sum("sha512" in files[n] for n in selection)
        check(state["verifiedSelection"] == state["omlVerifiedSha512"] == 4, "Missing dual checksums")
        state["selectionBytes"] = sum(int(files[n]["size"]) for n in selection)
        hashes = {name: digest((client / name).read_bytes()) for name in selection}
        check(hashes == report.setdefault("selectedSha256", hashes), "Selection bytes differ")
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--scratch", type=Path, help="existing directory for the isolated repositories")
    args = parser.parse_args()
    with TemporaryDirectory(dir=args.scratch) as tmp:
        print(json.dumps(experiment(Path(tmp).resolve()), indent=2))
