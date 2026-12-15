"""Keep the reference UI and standalone proofs consistent with the Rust app."""

from base64 import b64encode
from functools import lru_cache
from importlib.resources import files


@lru_cache(maxsize=1)
def _head():
    assets = files("kehpt.ui").joinpath("brand")

    def text(name):
        return assets.joinpath(name).read_text(encoding="utf-8")

    def uri(name):
        mime = "font/woff2" if name.endswith(".woff2") else "image/svg+xml"
        if name.endswith(".ttf"):
            mime = "font/ttf"
        encoded = b64encode(assets.joinpath(name).read_bytes()).decode("ascii")
        return f"data:{mime};base64,{encoded}"

    css = text("theme.css") + text("horizon.css")
    for name in ("Quicksand.ttf", "Inter-Latin.woff2", "InstrumentSerif-Italic-Latin.woff2"):
        css = css.replace("../Type/" + name, uri(name))
    for name in ("Signature-Ink.svg", "Signature-Reverse.svg"):
        css = css.replace(name, uri(name))
    notices = text("OFL-Quicksand.txt") + text("OFL-Inter.txt") + text("OFL-InstrumentSerif.txt")
    icon = uri("favicon.svg")
    return f'<link rel="icon" href="{icon}"><style>{css}/*{notices}*/</style>'


def embed_theme(page):
    return page.replace("<!-- Horizon -->", _head(), 1)
