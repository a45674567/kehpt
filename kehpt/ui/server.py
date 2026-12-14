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
    return """<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>Kehpt — Review</title>
<style>
  :root {
    --bg: #0f0f0e; --surface: #1a1a18; --surface2: #242422;
    --border: rgba(255,255,255,0.07); --border2: rgba(255,255,255,0.13);
    --text: #e8e8e2; --text2: #b4b4ab; --text3: #99998e;
    --green: #2ecc71; --red: #e74c3c; --amber: #f39c12;
    --blue: #3498db; --accent: #4a90d9;
    --font: -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif;
    --mono: 'Courier New', monospace;
  }
  * { box-sizing: border-box; margin: 0; padding: 0; }
  body { background: var(--bg); color: var(--text); font-family: var(--font);
         font-size: 14px; min-height: 100vh; }

  .header { background: var(--surface); border-bottom: 1px solid var(--border);
            padding: 0 1.5rem; height: 54px; display: flex; align-items: center;
            gap: 1.5rem; position: sticky; top: 0; z-index: 100; }
  .logo { font-weight: 700; font-size: 16px; color: var(--text);
          letter-spacing: -0.03em; }
  .logo span { color: var(--accent); }
  .stats { display: flex; gap: 1.25rem; margin-left: auto; }
  .stat { text-align: center; }
  .stat .val { font-size: 18px; font-weight: 600; line-height: 1; }
  .stat .lbl { font-size: 10px; color: var(--text3); letter-spacing: 0.06em;
               text-transform: uppercase; margin-top: 2px; }
  .stat.kept .val { color: var(--green); }
  .stat.rejected .val { color: var(--red); }
  .stat.maybe .val { color: #f1c40f; }

  .toolbar { background: var(--surface); border-bottom: 1px solid var(--border);
             padding: 0.6rem 1.5rem; display: flex; gap: 0.75rem;
             align-items: center; flex-wrap: wrap; }
  .filter-btn { background: var(--surface2); border: 1px solid var(--border2);
                color: var(--text2); padding: 5px 14px; border-radius: 6px;
                font-size: 12px; cursor: pointer; transition: all 0.15s; }
  .filter-btn:hover { border-color: var(--accent); color: var(--text); }
  .filter-btn.active { background: var(--accent); border-color: var(--accent);
                        color: #fff; }
  .sort-select { background: var(--surface2); border: 1px solid var(--border2);
                 color: var(--text2); padding: 5px 10px; border-radius: 6px;
                 font-size: 12px; }
  .kbd-guide { display: flex; align-items: center; gap: 6px; font-size: 11px;
               color: var(--text3); margin-left: 0.5rem; }
  .kbd { background: var(--surface2); border: 1px solid var(--border2);
         border-radius: 4px; padding: 1px 6px; font-family: var(--mono);
         font-size: 10px; color: var(--text2); }
  .toolbar-right { margin-left: auto; display: flex; gap: 0.5rem; }
  .btn { padding: 6px 14px; border-radius: 6px; font-size: 12px; cursor: pointer;
         border: none; font-family: var(--font); transition: all 0.15s; }
  .btn-export { background: var(--accent); color: #fff; }
  .btn-export:hover { opacity: 0.85; }

  .grid-wrap { padding: 1.25rem 1.5rem; }
  .grid { display: grid;
          grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
          gap: 8px; }
  .card { background: var(--surface); border: 1px solid var(--border);
          border-radius: 8px; overflow: hidden; cursor: pointer;
          transition: border-color 0.15s, transform 0.1s; position: relative; }
  .card:hover { border-color: var(--border2); transform: translateY(-1px); }
  .card.kept { border-color: rgba(46,204,113,0.35); }
  .card.rejected { border-color: rgba(231,76,60,0.15); }
  .card.maybe { border-color: rgba(241,196,15,0.45); }

  .card-img-wrap { position: relative; aspect-ratio: 3/2; background: #111;
                   overflow: hidden; }
  .card-img { width: 100%; height: 100%; object-fit: cover;
              transition: opacity 0.2s; }
  .card-img.loading { opacity: 0; }
  .card-overlay { position: absolute; top: 0; left: 0; right: 0; bottom: 0;
                  display: flex; align-items: flex-start;
                  justify-content: space-between; padding: 6px; opacity: 0;
                  transition: opacity 0.15s; background: rgba(0,0,0,0.4); }
  .card:hover .card-overlay { opacity: 1; }
  .keep-btn, .reject-btn { width: 30px; height: 30px; border-radius: 50%;
                            border: none; cursor: pointer; font-size: 14px;
                            display: flex; align-items: center; justify-content: center;
                            transition: transform 0.1s; }
  .keep-btn { background: var(--green); }
  .keep-btn:hover { transform: scale(1.15); }
  .reject-btn { background: var(--red); }
  .reject-btn:hover { transform: scale(1.15); }

  .card-badge { position: absolute; top: 6px; left: 50%; transform: translateX(-50%); pointer-events: none; }
  .card.marked { outline: 2px solid var(--accent); }
  .painting .card { cursor: crosshair; }
  .painting .card-overlay { display: none; }
  .painting { user-select: none; }
  .card:focus-visible { outline: 2px solid var(--accent); }
  @media(max-width:900px) {
    .toolbar .kbd-guide, #project-path { display:none; }
    .header { padding:0 12px; gap:8px; }
    .header .stats { gap:10px; }
    .toolbar { padding:10px; gap:6px; }
    .lightbox .lb-info { flex-wrap:wrap; }
    .lightbox .lb-scores { display:none; }
  }
  .badge { display: inline-block; font-size: 10px; font-weight: 700;
           padding: 2px 7px; border-radius: 10px; text-transform: uppercase;
           letter-spacing: 0.05em; }
  .badge-keep { background: rgba(46,204,113,0.9); color: #fff; }
  .badge-reject { background: rgba(231,76,60,0.7); color: #fff; }
  .badge-maybe { background: rgba(241,196,15,0.92); color: #3a3000; }
  .badge-override { background: rgba(243,156,18,0.9); color: #fff; }

  .card-blink { position: absolute; bottom: 6px; left: 6px;
                background: rgba(231,76,60,0.85); color: #fff;
                font-size: 10px; padding: 2px 6px; border-radius: 4px; }

  .card-info { padding: 8px 10px; }
  .card-name { font-size: 11px; color: var(--text2); white-space: nowrap;
               overflow: hidden; text-overflow: ellipsis; margin-bottom: 4px; }
  .card-scores { display: flex; gap: 6px; flex-wrap: wrap; }
  .score-chip { font-family: var(--mono); font-size: 10px; color: var(--text3);
                background: var(--surface2); padding: 1px 5px; border-radius: 3px; }
  .score-chip.good { color: var(--green); }
  .score-chip.bad  { color: var(--red); }
  .score-chip.mid  { color: var(--amber); }
  .stars { color: #f1c40f; font-size: 11px; }

  .lightbox { position: fixed; inset: 0; background: rgba(0,0,0,0.93);
              display: flex; flex-direction: column; align-items: center;
              justify-content: center; z-index: 200; display: none; }
  .lightbox.open { display: flex; }
  .lb-img-wrap { flex: 1; display: flex; align-items: center;
                 justify-content: center; padding: 1rem; width: 100%; }
  .lb-img { max-width: 100%; max-height: 70vh; object-fit: contain;
            border-radius: 4px; }
  .lb-info { background: var(--surface); border-top: 1px solid var(--border);
             width: 100%; padding: 1rem 2rem; display: flex;
             align-items: center; gap: 2rem; }
  .lb-name { font-size: 15px; font-weight: 500; }
  .lb-scores { display: flex; gap: 1rem; }
  .lb-score { text-align: center; }
  .lb-score .v { font-size: 16px; font-weight: 600; }
  .lb-score .l { font-size: 10px; color: var(--text3); text-transform: uppercase;
                 letter-spacing: 0.06em; }
  .lb-actions { margin-left: auto; display: flex; gap: 0.75rem; }
  .lb-keep { background: var(--green); color: #fff; }
  .lb-reject { background: var(--red); color: #fff; }
  .lb-close { background: var(--surface2); color: var(--text2); }
  .lb-strip { display: flex; gap: 6px; padding: 6px 1rem; overflow-x: auto;
              width: 100%; justify-content: center; background: var(--surface);
              border-top: 1px solid var(--border); }
  .lb-strip:empty { display: none; }
  .lb-thumb { height: 64px; width: 96px; object-fit: cover; border-radius: 4px;
              border: 2px solid transparent; cursor: pointer; opacity: 0.7;
              flex: 0 0 auto; }
  .lb-thumb:hover { opacity: 1; }
  .lb-thumb.current { border-color: var(--accent); opacity: 1; }
  .lb-thumb.is-kept { box-shadow: 0 0 0 1px var(--green); }
  .lb-thumb.is-rejected { box-shadow: 0 0 0 1px var(--red); }
  .lb-nav { position: absolute; top: 50%; transform: translateY(-50%);
            background: rgba(255,255,255,0.08); border: none; color: #fff;
            width: 44px; height: 44px; border-radius: 50%; font-size: 20px;
            cursor: pointer; display: flex; align-items: center;
            justify-content: center; }
  .lb-prev { left: 1rem; }
  .lb-next { right: 1rem; }
  .lb-nav:hover { background: rgba(255,255,255,0.18); }
  .lb-stars { color: #f1c40f; font-size: 14px; letter-spacing: 2px; margin-top: 2px; }
  .stars .off, .lb-stars .off { color: var(--text3); }

  .survey { position: fixed; inset: 0; background: rgba(0,0,0,0.97);
            z-index: 250; display: none; flex-direction: column; }
  .survey.open { display: flex; }
  .survey-head { display: flex; align-items: center; gap: 1.5rem;
                 padding: 0.75rem 1.5rem; background: var(--surface);
                 border-bottom: 1px solid var(--border); font-size: 13px; }
  .survey-head .hint { color: var(--text3); font-size: 11px; margin-left: auto; }
  .survey-grid { flex: 1; display: grid; gap: 10px; padding: 10px;
                 grid-template-columns: repeat(auto-fit, minmax(320px, 1fr));
                 overflow: auto; align-content: center; }
  .sv-tile { background: var(--surface); border: 2px solid transparent;
             border-radius: 6px; cursor: pointer; display: flex;
             flex-direction: column; overflow: hidden; }
  .sv-tile.kept { box-shadow: 0 0 0 1px var(--green); }
  .sv-tile.rejected { box-shadow: 0 0 0 1px var(--red); opacity: 0.8; }
  .sv-tile.maybe { box-shadow: 0 0 0 1px var(--amber); }
  .sv-tile.focus { border-color: var(--accent); opacity: 1; }
  .sv-img { width: 100%; height: 52vh; object-fit: contain; background: #000; }
  .sv-meta { padding: 8px 10px; display: flex; flex-wrap: wrap; gap: 6px 10px;
             align-items: center; font-size: 11px; color: var(--text2); }
  .sv-name { color: var(--text); font-size: 12px; }
  .sv-top { color: var(--accent); font-size: 10px; text-transform: uppercase;
            letter-spacing: 0.06em; }

  .empty { text-align: center; padding: 4rem 2rem; color: var(--text3); }
  .empty h3 { font-size: 1.2rem; margin-bottom: 0.5rem; color: var(--text2); }

  .toast { position: fixed; bottom: 1.5rem; right: 1.5rem; z-index: 300;
           background: var(--surface); border: 1px solid var(--border2);
           border-radius: 8px; padding: 0.75rem 1.25rem; font-size: 13px;
           opacity: 0; transform: translateY(8px); transition: all 0.25s;
           pointer-events: none; }
  .toast.show { opacity: 1; transform: translateY(0); }
  .toast.success { border-color: var(--green); color: var(--green); }
  .toast.error { border-color: var(--red); color: var(--red); }

  .loading-screen { display: flex; align-items: center; justify-content: center;
                    height: 60vh; flex-direction: column; gap: 1rem;
                    color: var(--text3); }
  .spinner { width: 32px; height: 32px; border: 2px solid var(--border2);
             border-top-color: var(--accent); border-radius: 50%;
             animation: spin 0.8s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
</style>
</head>
<body>

<div class="header">
  <div class="logo">keh<span>pt</span></div>
  <div id="project-path" style="color:var(--text3);font-size:12px;"></div>
  <div class="stats">
    <div class="stat kept"><div class="val" id="stat-kept">-</div><div class="lbl">Kept</div></div>
    <div class="stat maybe"><div class="val" id="stat-maybe">-</div><div class="lbl">Maybe</div></div>
    <div class="stat rejected"><div class="val" id="stat-rejected">-</div><div class="lbl">Rejected</div></div>
    <div class="stat"><div class="val" id="stat-total">-</div><div class="lbl">Total</div></div>
    <div class="stat"><div class="val" id="stat-groups">-</div><div class="lbl">Groups</div></div>
  </div>
</div>

<div class="toolbar">
  <button class="filter-btn active" data-filter="all" onclick="setFilter('all')">All</button>
  <button class="filter-btn" data-filter="kept" onclick="setFilter('kept')">Kept</button>
  <button class="filter-btn" data-filter="maybe" onclick="setFilter('maybe')">Maybe</button>
  <button class="filter-btn" data-filter="rejected" onclick="setFilter('rejected')">Rejected</button>
  <button class="filter-btn" data-filter="uncertain" onclick="setFilter('uncertain')">Uncertain</button>
  <select class="sort-select" id="star-filter" title="Minimum star rating"
          onchange="setMinStars(this.value)">
    <option value="0">Any rating</option>
    <option value="1">1+ stars</option>
    <option value="2">2+ stars</option>
    <option value="3">3+ stars</option>
    <option value="4">4+ stars</option>
    <option value="5">5 stars</option>
  </select>
  <select class="sort-select" onchange="setSort(this.value)">
    <option value="composite-desc">Quality desc</option>
    <option value="composite-asc">Quality asc</option>
    <option value="ts-asc">Time asc</option>
    <option value="ts-desc">Time desc</option>
    <option value="sharpness-desc">Sharpness desc</option>
  </select>
  <select id="brush" class="sort-select" aria-label="Rating brush" onchange="setBrush()">
    <option value="">Rating brush off</option>
    <option value="5">Brush · 5 stars</option>
    <option value="4">Brush · 4 stars</option>
    <option value="3">Brush · 3 stars</option>
    <option value="2">Brush · 2 stars</option>
    <option value="1">Brush · 1 star</option>
    <option value="0">Brush · Clear stars</option>
  </select>
  <div class="kbd-guide" title="Keyboard shortcuts">
    <span class="kbd">K</span> Keep
    <span class="kbd">R</span> Reject
    <span class="kbd">0-5</span> Rate
    <span class="kbd">S</span> Survey
    <span class="kbd">&larr;&rarr;</span> Navigate
    <span class="kbd">Esc</span> Close
  </div>
  <div class="toolbar-right">
    <button class="btn btn-export" onclick="exportXMP()">Export XMP</button>
  </div>
</div>

<div class="grid-wrap">
  <div class="grid" id="grid">
    <div class="loading-screen">
      <div class="spinner"></div>
      <div>Loading project...</div>
    </div>
  </div>
</div>

<div class="lightbox" id="lightbox">
  <button class="lb-nav lb-prev" onclick="lbNav(-1)">&lsaquo;</button>
  <button class="lb-nav lb-next" onclick="lbNav(1)">&rsaquo;</button>
  <div class="lb-img-wrap">
    <img class="lb-img" id="lb-img" src="" alt="">
  </div>
  <div class="lb-strip" id="lb-strip" title="Other frames from this burst"></div>
  <div class="lb-info">
    <div>
      <div class="lb-name" id="lb-name"></div>
      <div class="lb-stars" id="lb-stars"></div>
      <div id="lb-reason" style="font-size:11px;color:var(--text3);margin-top:2px;"></div>
    </div>
    <div class="lb-scores" id="lb-scores"></div>
    <div class="lb-actions">
      <a class="btn lb-close" id="develop" target="_blank" rel="noopener">Develop</a>
      <button id="editor" hidden class="btn lb-close" onclick="openEditor()">Open in editor</button>
      <button class="btn lb-keep" onclick="lbOverride(true)">Keep</button>
      <button class="btn lb-reject" onclick="lbOverride(false)">Reject</button>
      <button class="btn lb-close" onclick="surveyOpen()" title="Compare this burst side by side (S)">Survey</button>
      <button class="btn lb-close" onclick="closeLightbox()">Close</button>
    </div>
  </div>
</div>

<div class="survey" id="survey">
  <div class="survey-head">
    <strong id="sv-title">Survey</strong>
    <span id="sv-count"></span>
    <span class="hint">&larr;&rarr; move &middot; K keep &middot; R reject &middot; 0-5 rate &middot; Enter/S/Esc back</span>
  </div>
  <div class="survey-grid" id="sv-grid"></div>
</div>

<div class="toast" id="toast" role="status"></div>

<script>
let allImages = [];
let filteredImages = [];
let currentFilter = 'all';
let minStars = 0;
let currentSort = 'composite-desc';
let lbIndex = -1;

async function loadProject() {
  try {
    const [proj, sels] = await Promise.all([
      fetch('/api/project').then(r => r.json()),
      fetch('/api/selections').then(r => r.json()),
    ]);
    document.getElementById('stat-kept').textContent = proj.kept;
    document.getElementById('stat-rejected').textContent = proj.rejected;
    document.getElementById('stat-maybe').textContent = proj.maybe || 0;
    document.getElementById('stat-total').textContent = proj.total_images;
    document.getElementById('stat-groups').textContent = proj.total_groups;
    document.getElementById('project-path').textContent =
      proj.directory.split('/').slice(-2).join('/');

    allImages = sels;
    applyFilterAndSort();
  } catch(e) {
    document.getElementById('grid').innerHTML =
      '<div class="empty"><h3>Failed to load project</h3><p>' + esc(e.message) + '</p></div>';
  }
}

function setFilter(f) {
  currentFilter = f;
  document.querySelectorAll('.filter-btn').forEach(b => b.classList.remove('active'));
  document.querySelector('[data-filter="' + f + '"]').classList.add('active');
  applyFilterAndSort();
}

function setMinStars(v) {
  minStars = parseInt(v, 10) || 0;
  applyFilterAndSort();
}

function setSort(s) {
  currentSort = s;
  applyFilterAndSort();
}

function applyFilterAndSort() {
  let imgs = [...allImages];

  if (currentFilter === 'kept')     imgs = imgs.filter(i => i.selected);
  if (currentFilter === 'rejected') imgs = imgs.filter(i => !i.selected && !i.maybe);
  if (currentFilter === 'maybe')    imgs = imgs.filter(i => i.maybe);
  if (currentFilter === 'uncertain') imgs = imgs.filter(i => (i.ai_confidence || 0) < 0.65);
  if (minStars > 0) imgs = imgs.filter(i => (i.star || 0) >= minStars);

  const [key, dir] = currentSort.split('-');
  const mult = dir === 'asc' ? 1 : -1;
  const getter = { composite: i => i.composite || 0,
                   ts: i => i.capture_ts || 0,
                   sharpness: i => i.sharpness || 0 };
  imgs.sort((a,b) => mult * ((getter[key]?.(a)||0) - (getter[key]?.(b)||0)));

  filteredImages = imgs;
  renderGrid(imgs);
}

function renderGrid(imgs) {
  const grid = document.getElementById('grid');
  if (!imgs.length) {
    grid.innerHTML = '<div class="empty"><h3>No images match filter</h3></div>';
    return;
  }

  grid.innerHTML = imgs.map((img, idx) => {
    const q = img.composite || 0;
    const qClass = q >= 0.7 ? 'good' : q >= 0.45 ? 'mid' : 'bad';
    const cardClass = img.selected ? 'kept' : (img.maybe ? 'maybe' : 'rejected');
    const badgeClass = img.human_override ? 'badge-override'
      : (img.selected ? 'badge-keep' : (img.maybe ? 'badge-maybe' : 'badge-reject'));
    const badgeText  = img.human_override ? 'Override'
      : (img.selected ? 'Keep' : (img.maybe ? 'Maybe' : 'Reject'));
    const stars = img.star ? '*'.repeat(img.star) : '';

    const expQ = (img.exposure||0) >= 0.65 ? 'good' : (img.exposure||0) >= 0.4 ? 'mid' : 'bad';
    const shpQ = (img.sharpness||0) >= 0.6 ? 'good' : (img.sharpness||0) >= 0.35 ? 'mid' : 'bad';

    return `
    <div class="card ${cardClass}" tabindex="0" data-id="${img.id}" data-idx="${idx}" onclick="if(!brush.value)openLightbox(${idx})"
         onkeydown="if(event.target===this && event.key==='Enter')openLightbox(${idx})">
      <div class="card-img-wrap">
        <img class="card-img loading" loading="lazy" draggable="false" src="/api/preview/${img.id}"
          onload="this.classList.remove('loading')"
          onerror="this.classList.remove('loading');this.removeAttribute('src')"  alt="${esc(img.filename)}">
        <div class="card-overlay">
          <button class="keep-btn" onclick="quickOverride(event,${img.id},true)">K</button>
          <button class="reject-btn" onclick="quickOverride(event,${img.id},false)">R</button>
        </div>
        <div class="card-badge"><span class="badge ${badgeClass}">${badgeText}</span></div>
        ${img.blink_flag ? '<div class="card-blink">Blink</div>' : ''}
      </div>
      <div class="card-info">
        <div class="card-name">${esc(img.filename)}</div>
        <div class="card-scores">
          <span class="score-chip ${qClass}">Q ${(q*100).toFixed(0)}%</span>
          <span class="score-chip ${shpQ}">Shp ${((img.sharpness||0)*100).toFixed(0)}%</span>
          <span class="score-chip ${expQ}">Exp ${((img.exposure||0)*100).toFixed(0)}%</span>
          ${img.face_count ? `<span class="score-chip">F${img.face_count}</span>` : ''}
        </div>
        ${stars ? `<div class="stars">${stars}</div>` : ''}
      </div>
    </div>`;
  }).join('');
}

const brush = document.getElementById('brush');
const grid = document.getElementById('grid');
const stroke = new Set();
let painting = false;
let saving = false;

function setBrush() {
  grid.classList.toggle('painting', !!brush.value);
  if (brush.value) showToast('Click or drag across frames to rate · Esc to stop');
}
function markCard(event) {
  const card = event.target.closest('.card');
  if (!painting || !card || stroke.size >= 250) return;
  card.classList.add('marked');
  stroke.add(Number(card.dataset.id));
}
grid.addEventListener('pointerdown', e => {
  if (!brush.value || saving || e.button !== 0 || !e.target.closest('.card')) return;
  painting = true;
  markCard(e);
});
grid.addEventListener('pointerover', markCard);
function cancelStroke() {
  painting = false;
  stroke.clear();
  grid.querySelectorAll('.marked').forEach(el => el.classList.remove('marked'));
}
window.addEventListener('pointercancel', cancelStroke);
window.addEventListener('blur', cancelStroke);
window.addEventListener('pointerup', async () => {
  if (!painting) return;
  const ids = [...stroke], star = Number(brush.value);
  cancelStroke();
  saving = true;
  try {
    const r = await fetch('/api/rate', {method:'POST', headers:{'Content-Type':'application/json'},
      body:JSON.stringify({ids, star})});
    if (!r.ok) throw new Error();
    const {results} = await r.json();
    const changed = results.filter(item => item.changed);
    changed.forEach(item => applyDecision(item.image_id, true, item.star));
    refreshStats();
    applyFilterAndSort();
    showToast(`Updated ${changed.length} of ${ids.length} frames`, 'success');
  } catch {
    showToast('Could not save ratings. Reload to check your changes.', 'error');
  } finally {
    saving = false;
  }
});

async function openEditor() {
  const img = filteredImages[lbIndex];
  try {
    const r = await fetch('/api/open/' + img.id, {method:'POST',
      headers:{'Content-Type':'application/json'}, body:'{}'});
    if (!r.ok) throw new Error();
    showToast('Sent to editor', 'success');
  } catch { showToast('Could not open original', 'error'); }
}

async function quickOverride(e, imageId, selected) {
  e.stopPropagation();
  await doOverride(imageId, selected);
}

function openLightbox(idx) {
  lbIndex = idx;
  renderLightbox();
  document.getElementById('lightbox').classList.add('open');
}

function closeLightbox() {
  document.getElementById('lightbox').classList.remove('open');
}

function lbNav(dir) {
  lbIndex = Math.max(0, Math.min(filteredImages.length - 1, lbIndex + dir));
  renderLightbox();
}

function renderLightbox() {
  const img = filteredImages[lbIndex];
  if (!img) return;
  document.getElementById('develop').href = '/edit/' + img.id;
  document.getElementById('lb-img').src = '/api/preview/' + img.id;
  document.getElementById('lb-name').textContent = img.filename;
  document.getElementById('lb-stars').innerHTML = starsHtml(img.star);
  document.getElementById('lb-reason').textContent =
    `${img.reason || ''} - Confidence: ${((img.ai_confidence||0)*100).toFixed(0)}%`;
  renderFilmstrip(img);
  document.getElementById('lb-scores').innerHTML = `
    <div class="lb-score"><div class="v">${((img.composite||0)*100).toFixed(0)}%</div><div class="l">Quality</div></div>
    <div class="lb-score"><div class="v">${((img.sharpness||0)*100).toFixed(0)}%</div><div class="l">Sharp</div></div>
    <div class="lb-score"><div class="v">${((img.exposure||0)*100).toFixed(0)}%</div><div class="l">Exposure</div></div>
    <div class="lb-score"><div class="v">${img.face_count||0}</div><div class="l">Faces</div></div>
    <div class="lb-score"><div class="v" style="color:${img.blink_flag?'var(--red)':'var(--green)'}">
      ${img.blink_flag?'YES':'NO'}</div><div class="l">Blink</div></div>
  `;
}

// Other frames from the same burst/duplicate group, so the photographer can
// compare them side by side without leaving the lightbox.
function renderFilmstrip(img) {
  const strip = document.getElementById('lb-strip');
  if (img.group_id === null || img.group_id === undefined) { strip.innerHTML = ''; return; }
  const members = allImages
    .filter(i => i.group_id === img.group_id)
    .sort((a, b) => (a.capture_ts || 0) - (b.capture_ts || 0));
  if (members.length < 2) { strip.innerHTML = ''; return; }
  strip.innerHTML = members.map(m => {
    const cls = ['lb-thumb', m.selected ? 'is-kept' : 'is-rejected',
                 m.id === img.id ? 'current' : ''].join(' ');
    return `<img class="${cls}" src="/api/preview/${m.id}" alt="${esc(m.filename)}"
      title="${esc(m.filename)} - Q ${((m.composite||0)*100).toFixed(0)}%${m.selected ? ' (kept)' : ''}"
      onclick="lbJump(${m.id})">`;
  }).join('');
}

function lbJump(imageId) {
  let idx = filteredImages.findIndex(i => i.id === imageId);
  if (idx < 0) {
    // The frame is hidden by the current filters, so widen to All.
    currentFilter = 'all';
    minStars = 0;
    document.getElementById('star-filter').value = '0';
    document.querySelectorAll('.filter-btn').forEach((b, n) => b.classList.toggle('active', n === 0));
    applyFilterAndSort();
    idx = filteredImages.findIndex(i => i.id === imageId);
  }
  if (idx >= 0) { lbIndex = idx; renderLightbox(); }
}

async function lbOverride(selected) {
  const img = filteredImages[lbIndex];
  if (!img) return;
  await doOverride(img.id, selected);
  closeLightbox();
}

async function doOverride(imageId, selected) {
  try {
    const r = await fetch(`/api/override/${imageId}`, {
      method: 'POST',
      headers: {'Content-Type': 'application/json'},
      body: JSON.stringify({selected}),
    });
    if (!r.ok) throw new Error('Override failed');
    const data = await r.json();

    applyDecision(imageId, selected, data.star);
    refreshStats();
    applyFilterAndSort();
    showToast(selected ? 'Marked as keep' : 'Marked as reject', 'success');
  } catch(e) {
    showToast('Override failed', 'error');
  }
}

// Mirror a saved human call into the in-memory list.
function applyDecision(imageId, selected, star) {
  const img = allImages.find(i => i.id === imageId);
  if (!img) return;
  img.selected = selected;
  img.maybe = false;
  img.human_override = true;
  img.pick_flag = selected ? 'pick' : 'reject';
  if (star !== undefined && star !== null) img.star = star;
}

function refreshStats() {
  const kept = allImages.filter(i => i.selected).length;
  const maybes = allImages.filter(i => i.maybe).length;
  document.getElementById('stat-kept').textContent = kept;
  document.getElementById('stat-maybe').textContent = maybes;
  document.getElementById('stat-rejected').textContent = allImages.length - kept - maybes;
}

function starsHtml(n) {
  n = n || 0;
  return '&#9733;'.repeat(n) + '<span class="off">' + '&#9733;'.repeat(5 - n) + '</span>';
}

function esc(s) {
  return String(s).replace(/[&<>"]/g, c => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;'}[c]));
}

// 1-5 stars keep the frame at that rating; 0 clears the stars of a kept frame.
async function doRate(imageId, star) {
  try {
    const r = await fetch(`/api/rate/${imageId}`, {
      method: 'POST',
      headers: {'Content-Type': 'application/json'},
      body: JSON.stringify({star}),
    });
    if (!r.ok) throw new Error('Rating failed');
    const data = await r.json();
    if (!data.changed) {
      showToast('Nothing to clear: frame is not kept', '');
      return;
    }
    const img = allImages.find(i => i.id === imageId);
    const wasKept = img ? img.selected : true;
    applyDecision(imageId, true, data.star);
    refreshStats();
    applyFilterAndSort();
    showToast(data.star === 0 ? 'Rating cleared'
      : `${data.star} star${data.star === 1 ? '' : 's'}${wasKept ? '' : ' (kept)'}`, 'success');
  } catch(e) {
    showToast('Rating failed', 'error');
  }
}

async function lbRate(star) {
  const img = filteredImages[lbIndex];
  if (!img) return;
  const id = img.id;
  await doRate(id, star);
  // The list is re-sorted and re-filtered after a change; find the frame again.
  const idx = filteredImages.findIndex(i => i.id === id);
  if (idx >= 0) { lbIndex = idx; renderLightbox(); return; }
  if (!filteredImages.length) { closeLightbox(); return; }
  lbIndex = Math.min(lbIndex, filteredImages.length - 1);
  renderLightbox();
}

// ── Survey: every frame of the current burst group, side by side ─────────
let svIds = [];
let svFocus = 0;

function surveyIsOpen() {
  return document.getElementById('survey').classList.contains('open');
}

function surveyOpen() {
  const cur = filteredImages[lbIndex];
  if (!cur) return;
  const members = (cur.group_id === null || cur.group_id === undefined) ? [] :
    allImages.filter(i => i.group_id === cur.group_id)
             .sort((a, b) => (a.capture_ts || 0) - (b.capture_ts || 0));
  if (members.length < 2) { showToast('No other frames in this group', ''); return; }
  svIds = members.map(m => m.id);
  svFocus = Math.max(0, svIds.indexOf(cur.id));
  document.getElementById('survey').classList.add('open');
  renderSurvey();
}

function surveyClose() {
  document.getElementById('survey').classList.remove('open');
  lbJump(svIds[svFocus]);
}

function renderSurvey() {
  const members = svIds.map(id => allImages.find(i => i.id === id)).filter(Boolean);
  if (!members.length) return;
  const top = members.reduce((b, m) => (m.composite || 0) > (b.composite || 0) ? m : b, members[0]);
  document.getElementById('sv-count').textContent =
    `${members.length} frames, ${members.filter(m => m.selected).length} kept`;
  document.getElementById('sv-grid').innerHTML = members.map((m, n) => {
    const state = m.selected ? 'kept' : (m.maybe ? 'maybe' : 'rejected');
    const label = m.selected ? 'Keep' : (m.maybe ? 'Maybe' : 'Reject');
    return `
    <div class="sv-tile ${state}${n === svFocus ? ' focus' : ''}" onclick="svSetFocus(${n})">
      <img class="sv-img" src="/api/preview/${m.id}" alt="${esc(m.filename)}">
      <div class="sv-meta">
        <span class="sv-name">${esc(m.filename)}</span>
        <span>${label}</span>
        <span class="stars">${starsHtml(m.star)}</span>
        <span>Q ${((m.composite||0)*100).toFixed(0)}%</span>
        <span>Shp ${((m.sharpness||0)*100).toFixed(0)}%</span>
        ${m.blink_flag ? '<span style="color:var(--red)">Blink</span>' : ''}
        ${m.id === top.id ? '<span class="sv-top">Top score</span>' : ''}
      </div>
    </div>`;
  }).join('');
}

function svSetFocus(n) {
  svFocus = Math.max(0, Math.min(svIds.length - 1, n));
  renderSurvey();
}

async function surveyKey(e) {
  const id = svIds[svFocus];
  if (e.key === 'Escape' || e.key === 'Enter' || e.key === 's' || e.key === 'S') {
    e.preventDefault(); surveyClose(); return;
  }
  if (e.key === 'ArrowLeft')  { e.preventDefault(); svSetFocus(svFocus - 1); return; }
  if (e.key === 'ArrowRight') { e.preventDefault(); svSetFocus(svFocus + 1); return; }
  if (e.key === 'k' || e.key === 'K') await doOverride(id, true);
  else if (e.key === 'r' || e.key === 'R') await doOverride(id, false);
  else if (e.key.length === 1 && e.key >= '0' && e.key <= '5') await doRate(id, Number(e.key));
  else return;
  renderSurvey();
}

async function exportXMP() {
  showToast('Exporting XMP sidecars...', '');
  try {
    const r = await fetch('/api/export', {method: 'POST'});
    const data = await r.json();
    if (!r.ok || data.failed) throw new Error();
    const kept = data.protected
      ? `, ${data.protected} existing sidecar${data.protected === 1 ? '' : 's'} left untouched`
      : '';
    showToast(`${data.written} XMP files written${kept}`, 'success');
  } catch(e) {
    showToast('Export failed', 'error');
  }
}

let toastTimer;
function showToast(msg, type='') {
  const el = document.getElementById('toast');
  el.textContent = msg;
  el.className = `toast show ${type}`;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => el.classList.remove('show'), 2500);
}

document.addEventListener('keydown', e => {
  // Leave browser shortcuts alone (Cmd+R reloads, it must not reject a frame).
  if (e.ctrlKey || e.metaKey || e.altKey) return;
  if (e.key === 'Escape' && brush.value) {
    cancelStroke(); brush.value = ''; setBrush();
  }
  if (surveyIsOpen()) { surveyKey(e); return; }
  const lb = document.getElementById('lightbox');
  if (lb.classList.contains('open')) {
    if (e.key === 'Escape') closeLightbox();
    if (e.key === 'ArrowLeft')  lbNav(-1);
    if (e.key === 'ArrowRight') lbNav(1);
    if (e.key === 'k' || e.key === 'K') lbOverride(true);
    if (e.key === 'r' || e.key === 'R') lbOverride(false);
    if (e.key === 's' || e.key === 'S') surveyOpen();
    if (e.key.length === 1 && e.key >= '0' && e.key <= '5') lbRate(Number(e.key));
  }
});

loadProject();
</script>
</body>
</html>"""


def start_server(directory: Path, host: str = "127.0.0.1", port: int = 7842, editor=None):
    """Start the Flask review server."""
    serve_local(create_app(Path(directory), editor), host, port)
