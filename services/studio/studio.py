"""Local workspace pilot. All network operations are explicit."""

import argparse
import json
import os
import sqlite3
import sys
from getpass import getpass
from pathlib import Path

import catalogue
import costs
import drive_http
import edits
import media
import policy
import review
import sync_client
import tagging
import timing
from store import Vault, storage_full


def command_parser():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--vault", type=Path, required=True)
    sub = parser.add_subparsers(dest="cmd", required=True)

    tagging.commands(sub)
    policy.commands(sub)
    costs.commands(sub)
    drive_http.commands(sub)
    edits.commands(sub)
    sync_client.commands(sub)

    def command(name, help_text, *pos):
        p = sub.add_parser(name, help=help_text)
        for item in pos:
            p.add_argument(item)
        return p

    for name, inputs in (("publish", ("manifest",)), ("pull", ("remote", "prefix"))):
        p = command(name, "Verify and pin a package", *inputs)
        p.add_argument("--dry-run", action="store_true")
        p.add_argument("--budget", type=int, required=name == "pull")
        if name == "pull":
            p.add_argument(
                "--expect", help="Require this Project.ml SHA-256 before fetching media"
            )
            p.add_argument("--part-bytes", type=int, default=costs.DEFAULT_PART)
    command("pin-status", "Check an offline project without network access", "rev")
    command("choose", "Promote a reviewed version and retain both", "rev", "expected")
    command("backup", "Create a verified offline workspace recovery copy", "output")
    p = command(
        "remote-mount",
        "Plan or start a read-only VFS for a configured storage prefix",
        "remote",
        "prefix",
        "mountpoint",
    )
    p.add_argument("--cache-bytes", type=int, required=True)
    p.add_argument("--execute", action="store_true")
    p = command(
        "handover",
        "Export a whole authorized revision with public feedback",
        "rev",
        "output",
    )
    p.add_argument(
        "--attachments",
        action="store_true",
        help="Include verified public feedback files",
    )
    command("history", "Show stored revisions and current heads")
    command("verify", "Read back all media", "rev")
    command(
        "checkout", "Restore an immutable revision to a new folder", "rev", "output"
    )
    p = command(
        "locate", "Map a proxy millisecond to its original frame", "rev", "file", "ms"
    )
    p.add_argument(
        "--png", type=Path, help="Decode the verified original frame into a new PNG"
    )
    command("index", "Render web previews, waveform and shot times", "rev")
    command(
        "annotate", "Load approved metadata and timed segments", "rev", "file", "json"
    )
    p = command(
        "similar", "Compare reference frames to indexed shot colors", "rev", "reference"
    )
    p.add_argument("--at", type=float, default=0)
    p.add_argument("--limit", type=int, default=10)
    command(
        "compare",
        "Inspect two versions without moving the active head",
        "left",
        "right",
    )
    command("metadata", "Inspect local metadata sources and conflicts", "rev", "file")
    p = command(
        "share-fields",
        "Preview, approve or revoke fields for local shared views",
        "rev",
        "file",
    )
    selection = p.add_mutually_exclusive_group(required=True)
    selection.add_argument("--fields", nargs="+")
    selection.add_argument("--clear", action="store_true")
    p.add_argument("--expect", help="Approve the exact values in this preview token")
    p = command("search", "Local search across text, tags, metadata and shots", "rev")
    p.add_argument("--query", default="")
    p.add_argument("--fields", nargs="+")
    p.add_argument("--view")
    p.add_argument("--save")
    p.add_argument(
        "--csv", help="New output file. Local views can include private data"
    )
    p.add_argument(
        "--shared", action="store_true", help="Search only fields approved for sharing"
    )
    p = command("invite", "Create a scoped review invitation", "rev")
    p.add_argument("--files", nargs="+", required=True)
    p.add_argument(
        "--role", choices=["viewer", "reviewer", "approver", "staff"], default="viewer"
    )
    p.add_argument(
        "--compare",
        nargs=3,
        action="append",
        default=[],
        metavar=("FILE", "REFERENCE_REV", "REFERENCE_FILE"),
        help="Allow one additional read-only preview for this item. Repeat to add more.",
    )
    p.add_argument("--title", default="Kehpt")
    p.add_argument("--theme", choices=policy.THEMES, default="teal")
    p.add_argument(
        "--message", default="", help="Short client brief on the authenticated page"
    )
    p.add_argument(
        "--metadata", nargs="+", help="Share only these already approved fields"
    )
    p.add_argument("--hours", type=int, default=24)
    p.add_argument("--account")
    p.add_argument("--handle", help="Unique local mention handle on this revision")
    p.add_argument(
        "--attachments",
        action="store_true",
        help="Allow reading attachments and adding them to comments",
    )
    for flag in ("original", "proxy", "password"):
        p.add_argument("--" + flag, action="store_true")
    p = command(
        "access", "Enable or disable an invitation or user", "table", "identifier"
    )
    p.add_argument("state", choices=["enable", "disable"])
    command("audit", "List local administrative and review events")
    p = command("feedback", "Export review events", "rev", "output")
    p.add_argument("--internal", action="store_true")
    p.add_argument("--markers", action="store_true")
    p = command("notify", "Send queued public events to one configured HTTPS receiver")
    p.add_argument("--slack", action="store_true")
    p = command("mount", "Plan or start a read-only rclone mount", "rev", "mountpoint")
    p.add_argument("--cache-bytes", type=int, required=True)
    p.add_argument("--execute", action="store_true")
    p = command("serve", "Run review on loopback only")
    p.add_argument("--port", type=int, default=8765)
    return parser


