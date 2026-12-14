"""Offline catalogue. Drive scans never create state on the indexed drive."""

import json
import os
import sqlite3
import time
from contextlib import contextmanager
from pathlib import Path
from uuid import uuid4

import imagehash
from PIL import Image, ImageStat

from .delivery import IntegrityError, _copy_verified, _unique_target, sha256_file
from .ingestion import SUPPORTED_EXTENSIONS, extract_exif_piexif, extract_preview
from .media import AV_FORMATS, captions, probe
from .storage import atomic_text, confined

SCHEMA = """
CREATE TABLE IF NOT EXISTS drives (
 id INTEGER PRIMARY KEY, name TEXT UNIQUE COLLATE NOCASE, root TEXT UNIQUE,
 depth TEXT, scanned REAL);
CREATE TABLE IF NOT EXISTS assets (
 id INTEGER PRIMARY KEY, drive INTEGER REFERENCES drives(id), path TEXT,
 size INTEGER, mtime INTEGER, depth TEXT, preview TEXT, phash TEXT,
 rgb TEXT, digest TEXT, camera TEXT, captured REAL, present INTEGER,
 UNIQUE(drive,path));
CREATE INDEX IF NOT EXISTS by_drive ON assets(drive,present);
CREATE TABLE IF NOT EXISTS speech (
 asset INTEGER PRIMARY KEY REFERENCES assets(id) ON DELETE CASCADE,
 version TEXT NOT NULL, requested TEXT, language TEXT, body TEXT NOT NULL, segments TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS media (
 asset INTEGER PRIMARY KEY REFERENCES assets(id), info TEXT, transcript TEXT);
CREATE TABLE IF NOT EXISTS labels (
 asset INTEGER REFERENCES assets(id), kind TEXT, name TEXT COLLATE NOCASE,
 PRIMARY KEY(asset,kind,name));
CREATE INDEX IF NOT EXISTS by_label ON labels(kind,name,asset);
CREATE TABLE IF NOT EXISTS searches (name TEXT PRIMARY KEY COLLATE NOCASE, query TEXT);
CREATE TABLE IF NOT EXISTS search_modes (
 name TEXT PRIMARY KEY COLLATE NOCASE REFERENCES searches(name) ON DELETE CASCADE,
 mode TEXT NOT NULL CHECK (mode='semantic'));
CREATE TABLE IF NOT EXISTS photo_vectors (
 asset INTEGER PRIMARY KEY REFERENCES assets(id) ON DELETE CASCADE,
 preview TEXT NOT NULL, version TEXT NOT NULL,
 vector BLOB NOT NULL CHECK (length(vector)=2048));
"""
DEPTHS = ("metadata", "light", "deep")


@contextmanager
def connect(folder):
    folder = Path(folder).expanduser().resolve()
    folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    db = sqlite3.connect(confined(folder, folder / "catalog.sqlite3"), timeout=15)
    db.row_factory = sqlite3.Row
    try:
        db.execute("PRAGMA foreign_keys=ON")
        db.execute("PRAGMA journal_mode=WAL")
        db.executescript(SCHEMA)
        with db:
            yield db
    finally:
        db.close()


def _raise(exc):
    raise exc


def files(root):
    for parent, dirs, names in os.walk(root, onerror=_raise):
        dirs[:] = sorted(
            d
            for d in dirs
            if not d.startswith(".") and not (Path(parent) / d).is_symlink()
        )
        for name in sorted(names):
            path = Path(parent) / name
            if not name.startswith(".") and not path.is_symlink() and path.is_file():
                yield path


