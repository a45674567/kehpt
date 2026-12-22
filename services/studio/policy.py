"""Operator-managed restrictions on local review invitations. No rule grants access."""

import re
from uuid import uuid4

from store import audit, require

RIGHTS = ("view", "original", "proxy", "metadata", "attachments")
THEMES = ("teal", "indigo", "clay")


def restrictions(db, rev, fid, subject):
    """Use exact path components. Package paths are case-sensitive, never SQL patterns."""
    item = db.execute(
        """SELECT r.project,d.drive,a.path FROM assets a JOIN revisions r ON r.rev=a.rev
           LEFT JOIN review_drives d ON d.project=r.project
           WHERE a.rev=? AND a.fid=?""",
        (rev, fid),
    ).fetchone()
    require(item, "Unknown revision or file")
    return [
        dict(r)
        for r in db.execute(
            """SELECT * FROM review_policy WHERE
            (drive IS NULL OR drive=?) AND (project IS NULL OR project=?) AND
            (folder IS NULL OR substr(?,1,length(folder)+1)=folder || '/') AND
            (fid IS NULL OR fid=?) AND
            (subject IS NULL OR subject=?) AND (guests=0 OR ? IS NULL)
            ORDER BY rowid""",
            (item["drive"], item["project"], item["path"], fid, subject, subject),
        )
    ]


def denied(db, rev, fid, subject):
    return {r["permission"] for r in restrictions(db, rev, fid, subject)}


def apply(db, grant, fid=None):
    """Filter a grant for this request, preserving original comparison slot numbers."""
    selected = grant["files"]
    if fid is not None:
        if fid not in selected:
            return False
        selected = [fid]
    visible = {}
    for key in selected:
        blocked = denied(db, grant["rev"], key, grant["subject"])
        if "view" not in blocked:
            visible[key] = blocked
    grant["files"] = list(visible)
    grant["blocked"] = visible
    if fid in visible:
        for key in visible[fid]:
            grant[key] = False
    return bool(visible)


def add(
    vault,
    permission,
    *,
    drive=None,
    project=None,
    folder=None,
    fid=None,
    subject=None,
    guests=False,
):
    require(drive is None or project is None, "Select a drive or a project")
    require(permission in RIGHTS, "Unknown permission")
    require(not (guests and subject is not None), "Select one audience")
    require(not (folder is not None and fid is not None), "Select a folder or a file")
    require(
        project is not None or (folder is None and fid is None),
        "File and folder rules require a project",
    )
    with vault.connect() as db:
        db.execute("BEGIN IMMEDIATE")
        if drive is not None:
            require(
                db.execute(
                    "SELECT 1 FROM review_drives WHERE drive=?", (drive,)
                ).fetchone(),
                "Unknown or empty drive",
            )
        if subject is not None:
            require(
                subject
                and db.execute(
                    "SELECT 1 FROM people WHERE subject=?", (subject,)
                ).fetchone(),
                "Unknown account",
            )
        if project is not None:
            require(
                db.execute(
                    "SELECT 1 FROM revisions WHERE project=?", (project,)
                ).fetchone(),
                "Unknown project",
            )
            if folder is not None or fid is not None:
                require(
                    db.execute(
                        """SELECT 1 FROM assets a JOIN revisions r ON a.rev=r.rev
                  WHERE r.project=? AND (a.fid=? OR substr(a.path,1,length(?)+1)=? || '/') LIMIT 1""",
                        (project, fid, folder, folder),
                    ).fetchone(),
                    "Unknown project file or folder. Use the exact package path without a trailing slash.",
                )
        rule = {
            "id": uuid4().hex,
            "drive": drive,
            "project": project,
            "folder": folder,
            "fid": fid,
            "subject": subject,
            "guests": int(guests),
            "permission": permission,
        }
        require(
            not db.execute(
                """SELECT 1 FROM review_policy WHERE drive IS :drive AND project IS :project AND folder IS :folder
               AND fid IS :fid AND subject IS :subject AND guests=:guests AND permission=:permission""",
                rule,
            ).fetchone(),
            "Rule already exists",
        )
        db.execute(
            "INSERT INTO review_policy VALUES(:id,:drive,:project,:folder,:fid,:subject,:guests,:permission)",
            rule,
        )
        audit(db, "operator", "policy-deny", rule)
        return rule