def main():
    a = command_parser().parse_args()
    v = Vault(a.vault)
    match a.cmd:
        case "sync":
            result = sync_client.run(v, a)
            if a.action == "serve":
                return
        case "edit":
            result = edits.run(v, a)
        case "drive-map" | "drive" | "drive-warm":
            result = drive_http.run(v, a)
        case "costs":
            result = costs.run(v, a)
        case "pin-status":
            result = v.pin_status(a.rev)
        case "policy":
            result = policy.run(v, a)
        case "tags" | "people":
            result = tagging.run(v, a)
        case "publish":
            result = v.publish(a.manifest, a.budget, a.dry_run)
        case "pull":
            result = v.pull(
                a.remote,
                a.prefix,
                a.budget,
                a.dry_run,
                expect=a.expect,
                part_bytes=a.part_bytes,
            )
        case "backup":
            result = v.backup(a.output)
        case "choose":
            result = v.choose(a.rev, a.expected)
        case "remote-mount":
            result = v.mount_remote(
                a.remote, a.prefix, a.mountpoint, a.cache_bytes, a.execute
            )
        case "similar":
            result = media.similar(v, a.rev, a.reference, a.at, a.limit)
        case "compare":
            result = v.compare(a.left, a.right)
        case "handover":
            result = review.handover(v, a.rev, a.output, attachments=a.attachments)
        case "history":
            result = v.revisions()
        case "verify":
            result = v.check(a.rev)
        case "checkout":
            result = v.checkout(a.rev, a.output)
        case "locate":
            result = timing.locate(v, a.rev, a.file, int(a.ms))
            if a.png:
                timing.save_frame(v, result, a.png)
                result["png"] = str(a.png)
        case "index":
            result = media.index(v, a.rev)
        case "annotate":
            result = media.annotate(v, a.rev, a.file, a.json)
        case "metadata":
            result = catalogue.metadata(v, a.rev, a.file)
        case "share-fields":
            result = catalogue.share(v, a.rev, a.file, a.fields, a.expect, a.clear)
        case "search":
            result = media.search(
                v, a.rev, a.query, a.save, a.view, a.fields, a.csv, shared=a.shared
            )
        case "invite":
            result = review.invite(
                v,
                a.rev,
                a.files,
                a.role,
                a.hours,
                getpass() if a.password else None,
                a.title,
                a.account,
                a.original,
                a.proxy,
                a.compare,
                handle=a.handle,
                theme=a.theme,
                message=a.message,
                metadata=a.metadata,
                attachments=a.attachments,
            )
        case "access":
            result = review.change(v, a.table, a.identifier, a.state == "enable")
        case "audit":
            with v.connect() as db:
                result = [
                    dict(r) for r in db.execute("SELECT * FROM audit ORDER BY id")
                ]
        case "feedback":
            result = review.export(v, a.rev, a.output, a.internal, a.markers)
        case "notify":
            result = review.deliver(
                v,
                os.environ["KEHPT_WEBHOOK_URL"],
                os.environ["KEHPT_SIGNING_KEY"],
                a.slack,
            )
        case "mount":
            result = v.mount(a.rev, a.mountpoint, a.cache_bytes, a.execute)
        case "serve":
            import uvicorn

            uvicorn.run(
                review.app(v),
                host="127.0.0.1",
                port=a.port,
                proxy_headers=False,
                access_log=False,
            )
            return
    print(json.dumps(result, indent=2, ensure_ascii=False))
    if (
        (a.cmd == "edit" and a.action in ("save", "recover"))
        or (a.cmd == "sync" and a.action == "push")
    ) and result["state"] == "conflict":
        sys.exit(3)
    if (a.cmd == "index" and result["failed"]) or (
        a.cmd == "pin-status" and not result["pinned"]
    ):
        sys.exit(2)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, OSError, sqlite3.Error) as exc:
        if storage_full(exc):
            sys.exit(
                "Local storage full. Keep the input, free space and check status before retrying."
            )
        sys.exit(str(exc))