def scan(folder, root, name, depth="metadata"):
    """Keep stable IDs and labels. A failed scan rolls back the previous listing."""
    root = Path(root).resolve(strict=True)
    folder = Path(folder).expanduser().resolve()
    if root == folder or root in folder.parents or folder in root.parents:
        raise ValueError("Choose a catalogue location separate from the indexed tree")
    if not root.is_dir() or not name.strip() or depth not in DEPTHS:
        raise ValueError("Expected a directory, non-empty name and valid scan depth")
    stats = dict(files=0, cached=0, unavailable_previews=0, missing=0)
    with connect(folder) as db:
        db.execute("BEGIN IMMEDIATE")
        row = db.execute(
            "SELECT * FROM drives WHERE name=? OR root=?", (name, str(root))
        ).fetchone()
        if row and (
            row["root"] != str(root) or row["name"].casefold() != name.casefold()
        ):
            raise ValueError(
                "This drive name or path is already registered to another source"
            )
        if not row:
            drive = db.execute(
                "INSERT INTO drives(name,root) VALUES (?,?)", (name, str(root))
            ).lastrowid
        else:
            drive = row["id"]
        db.execute("UPDATE assets SET present=0 WHERE drive=?", (drive,))
        for path in files(root):
            rel = path.relative_to(root).as_posix()
            st = path.stat()
            old = db.execute(
                "SELECT * FROM assets WHERE drive=? AND path=?", (drive, rel)
            ).fetchone()
            stats["files"] += 1
            av = depth == "deep" and path.suffix.lower() in AV_FORMATS
            transcript = captions(path) if av else ""
            photo = path.suffix.lower() in SUPPORTED_EXTENSIONS
            if (
                old
                and old["size"] == st.st_size
                and old["mtime"] == st.st_mtime_ns
                and old["depth"] == depth
                and (
                    not photo
                    or depth == "metadata"
                    or (
                        old["preview"]
                        and (folder / "previews" / old["preview"]).is_file()
                    )
                )
            ):
                db.execute("UPDATE assets SET present=1 WHERE id=?", (old["id"],))
                if av:
                    # A caption file can change independently of the media.
                    info = db.execute(
                        "SELECT info FROM media WHERE asset=?", (old["id"],)
                    ).fetchone()
                    details = (
                        info[0] if info and info[0] != "{}" else json.dumps(probe(path))
                    )
                    db.execute(
                        "INSERT OR REPLACE INTO media VALUES (?,?,?)",
                        (old["id"], details, transcript),
                    )
                stats["cached"] += 1
                continue
            preview = phash = rgb = camera = captured = None
            digest = sha256_file(path) if depth == "deep" else None
            if photo and depth != "metadata":
                thumb = extract_preview(
                    path, folder / "previews", 768 if depth == "deep" else 320
                )
                if thumb:
                    preview = thumb.name
                    with Image.open(thumb) as im:
                        phash = str(imagehash.phash(im))
                        rgb = json.dumps(ImageStat.Stat(im).mean)
                else:
                    stats["unavailable_previews"] += 1
                exif = extract_exif_piexif(path)
                camera, captured = exif.get("camera"), exif.get("capture_ts")
            after = path.stat()
            if (after.st_size, after.st_mtime_ns) != (st.st_size, st.st_mtime_ns):
                raise OSError(f"File changed during scan: {path}")
            db.execute(
                """INSERT INTO assets(drive,path,size,mtime,depth,preview,phash,
                          rgb,digest,camera,captured,present) VALUES(?,?,?,?,?,?,?,?,?,?,?,1)
                          ON CONFLICT(drive,path) DO UPDATE SET size=excluded.size,
                          mtime=excluded.mtime, depth=excluded.depth, preview=excluded.preview,
                          phash=excluded.phash, rgb=excluded.rgb, digest=excluded.digest,
                          camera=excluded.camera, captured=excluded.captured, present=1""",
                (
                    drive,
                    rel,
                    st.st_size,
                    st.st_mtime_ns,
                    depth,
                    preview,
                    phash,
                    rgb,
                    digest,
                    camera,
                    captured,
                ),
            )
            asset = db.execute(
                "SELECT id FROM assets WHERE drive=? AND path=?", (drive, rel)
            ).fetchone()[0]
            if old:
                if (
                    old["size"] != st.st_size
                    or old["mtime"] != st.st_mtime_ns
                    or (digest and old["digest"] and digest != old["digest"])
                ):
                    db.execute("DELETE FROM speech WHERE asset=?", (asset,))
                db.execute(
                    "DELETE FROM photo_vectors WHERE asset=? AND preview IS NOT ?",
                    (asset, preview),
                )
            if av:
                db.execute(
                    "INSERT OR REPLACE INTO media VALUES (?,?,?)",
                    (asset, json.dumps(probe(path)), transcript),
                )
            elif old:
                db.execute("DELETE FROM media WHERE asset=?", (asset,))
        if not root.is_dir():
            raise OSError("Drive disconnected during scan")
        stats["missing"] = db.execute(
            "SELECT count(*) FROM assets WHERE drive=? AND present=0", (drive,)
        ).fetchone()[0]
        db.execute(
            "UPDATE drives SET depth=?, scanned=? WHERE id=?",
            (depth, time.time(), drive),
        )
    return stats