def remove(vault, identifier):
    with vault.connect() as db:
        db.execute("BEGIN IMMEDIATE")
        require(
            db.execute("DELETE FROM review_policy WHERE id=?", (identifier,)).rowcount,
            "Unknown rule",
        )
        audit(db, "operator", "policy-remove", {"id": identifier})
    return {"removed": identifier}


def assign(vault, drive, project, remove=False):
    """A project belongs to at most one logical drive. No filesystem changes."""
    require(
        re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]{0,62}", drive),
        "Use a short drive name without spaces",
    )
    with vault.connect() as db:
        db.execute("BEGIN IMMEDIATE")
        require(
            db.execute(
                "SELECT 1 FROM revisions WHERE project=?", (project,)
            ).fetchone(),
            "Unknown project",
        )
        if remove:
            require(
                db.execute(
                    "DELETE FROM review_drives WHERE project=? AND drive=?",
                    (project, drive),
                ).rowcount,
                "Project does not belong to this drive",
            )
        else:
            require(
                not db.execute(
                    "SELECT 1 FROM review_drives WHERE project=?", (project,)
                ).fetchone(),
                "Already assigned. Check the current drive before unassigning.",
            )
            db.execute("INSERT INTO review_drives VALUES(?,?)", (project, drive))
        detail = {"drive": drive, "project": project, "assigned": not remove}
        audit(db, "operator", "policy-drive", detail)
        return detail


def commands(sub):
    actions = sub.add_parser(
        "policy", help="Restrict browser invitations"
    ).add_subparsers(dest="action", required=True)
    actions.add_parser("list")
    actions.add_parser(
        "drives", help="Show project membership in logical review drives"
    )
    for verb in ("assign", "unassign"):
        group = actions.add_parser(
            verb,
            help=verb.capitalize()
            + " a project. Drive restrictions change immediately.",
        )
        group.add_argument("drive")
        group.add_argument("project")
    deny = actions.add_parser(
        "deny", help="Block one permission across matching invitations"
    )
    deny.add_argument("permission", choices=RIGHTS)
    location = deny.add_mutually_exclusive_group()
    location.add_argument("--drive", help="Name of a logical drive")
    location.add_argument(
        "--project", help="Project ID from history. Omit both for the whole workspace."
    )
    scope = deny.add_mutually_exclusive_group()
    scope.add_argument("--folder", help="Exact package folder path, e.g. data/CameraA")
    scope.add_argument("--file", help="File ID within the project")
    audience = deny.add_mutually_exclusive_group()
    audience.add_argument("--account")
    audience.add_argument(
        "--guests", action="store_true", help="All invitations without a named account"
    )
    actions.add_parser("remove").add_argument("id")
    explain = actions.add_parser(
        "explain", help="Show inherited restrictions before invitation permissions"
    )
    explain.add_argument("rev")
    explain.add_argument("file")
    explain.add_argument("--account", help="Omit for guest invitations")


def run(vault, a):
    if a.action in ("assign", "unassign"):
        return assign(vault, a.drive, a.project, remove=a.action == "unassign")
    if a.action == "deny":
        return add(
            vault,
            a.permission,
            drive=a.drive,
            project=a.project,
            folder=a.folder,
            fid=a.file,
            subject=a.account,
            guests=a.guests,
        )
    if a.action == "remove":
        return remove(vault, a.id)
    with vault.connect() as db:
        if a.action == "drives":
            return [
                dict(r)
                for r in db.execute(
                    "SELECT * FROM review_drives ORDER BY drive,project"
                )
            ]
        if a.action == "list":
            return [
                dict(r)
                for r in db.execute("SELECT * FROM review_policy ORDER BY rowid")
            ]
        if a.account is not None:
            require(
                db.execute(
                    "SELECT 1 FROM people WHERE subject=?", (a.account,)
                ).fetchone(),
                "Unknown account",
            )
        rules = restrictions(db, a.rev, a.file, a.account)
        blocked = {r["permission"] for r in rules}
        return {
            "denied": sorted(RIGHTS if "view" in blocked else blocked),
            "rules": rules,
        }
