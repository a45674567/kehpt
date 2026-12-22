"""Check a local Studio delivery using Python and the standalone OML reader."""

import argparse
import json
import re
import sys
from pathlib import Path

import feedback

sys.path.insert(
    0, str(Path(__file__).resolve().parents[2] / "standards/open-media-list/tools")
)
import oml


def require(condition, message):
    if not condition:
        raise ValueError(message)


def read(root, name, limit, expected=None):
    with oml.opened(root, name) as stream:
        data = stream.read(limit + 1)
    require(len(data) <= limit, f"Reader limit exceeded for {name}")
    if expected is not None:
        require(feedback.digest(data) == expected, f"Digest mismatch for {name}")
    return data


def verify(root, receipt_sha256=None):
    """Read a stable local directory. No routing lookup, writes or network access."""
    raw = read(root, "Receipt.json", 65536, receipt_sha256)
    receipt = json.loads(raw)
    for key in ("listSha256", "feedbackSha256"):
        require(re.fullmatch("[0-9a-f]{64}", receipt[key]), "Invalid receipt checksum")
    graph = oml.validate(
        oml.parse(read(root, "Package/Project.ml", oml.LIMIT, receipt["listSha256"]))
    )
    project = next(r for r in graph.values() if r["kind"] == "project")
    rev = project["revision"]
    files, gaps = oml.select(graph)
    require(
        not gaps and len(files) == receipt["files"] and rev == receipt["revision"],
        "Incomplete or different package",
    )
    embedded = {c["file"] for c in graph.values() if c.get("store") == "package"}
    for f in files:
        require(f["id"] in embedded, "Missing package copy")
        with oml.opened(root, "Package/" + f["path"]) as stream:
            oml.check_bytes(stream, f)

    notes = json.loads(read(root, "Feedback.json", 64 << 20, receipt["feedbackSha256"]))
    require(
        notes["revision"] == rev and notes["timebase"] == "1/1000",
        "Wrong feedback revision or timebase",
    )
    events = notes["events"]
    require(len(events) == receipt["events"], "Event count mismatch")
    ids = {}
    expected = set()
    for event in events:
        eid, fid = event["id"], event["fid"]
        require(
            re.fullmatch("[0-9a-f]{32}", eid) and eid not in ids,
            "Invalid or duplicate event",
        )
        ids[eid] = fid
        require(
            event["rev"] == rev
            and event["internal"] == 0
            and fid in embedded
            and event["digest"] == graph[fid]["sha256"],
            "Unrelated or internal feedback",
        )
        if "attachment" in event:
            item = event["attachment"]
            name = eid + "." + feedback.extension(item["name"])
            path = "Attachments/" + name
            require(
                item["path"] == path and event["kind"] == "comment",
                "Wrong attachment link",
            )
            require(
                re.fullmatch("[0-9a-f]{64}", item["sha256"]),
                "Invalid attachment checksum",
            )
            data = read(root, path, feedback.MAX_FILE, item["sha256"])
            require(len(data) == item["bytes"] and data, "Wrong attachment size")
            expected.add(name)
    for event in events:
        if event["parent"]:
            require(ids.get(event["parent"]) == event["fid"], "Unlinked reply")
    require(len(expected) == receipt.get("attachments", 0), "Attachment count mismatch")
    folder = root / "Attachments"
    require(not folder.is_symlink(), "Linked attachment directory")
    names = {p.name for p in folder.iterdir()} if folder.exists() else set()
    require(names == expected, "Unexpected or missing attachment")
    return {
        "revision": rev,
        "verifiedFiles": len(files),
        "verifiedEvents": len(events),
        "verifiedAttachments": len(expected),
        "attachmentsOmitted": receipt.get("attachmentsOmitted", 0),
        "receiptSha256": feedback.digest(raw),
        "checkedAgainstSuppliedDigest": receipt_sha256 is not None,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument(
        "--receipt-sha256", help="Expected Receipt.json SHA-256 obtained independently"
    )
    args = parser.parse_args()
    try:
        print(json.dumps(verify(args.directory, args.receipt_sha256), indent=2))
    except (
        ValueError,
        OSError,
        KeyError,
        TypeError,
        AttributeError,
        RecursionError,
    ) as exc:
        parser.exit(1, f"Delivery check failed: {exc}\n")


if __name__ == "__main__":
    main()
