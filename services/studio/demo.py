"""Run a temporary two-shot review locally with no cloud credentials."""

import argparse
import shutil
import subprocess
import tempfile
from pathlib import Path
from uuid import uuid4

import media
import review
import uvicorn
from store import HERE, Vault, oml, sha


def comparison(vault, folder):
    """Build a genuine second revision of the bundled synthetic clip in scratch space."""
    examples = HERE.parents[1] / "examples"
    source = examples / "oml-review"
    original = vault.publish(source / "Project.ml")["revision"]
    media.index(vault, original)
    records = oml.parse((source / "Project.ml").read_bytes())
    target = folder / "edit"
    (target / "data").mkdir(parents=True)
    shutil.copyfile(source / "data/Captions.srt", target / "data/Captions.srt")
    clip = "data/Sequence.mp4"
    subprocess.run(
        [
            "ffmpeg",
            "-nostdin",
            "-v",
            "error",
            "-i",
            str(source / clip),
            "-vf",
            "hue=s=0",
            "-c:v",
            "libx264",
            "-c:a",
            "copy",
            str(target / clip),
        ],
        check=True,
    )
    movie = next(r for r in records if r.get("path") == clip)
    old_fid, fid = movie["id"], uuid4().urn
    data = (target / clip).read_bytes()
    movie.update(id=fid, size=str(len(data)), sha256=sha(data))
    for row in records:
        if row["kind"] == "project":
            row.update(parent=[original], revision=uuid4().urn)
        if row["kind"] == "copy" and row["file"] == old_fid:
            row.update(file=fid, id=uuid4().urn)
    path = target / "Project.ml"
    path.write_bytes(oml.encode(records))
    rev = vault.publish(path)["revision"]
    media.index(vault, rev)
    media.annotate(vault, rev, fid, examples / "oml-source/metadata.json")
    return rev, fid, original, old_fid


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8765)
    parser.add_argument(
        "--check",
        action="store_true",
        help="Test the example without opening the listener",
    )
    options = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        v = Vault(Path(tmp) / "vault")
        rev, fid, original, old_fid = comparison(v, Path(tmp))
        print("Caption search", media.search(v, rev, "timing"), flush=True)
        grant = review.invite(
            v,
            rev,
            [fid],
            "approver",
            brand="Kehpt · Colour review",
            proxy=True,
            handle="director",
            attachments=True,
            comparisons=[(fid, original, old_fid)],
        )
        editor = review.invite(
            v,
            rev,
            [fid],
            "reviewer",
            brand="Kehpt · Colour review",
            handle="editor",
            attachments=True,
        )
        if options.check:
            print(v.check(original), v.check(rev))
            return
        print("Temporary review. Changes are discarded on exit.", flush=True)
        for handle, link in (("director", grant), ("editor", editor)):
            print(
                f"@{handle}  http://127.0.0.1:{options.port}/" + link["fragment"],
                flush=True,
            )
        uvicorn.run(
            review.app(v),
            host="127.0.0.1",
            port=options.port,
            proxy_headers=False,
            access_log=False,
        )


if __name__ == "__main__":
    main()
