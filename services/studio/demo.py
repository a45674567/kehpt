"""Run a temporary two-shot review locally with no cloud credentials."""

import argparse
import tempfile
from pathlib import Path

import media
import review
import uvicorn
from store import HERE, Vault


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8765)
    parser.add_argument(
        "--check",
        action="store_true",
        help="Test the example without opening the listener",
    )
    options = parser.parse_args()
    examples = HERE.parents[1] / "examples"
    with tempfile.TemporaryDirectory() as tmp:
        v = Vault(Path(tmp) / "vault")
        rev = v.publish(examples / "oml-review/Project.ml")["revision"]
        media.index(v, rev)
        fid = media.search(v, rev, "Sequence.mp4")[0]["fid"]
        media.annotate(v, rev, fid, examples / "oml-source/metadata.json")
        print("Caption search", media.search(v, rev, "timing"), flush=True)
        grant = review.invite(
            v, rev, [fid], "approver", brand="Kehpt · Timing review", proxy=True
        )
        if options.check:
            print(v.check(rev))
            return
        print("Temporary review. Changes are discarded on exit.", flush=True)
        print(f"http://127.0.0.1:{options.port}/" + grant["fragment"], flush=True)
        uvicorn.run(
            review.app(v),
            host="127.0.0.1",
            port=options.port,
            proxy_headers=False,
            access_log=False,
        )


if __name__ == "__main__":
    main()
