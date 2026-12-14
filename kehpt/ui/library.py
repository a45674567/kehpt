"""Server-rendered offline library. File access is restricted to indexed assets."""

from pathlib import Path
import json

from flask import Flask, abort, redirect, render_template, request, send_file, url_for

from .. import catalog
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
            saved = db.execute("SELECT * FROM searches ORDER BY name").fetchall()
            try:
                rows = catalog.search(
                    db, query, album, similar, PAGE + 1, offset, drive, prefix
                )
            except (ValueError, OverflowError):
                abort(400)
            online = {d["id"]: Path(d["root"]).is_dir() for d in drives}
            return render_template(
                "library.html",
                rows=rows[:PAGE],
                drives=drives,
                online=online,
                albums=albums,
                saved=saved,
                offset=offset,
                more=len(rows) > PAGE,
                page=PAGE,
                playable=PLAYABLE,
                folders=catalog.subfolders(db, drive, prefix) if drive else [],
                parent=parent + "/" if parent else "",
                info={r["id"]: json.loads(r["info"]) for r in rows if r["info"]},
                filters=dict(
                    q=query, drive=drive, album=album, similar=similar, folder=prefix
                ),
            )

    @app.get("/preview/<int:asset>")
    def preview(asset):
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

    @app.get("/play/<int:asset>")
    def play(asset):
        with catalog.connect(folder) as db:
            row = db.execute(
                """SELECT a.*,d.root FROM assets a JOIN drives d
                             ON a.drive=d.id WHERE a.id=? AND a.present=1""",
                (asset,),
            ).fetchone()
            if not row:
                abort(404)
            try:
                root = Path(row["root"])
                path = confined(root, root / row["path"])
                if path.suffix.lower() not in PLAYABLE or not path.is_file():
                    abort(404)
                stat = path.stat()
                if (stat.st_size, stat.st_mtime_ns) != (row["size"], row["mtime"]):
                    abort(409)
                return send_file(path, conditional=True)
            except OSError:
                abort(404)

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
                    db.execute(
                        "INSERT OR REPLACE INTO searches VALUES (?,?)", (name, query)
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
                    for k in ("q", "album", "drive", "similar", "offset", "folder")
                },
            ),
            code=303,
        )

    return app
