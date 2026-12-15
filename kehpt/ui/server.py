"""
server.py — Local Flask web server for the review UI.

Serves the review interface at http://localhost:7842
All image data is served from local disk — nothing leaves the machine.

Thread safety: get_db() returns a fresh ProjectDB per request rather
than sharing one connection across Flask's request-handling threads.
SQLite connections are not safe to share across threads without
check_same_thread=False, and even with that flag, sharing one
connection across concurrent requests causes "SQLite objects created
in a thread can only be used in that same thread" errors under load.
A fresh lightweight connection per request avoids this entirely.
"""

from importlib.resources import files
import logging
import subprocess
import sys
from .local import secure_local, serve_local
from ..storage import confined
from ..ingestion import PREVIEW_DIR, SUPPORTED_EXTENSIONS
from pathlib import Path
from flask import Flask, jsonify, request, send_file, abort

log = logging.getLogger("kehpt.ui.server")


def create_app(directory: Path, editor=None):
    """Create and configure the Flask app for a given project directory."""
    from ..db import ProjectDB
    from ..export import export_selections
    from ..selection import is_maybe
    from ..scoring import GENRE_WEIGHTS

    app = Flask(__name__, static_folder=None)
    directory = Path(directory).resolve()
    secure_local(app)
    from .editor import register_editor
    register_editor(app, directory)
    app.config["DIRECTORY"] = directory

    def get_db():
        """Fresh ProjectDB connection per request — avoids cross-thread SQLite errors."""
        return ProjectDB(directory)

    def _record_human_call(db, current, selected: bool, star=None) -> int:
        """Store the photographer's keep/reject call for one frame.

        Marks it as a human override (so a re-cull preserves it) and returns
        the star rating written. With no explicit `star`, a keep gets a
        rating from the composite score and a reject gets 0.
        """
        composite = current["composite"] or 0.0
        if star is None:
            if selected:
                star = 3 if composite < 0.5 else (4 if composite < 0.75 else 5)
            else:
                star = 0

        reason = current["reason"] or ""
        if "[human-override]" not in reason:
            reason = (reason + " [human-override]").strip()

        db.upsert_selection(current["id"], {
            "selected": 1 if selected else 0,
            "star": star,
            "colour_label": "green" if selected else "",
            "pick_flag": "pick" if selected else "reject",
            "human_override": 1,
            "reason": reason,
            "ai_confidence": current["ai_confidence"] or 0.0,
        })
        return star

    def _safe_embedding(db, image_id: int):
        try:
            from ..taste import extract_features_for_image
            return extract_features_for_image(db, image_id)
        except Exception as e:
            log.debug(f"Could not extract embedding for image {image_id}: {e}")
            return None

    # ── API: Project stats ────────────────────────────────────────────────

    @app.route("/api/project")
    def api_project():
        db = get_db()
        with db.connect():
            stats = db.selection_stats()
            groups = db.get_groups()
            genre = db.get_meta("genre", "general")
            return jsonify({
                "directory": str(directory),
                "genre": genre,
                "total_images": db.image_count(),
                "total_groups": len(groups),
                "kept": stats.get("kept") or 0,
                "rejected": (stats.get("rejected") or 0) - (stats.get("maybe") or 0),
                "maybe": stats.get("maybe") or 0,
                "avg_confidence": stats.get("avg_conf") or 0,
                "genres": list(GENRE_WEIGHTS.keys()),
            })

    # ── API: Selections list ──────────────────────────────────────────────

    @app.route("/api/selections")
    def api_selections():
        db = get_db()
        filter_type = request.args.get("filter", "all")
        try:
            min_stars = max(0, min(5, int(request.args.get("min_stars", 0))))
        except (TypeError, ValueError):
            return jsonify({"error": "'min_stars' must be an integer from 0 to 5"}), 400

        with db.connect():
            rows = db.get_selections()
            result = []
            for row in rows:
                sel = dict(row)
                conf = sel.get("ai_confidence") or 0.0
                is_uncertain = conf < 0.65
                maybe = is_maybe(sel)
                if filter_type == "kept" and not sel["selected"]:
                    continue
                if filter_type == "rejected" and (sel["selected"] or maybe):
                    continue
                if filter_type == "maybe" and not maybe:
                    continue
                if filter_type == "uncertain" and not is_uncertain:
                    continue
                if min_stars and (sel["star"] or 0) < min_stars:
                    continue
                result.append({
                    "id": sel["id"],
                    "filename": sel["filename"],
                    "capture_ts": sel["capture_ts"],
                    "selected": bool(sel["selected"]),
                    "maybe": maybe,
                    "star": sel["star"],
                    "colour_label": sel["colour_label"],
                    "pick_flag": sel["pick_flag"],
                    "reason": sel["reason"],
                    "ai_confidence": conf,
                    "human_override": bool(sel["human_override"]),
                    "sharpness": sel["sharpness"],
                    "exposure": sel["exposure"],
                    "blink_flag": bool(sel["blink_flag"]),
                    "face_count": sel["face_count"],
                    "composite": sel["composite"],
                    "taste_score": sel.get("taste_score"),
                    "group_id": sel["group_id"],
                    "has_preview": bool(sel.get("preview_path")),
                })
        return jsonify(result)

    # ── API: Serve preview image ──────────────────────────────────────────

    @app.route("/api/preview/<int:image_id>")
    def api_preview(image_id):
        db = get_db()
        with db.connect():
            rows = db.get_images(where="id=?", params=(image_id,))
            if not rows:
                abort(404)
            row = rows[0]
            preview_path = row["preview_path"]
            if not preview_path or not Path(preview_path).exists():
                abort(404)
            try:
                root = confined(directory, directory / PREVIEW_DIR)
                preview = confined(root, Path(preview_path))
                if preview.suffix.lower() != ".jpg" or not preview.is_file():
                    abort(404)
            except OSError:
                abort(404)
            return send_file(preview, mimetype="image/jpeg")

    @app.post("/api/open/<int:image_id>")
    def open_editor(image_id):
        # Application is set by the person starting the CLI, never by the page.
        if not editor or not request.is_json:
            abort(403)
        with get_db() as db:
            rows = db.get_images("id=?", (image_id,))
            if not rows:
                abort(404)
            try:
                path = confined(directory, Path(rows[0]["path"])).resolve()
                if path.suffix.lower() not in SUPPORTED_EXTENSIONS or not path.is_file():
                    abort(404)
                command = [str(editor), str(path)]
                if sys.platform == "darwin" and Path(editor).suffix == ".app":
                    command = ["/usr/bin/open", "-a", str(editor), str(path)]
                subprocess.Popen(command, shell=False)
            except OSError:
                return jsonify(error="Cannot open this file in the configured editor"), 400
        return jsonify(success=True)

    # ── API: Override decision ────────────────────────────────────────────

    @app.route("/api/override/<int:image_id>", methods=["POST"])
    def api_override(image_id):
        db = get_db()
        data = request.get_json(silent=True)
        new_decision = data.get("selected") if isinstance(data, dict) else None

        if not isinstance(new_decision, bool):
            return jsonify({"error": "'selected' must be a boolean"}), 400

        with db, db.transaction():
            current = next(iter(db.get_selections([image_id])), None)
            if not current:
                return jsonify({"error": "image not found"}), 404

            ai_decision = current["selected"]
            composite = current["composite"] or 0.0
            star = _record_human_call(db, current, bool(new_decision))

            db.add_correction(
                image_id=image_id,
                ai_decision=1 if ai_decision else 0,
                human_decision=1 if new_decision else 0,
                composite=composite,
                embedding=_safe_embedding(db, image_id),
            )

        return jsonify({"success": True, "image_id": image_id,
                        "selected": new_decision, "star": star})

    # ── API: Star rating (CULL-07) ────────────────────────────────────────

    def _rate(db, current, star):
        image_id = current["id"]
        was_kept = bool(current["selected"])
        if not star and not was_kept:
            return dict(image_id=image_id, selected=False, maybe=is_maybe(current),
                        star=current["star"] or 0, changed=False)
        _record_human_call(db, current, True, star=star)
        if not was_kept and not current["human_override"]:
            db.add_correction(image_id=image_id, ai_decision=0, human_decision=1,
                              composite=current["composite"] or 0.0,
                              embedding=_safe_embedding(db, image_id))
        return dict(image_id=image_id, selected=True, maybe=False, star=star, changed=True)

    @app.post("/api/rate/<int:image_id>")
    @app.post("/api/rate")
    def api_rate(image_id=None):
        data = request.get_json(silent=True)
        star = data.get("star") if isinstance(data, dict) else None
        if type(star) is not int or not 0 <= star <= 5:
            return jsonify(error="'star' must be an integer from 0 to 5"), 400
        ids = [image_id] if image_id is not None else data.get("ids")
        if (not isinstance(ids, list) or not 1 <= len(ids) <= 250
                or any(type(i) is not int or not 0 < i < 2**63 for i in ids)
                or len(set(ids)) != len(ids)):
            return jsonify(error="Select 1–250 different frames"), 400
        with get_db() as db, db.transaction():
            rows = {r["id"]: r for r in db.get_selections(ids)}
            if len(rows) != len(ids):
                return jsonify(error="Image not found"), 404
            results = [_rate(db, rows[i], star) for i in ids]
        if image_id is not None:
            return jsonify(success=True, **results[0])
        return jsonify(success=True, results=results)

    # ── API: Re-export XMP ────────────────────────────────────────────────

    @app.route("/api/export", methods=["POST"])
    def api_export():
        db = get_db()
        with db.connect():
            result = export_selections(db=db)
        return jsonify(result)

    # ── Serve the review UI ───────────────────────────────────────────────

    @app.route("/")
    @app.route("/<path:path>")
    def serve_ui(path=""):
        return _render_ui().replace('id="editor" hidden', 'id="editor"' if editor else 'id="editor" hidden')

    return app


def _render_ui() -> str:
    """Return the single-page review UI as an HTML string."""
    return files("kehpt.ui.templates").joinpath("review.html").read_text(encoding="utf-8")


def start_server(directory: Path, host: str = "127.0.0.1", port: int = 7842, editor=None):
    """Start the Flask review server."""
    serve_local(create_app(Path(directory), editor), host, port)
