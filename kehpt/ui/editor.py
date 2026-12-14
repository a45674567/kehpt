"""Non-destructive adjustments for one indexed photograph at a time."""

from functools import lru_cache
from io import BytesIO
from pathlib import Path
from threading import Lock
from uuid import uuid4

from flask import abort, jsonify, render_template, request, send_file
from PIL import Image

from .. import develop, native
from ..db import ProjectDB
from ..delivery import sha256_file
from ..ingestion import SUPPORTED_EXTENSIONS
from ..storage import confined


def register_editor(app, project):
    # Bound memory even if several tabs are rendering high-resolution RAW files.
    rendering = Lock()

    def original(image_id):
        if image_id > 2**63 - 1:
            abort(404)
        with ProjectDB(project) as db:
            rows = db.get_images("id=?", (image_id,))
            if not rows:
                abort(404)
            saved = db.get_meta(develop.edit_key(image_id), {})
        try:
            path = confined(project, Path(rows[0]["path"]))
            if path.suffix.lower() not in SUPPORTED_EXTENSIONS or not path.is_file():
                abort(404)
            stat = path.stat()
            # Expose a string because JS cannot exactly represent nanoseconds.
            stamp = f"{stat.st_size}-{stat.st_mtime_ns}-{stat.st_ctime_ns}"
            return path, stamp, saved
        except OSError:
            abort(404)

    @lru_cache(maxsize=2)
    def preview(path, stamp):
        image = develop.load_image(path)
        image.thumbnail((1600, 1600), Image.Resampling.LANCZOS)
        return image

    @app.get("/edit/<int:image_id>")
    def edit_photo(image_id):
        path, stamp, saved = original(image_id)
        digest = sha256_file(path)
        changed = bool(saved and saved["sha256"] != digest)
        settings = saved["settings"] if saved and not changed else develop.DEFAULTS
        return render_template(
            "edit.html",
            filename=path.name,
            image_id=image_id,
            controls=native.CONTROLS,
            groups=native.GROUPS,
            installed=bool(native.executable()),
            state=dict(
                settings=develop.saved_settings(settings),
                defaults=develop.DEFAULTS,
                revision=saved.get("revision"),
                stamp=stamp,
                digest=digest,
                changed=changed,
            ),
        )

    @app.post("/edit/<int:image_id>/<action>")
    def process_edit(image_id, action):
        if action not in {"preview", "save", "download"}:
            abort(404)
        payload = request.get_json(silent=True)
        if not isinstance(payload, dict):
            abort(400)
        try:
            settings = develop.validate_settings(payload.get("settings"))
        except ValueError as exc:
            return jsonify(error=str(exc)), 400
        path, stamp, _ = original(image_id)
        changed = "The original changed. Reload before editing."
        if stamp != payload.get("stamp"):
            return jsonify(error=changed), 409
        if action in ("save", "download"):
            digest = sha256_file(path)
            if digest != payload.get("digest"):
                return jsonify(error=changed), 409
        if native.active(settings) and not native.executable():
            return jsonify(error=native.INSTALL), 422
        if action == "save":
            key = develop.edit_key(image_id)
            revision = uuid4().hex
            with ProjectDB(project) as db, db.transaction():
                current = db.get_meta(key, {})
                if current.get("revision") != payload.get("revision"):
                    return jsonify(
                        error="Edits changed in another tab. Reload first."
                    ), 409
                db.set_meta(
                    key, dict(revision=revision, sha256=digest, settings=settings)
                )
            return jsonify(revision=revision)
        full = action == "download"
        with rendering:
            try:
                source = develop.load_image(path) if full else preview(path, stamp)
                curve = bytearray()
                image, _ = develop.render(
                    source, curves=None, curve_out=curve, **settings
                )
                data = BytesIO()
                image.save(data, "JPEG", quality=93 if full else 87)
                data.seek(0)
            except Exception:
                app.logger.exception("Could not render image %s", image_id)
                return jsonify(
                    error="Could not decode this original. Check file and camera support."
                ), 422
            if original(image_id)[1] != stamp:
                return jsonify(error=changed), 409
        response = send_file(
            data,
            mimetype="image/jpeg",
            as_attachment=full,
            download_name=f"photo-{image_id:06d}.jpg",
        )
        if curve and not full:
            response.headers["X-Kehpt-Curve"] = curve.hex()
        return response
