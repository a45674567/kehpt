"""Server-rendered offline library. File access is restricted to indexed assets."""

from pathlib import Path
import json

from flask import Flask, abort, redirect, render_template, request, send_file, url_for

from .. import catalog, semantic, speech
from ..storage import confined
from .local import secure_local

from ..media import PLAYABLE

PAGE = 60


def create_library(folder):
    app = Flask(__name__, static_folder=None)
    secure_local(app)
    folder = Path(folder)

    @app.get("/")
    def index():
        query = request.args.get("q", "").strip()
        by_content = request.args.get("mode") == "semantic"
        album = request.args.get("album") or None
        drive = request.args.get("drive") or None
        prefix = request.args.get("folder", "") if drive else ""
        if prefix and (not prefix.endswith("/") or len(prefix) > 4096):
            abort(400)
        parent = prefix.rstrip("/").rpartition("/")[0]
        similar = request.args.get("similar", type=int)
        offset = min(max(0, request.args.get("offset", 0, type=int)), 10**9)
        if len(query) > 500 or len(query.split()) > 30:
            abort(400)
        with catalog.connect(folder) as db:
            drives = db.execute("""SELECT d.*, count(a.id) AS total FROM drives d
                LEFT JOIN assets a ON a.drive=d.id AND a.present=1 GROUP BY d.id ORDER BY d.name""").fetchall()
            albums = db.execute("""SELECT name,count(*) AS total FROM labels
                WHERE kind='album' GROUP BY name ORDER BY name""").fetchall()
            saved = catalog.saved_searches(db)
            coverage = semantic.coverage(db, drive)
            error = None
            try:
                rows = catalog.search(
                    db,
                    query,
                    album,
                    similar,
                    PAGE + 1,
                    offset,
                    drive,
                    prefix,
                    semantic=by_content,
                )
            except semantic.SearchError as exc:
                error, rows = str(exc), []
            except (ValueError, OverflowError):
                abort(400)
            indexed = set()
            if rows and coverage["indexed"]:
                ids = [r["id"] for r in rows]
                indexed = {
                    r[0]
                    for r in db.execute(
                        "SELECT asset FROM photo_vectors WHERE version=? AND asset IN ("
                        + ",".join("?" * len(ids))
                        + ")",
                        (semantic.INDEX_VERSION, *ids),
                    )
                }
            online = {d["id"]: Path(d["root"]).is_dir() for d in drives}
            return render_template(
                "library.html",
                rows=rows[:PAGE],
                drives=drives,
                online=online,
                albums=albums,
                saved=saved,
                error=error,
                coverage=coverage,
                indexed=indexed,
                offset=offset,
                more=len(rows) > PAGE,
                page=PAGE,
                playable=PLAYABLE,
                folders=catalog.subfolders(db, drive, prefix) if drive else [],
                parent=parent + "/" if parent else "",
                info={r["id"]: json.loads(r["info"]) for r in rows if r["info"]},
                filters=dict(
                    q=query,
                    drive=drive,
                    album=album,
                    similar=similar,
                    folder=prefix,
                    mode="semantic" if by_content else None,
                ),
            )

    @app.get("/preview/<int:asset>")
    def preview(asset):
        if asset > 2**63 - 1:
            abort(404)
        with catalog.connect(folder) as db:
            row = db.execute(
                "SELECT preview FROM assets WHERE id=?", (asset,)
            ).fetchone()
            if not row or not row[0]:
                abort(404)
            try:
                root = confined(folder, folder / "previews")
                path = confined(root, root / row[0])
                if path.suffix != ".jpg" or not path.is_file():
                    abort(404)
                return send_file(path, mimetype="image/jpeg")
            except OSError:
                abort(404)

    def playback_path(db, asset):
        row = db.execute(
            """SELECT a.*,d.root FROM assets a JOIN drives d
               ON a.drive=d.id WHERE a.id=? AND a.present=1""",
            (asset,),
        ).fetchone()
        if row:
            try:
                root = Path(row["root"])
                path = confined(root, root / row["path"])
                if path.suffix.lower() in PLAYABLE and path.is_file():
                    stat = path.stat()
                    if (stat.st_size, stat.st_mtime_ns) != (row["size"], row["mtime"]):
                        return None, 409
                    return path, 200
            except OSError:
                pass
        return None, 404

    @app.get("/play/<int:asset>")
    def play(asset):
        if asset > 2**63 - 1:
            abort(404)
        with catalog.connect(folder) as db:
            path, status = playback_path(db, asset)
            if not path:
                abort(status)
            try:
                return send_file(path, conditional=True)
            except OSError:
                abort(404)

    @app.get("/transcript/<int:asset>")
    def transcript(asset):
        if asset > 2**63 - 1:
            abort(404)
        with catalog.connect(folder) as db:
            try:
                name, language, segments = speech.read_transcript(db, asset)
            except ValueError:
                abort(404)
            path, status = playback_path(db, asset)
        return render_template(
            "transcript.html",
            asset=asset,
            name=name,
            language=language,
            segments=segments,
            timestamp=speech.timestamp,
            playable=bool(path),
            changed=status == 409,
            audio=Path(name).suffix.lower()
            in {".mp3", ".wav", ".m4a", ".ogg", ".flac"},
            query=request.args.get("q", "")[:500],
        )

    @app.post("/organize")
    def organize():
        name = request.form.get("name", "").strip()
        kind = request.form.get("kind")
        if not name or len(name) > 100:
            abort(400)
        with catalog.connect(folder) as db:
            try:
                if kind == "search":
                    query = request.form.get("q", "").strip()
                    if not query or len(query) > 500:
                        abort(400)
                    catalog.save_search(
                        db, name, query, request.form.get("mode") == "semantic"
                    )
                else:
                    ids = [int(v) for v in request.form.getlist("ids")]
                    catalog.label(db, ids, kind, name, "remove" in request.form)
            except (ValueError, OverflowError):
                abort(400)
        return redirect(
            url_for(
                "index",
                **{
                    k: request.form.get(k) or None
                    for k in (
                        "q",
                        "album",
                        "drive",
                        "similar",
                        "offset",
                        "folder",
                        "mode",
                    )
                },
            ),
            code=303,
        )

    return app