def label(db, ids, kind, name, remove=False):
    name = name.strip()
    if not name or kind not in ("album", "tag") or not ids:
        raise ValueError("Supply a tag or album name and file IDs")
    for asset in set(ids):
        if not db.execute("SELECT 1 FROM assets WHERE id=?", (asset,)).fetchone():
            raise ValueError(f"No such file ID: {asset}")
        if remove:
            db.execute(
                "DELETE FROM labels WHERE asset=? AND kind=? AND name=?",
                (asset, kind, name),
            )
        else:
            db.execute(
                "INSERT OR IGNORE INTO labels VALUES (?,?,?)", (asset, kind, name)
            )


def subfolders(db, drive, prefix=""):
    """Return one level of the cached folder tree. All matching is literal."""
    return db.execute(
        """
        WITH names AS (SELECT substr(a.path, length(?) + 1) AS rest
            FROM assets a JOIN drives d ON d.id=a.drive
            WHERE d.name=? AND a.present=1 AND substr(a.path,1,length(?))=?)
        SELECT substr(rest,1,instr(rest,'/')-1) AS name, count(*) AS total
        FROM names WHERE instr(rest,'/')>0 GROUP BY name ORDER BY name COLLATE NOCASE
    """,
        (prefix, drive, prefix, prefix),
    ).fetchall()


def save_search(db, name, query, semantic=False):
    name, query = name.strip(), query.strip()
    if (
        not name
        or len(name) > 100
        or not query
        or len(query) > 500
        or len(query.split()) > 30
    ):
        raise ValueError("Supply a name and a short description or text query")
    db.execute(
        "INSERT OR REPLACE INTO searches(name,query) VALUES (?,?)", (name, query)
    )
    if semantic:
        db.execute("INSERT INTO search_modes VALUES (?, 'semantic')", (name,))


def saved_searches(db, name=None):
    return db.execute(
        """
        SELECT s.name, s.query, m.mode FROM searches s
        LEFT JOIN search_modes m ON m.name=s.name
        WHERE (? IS NULL OR s.name=?) ORDER BY s.name
    """,
        (name, name),
    ).fetchall()


