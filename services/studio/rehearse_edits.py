"""Rehearse two caption saves and recover from an isolated, point-in-time backup."""

import argparse
import json
import shutil
import tempfile
import time
from pathlib import Path

import edits
import review
from store import HERE, Vault, require, sha, snapshot

SAMPLE = HERE.parents[1] / "examples/oml-review"
KEY = "data/Captions.srt"


def elapsed(start):
    return round((time.perf_counter_ns() - start) / 1_000_000, 3)


def rehearse(root, output):
    output.mkdir(mode=0o700)
    vault = Vault(root / "live")
    base = vault.publish(SAMPLE / "Project.ml")["revision"]
    for editor in ("first", "second"):
        review.change(vault, "person", editor, True)
    original = (SAMPLE / KEY).read_bytes()
    first, second = root / "first.srt", root / "second.srt"
    first.write_bytes(original.replace(b"colour and motion", b"colour and movement"))
    second.write_bytes(original.replace(b"sound and timing", b"audio sync"))
    old = edits.begin(vault, base, KEY, "first", ttl=1)
    time.sleep(max(0, old["expires"] - time.time()) + 0.02)
    next_edit = edits.begin(vault, base, KEY, "second")
    conflict = edits.save(vault, old["id"], first)
    current = edits.save(vault, next_edit["id"], second)
    require(
        conflict["state"] == "conflict" and conflict["fence"] == "expired",
        "Stale writer advanced the project",
    )
    require(current["state"] == "current", "Fresh edit failed")
    backup = root / "backup"
    start = time.perf_counter_ns()
    vault.backup(backup)
    backup_ms = elapsed(start)
    require((backup / "backup.complete").is_file(), "Backup incomplete")
    # Deliberately save once more AFTER the snapshot to measure its recovery point.
    third = edits.begin(vault, current["revision"], KEY, "second")
    combined = root / "combined.srt"
    combined.write_bytes(
        second.read_bytes().replace(b"colour and motion", b"colour and movement")
    )
    later = edits.save(vault, third["id"], combined)
    require(later["state"] == "current", "Post-backup edit failed")
    vault.root.rename(root / "disconnected")
    start = time.perf_counter_ns()
    recovered = Vault(shutil.copytree(backup, root / "restored"))
    expected = {
        "Original": (base, original),
        "Current": (current["revision"], second.read_bytes()),
        "Conflict": (conflict["revision"], first.read_bytes()),
    }
    versions = recovered.revisions()
    require(
        {r["rev"] for r in versions} == {rev for rev, _ in expected.values()},
        "Wrong recovered revision set",
    )
    require(
        [r["rev"] for r in versions if r["current"]] == [current["revision"]],
        "Wrong restored head",
    )
    for rev, _ in expected.values():
        recovered.check(rev)
    restore_ms = elapsed(start)
    receipts = edits.status(recovered)
    require(
        len(receipts) == 2 and all(not e["holdsLock"] for e in receipts),
        "Invalid recovered receipts",
    )
    require(
        not recovered.pin_status(later["revision"])["pinned"],
        "Unexpected later revision",
    )
    report = {}
    for name, (rev, contents) in expected.items():
        dest = output / name
        recovered.checkout(rev, dest)
        raw, _, project, _ = snapshot(dest / "Project.ml")
        require(
            (dest / KEY).read_bytes() == contents and project["revision"] == rev,
            "Mismatched checkout",
        )
        report[name] = {
            "revision": rev,
            "parents": project.get("parent", []),
            "manifestSha256": sha(raw),
            "captionsSha256": sha(contents),
        }
    return {
        "fixture": "Synthetic video and captions. Linux local filesystem. One timed trial.",
        "scope": "Restore includes copying the isolated backup, opening the workspace, checking the head and verifying all package bytes. Export time excluded.",
        "backupMs": backup_ms,
        "restoreMs": restore_ms,
        "verifiedRevisions": len(versions),
        "verifiedFiles": sum(
            len(snapshot((output / name) / "Project.ml")[3]) for name in expected
        ),
        "committedEditsAtBackup": 2,
        "recoveredEdits": len(receipts),
        "lostAtSnapshot": 0,
        "afterBackupExcluded": 1,
        "restoredActiveLocks": 0,
        "expiredSave": conflict["state"],
        "packages": report,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "output", type=Path, help="A new directory for the three verified checkouts"
    )
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as folder:
        result = rehearse(Path(folder), args.output)
    data = json.dumps(result, indent=2)
    (args.output / "Outcome.json").write_text(data + "\n", encoding="utf-8")
    print(data)
