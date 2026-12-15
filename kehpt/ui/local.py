"""Shared request boundaries for local-only browser tools."""

from flask import abort, request

from . import embed_theme


def secure_local(app):
    app.config["MAX_CONTENT_LENGTH"] = 64 * 1024

    @app.before_request
    def local_request():
        if request.host.split(":")[0].lower() not in ("localhost", "127.0.0.1"):
            abort(403)
        if request.headers.get("Sec-Fetch-Site") not in (None, "same-origin", "none"):
            abort(403)
        if request.method != "GET":
            origin = request.headers.get("Origin")
            if origin is not None and origin != request.host_url.rstrip("/"):
                abort(403)

    @app.after_request
    def local_response(response):
        if response.mimetype == "text/html" and not response.direct_passthrough:
            response.set_data(embed_theme(response.get_data(as_text=True)))
        response.headers.update(
            {
                "Cache-Control": "no-store",
                "X-Frame-Options": "DENY",
                "X-Content-Type-Options": "nosniff",
                "Cross-Origin-Resource-Policy": "same-origin",
                "Referrer-Policy": "same-origin",
                "Content-Security-Policy": (
                    "default-src 'self'; img-src 'self' blob: data:; font-src 'self' data:; script-src 'self' 'unsafe-inline'; "
                    "style-src 'self' 'unsafe-inline'; object-src 'none'; "
                    "frame-ancestors 'none'; base-uri 'none'; form-action 'self'"
                ),
            }
        )
        return response


def serve_local(app, host, port):
    from waitress import serve

    if host not in ("localhost", "127.0.0.1"):
        raise ValueError("Kehpt only accepts loopback connections")
    serve(app, host="127.0.0.1", port=port, threads=6, max_request_body_size=65536)