def search(
    db,
    query="",
    album=None,
    similar=None,
    limit=100,
    offset=0,
    drive=None,
    prefix="",
    semantic=False,
):
    """Match literal terms across path, drive, camera and labels, even offline."""
    where = []
    params = []
    if album:
        where.append(
            "EXISTS (SELECT 1 FROM labels WHERE asset=a.id AND kind='album' AND name=?)"
        )
        params.append(album)
    else:
        where.append("a.present=1")
    if drive:
        where.append("d.name=?")
        params.append(drive)
    if prefix:
        where.append("substr(a.path,1,length(?))=?")
        params.extend([prefix, prefix])
    for word in [] if semantic else query.split():
        where.append("""(instr(lower(a.path || ' ' || d.name || ' ' || coalesce(a.camera,'')),lower(?))
                      OR instr(t.body,?) OR instr(lower(m.transcript),lower(?)) OR instr(lower(m.info),lower(?))
                      OR EXISTS(SELECT 1 FROM labels WHERE asset=a.id AND instr(lower(name),lower(?))))""")
        params.extend([word, word.casefold(), word, word, word])
    order = "d.name, a.path"
    joined = ""
    rank = "NULL"
    if semantic:
        from .semantic import prepare_ranking, INDEX_VERSION

        prepare_ranking(db, query, similar)
        joined = " JOIN photo_vectors v ON v.asset=a.id AND v.preview=a.preview "
        where.extend(["v.version=?", "a.present=1"])
        params.append(INDEX_VERSION)
        if similar is not None:
            where.append("a.id<>?")
            params.append(similar)
        rank = "photo_similarity(v.vector)"
        order = "relevance DESC, " + order
    elif similar is not None:
        ref = db.execute(
            "SELECT phash,rgb FROM assets WHERE id=?", (similar,)
        ).fetchone()
        if not ref or not ref["phash"]:
            raise ValueError(
                "A light or deep photo preview is required for similarity search"
            )
        base = int(ref["phash"], 16)
        color = json.loads(ref["rgb"])

        def distance(phash, rgb):
            return (
                bin(int(phash, 16) ^ base).count("1")
                + sum(abs(a - b) for a, b in zip(color, json.loads(rgb))) / 24
            )

        db.create_function("distance", 2, distance)
        where.append("a.phash IS NOT NULL AND a.id<>?")
        params.append(similar)
        order = "distance(a.phash, a.rgb), " + order
    sql = f"""SELECT a.*, d.name AS source, d.root, m.info, {rank} AS relevance, t.asset AS transcribed,
             (SELECT group_concat(name, ', ') FROM labels WHERE asset=a.id AND kind='tag') AS tags
             FROM assets a JOIN drives d ON d.id=a.drive LEFT JOIN media m ON m.asset=a.id LEFT JOIN speech t ON t.asset=a.id {joined} WHERE """
    return db.execute(
        sql + " AND ".join(where) + " ORDER BY " + order + " LIMIT ? OFFSET ?",
        [*params, limit, offset],
    ).fetchall()


def gather(db, album, dest, dry_run=False):
    """Preflight the entire album before copying. Keep the relative tree per drive."""
    rows = search(db, album=album, limit=-1)
    if not album.strip() or not rows:
        raise ValueError("Empty or unknown album")
    dest = Path(dest).resolve()
    for source in db.execute("SELECT root FROM drives"):
        root = Path(source["root"])
        if dest == root or root in dest.parents:
            raise ValueError("Gather outside indexed sources")
    missing = set()
    plan = []
    for row in rows:
        root = Path(row["root"])
        if not row["present"] or not root.is_dir():
            missing.add(f"{row['source']} ({root})")
            continue
        path = confined(root, root / row["path"])
        if not path.is_file():
            missing.add(f"{row['source']} ({path})")
            continue
        st = path.stat()
        if (st.st_size, st.st_mtime_ns) != (row["size"], row["mtime"]):
            raise ValueError(
                f"Source changed. Rescan {row['source']} before gathering: {path}"
            )
        target = confined(dest, dest / f"drive-{row['drive']}" / row["path"])
        plan.append((row, path, target))
    result = dict(
        album=album,
        missing=sorted(missing),
        files=len(rows),
        copied=0,
        already_present=0,
        entries=[],
        dry_run=dry_run,
        completed=False,
    )
    if missing or dry_run:
        return result
    dest.mkdir(parents=True, exist_ok=True)
    manifest = dest / f"kehpt-gather-{uuid4().hex}.json"
    result["manifest"] = str(manifest)
    try:
        for row, path, planned in plan:
            digest = sha256_file(path)
            if row["digest"] and row["digest"] != digest:
                raise IntegrityError(
                    f"Source does not match the indexed SHA-256: {path}"
                )
            target, present = _unique_target(planned, digest)
            if not present:
                _copy_verified(path, target, digest)
            status = "already_present" if present else "copied"
            result[status] += 1
            result["entries"].append(
                dict(source=str(path), dest=str(target), sha256=digest, status=status)
            )
        result["completed"] = True
    except (OSError, IntegrityError) as exc:
        result["error"] = str(exc)
        raise
    finally:
        atomic_text(manifest, json.dumps(result, indent=2))
    return result
