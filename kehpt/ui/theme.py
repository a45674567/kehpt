"""Embed the same system theme as the Rust app in standalone local pages."""

from base64 import b64encode
from functools import lru_cache
from importlib.resources import files


@lru_cache(maxsize=1)
def _head():
    assets = files("kehpt.ui")
    css = assets.joinpath("theme.css").read_text(encoding="utf-8")
    icon = b64encode(assets.joinpath("favicon.svg").read_bytes()).decode("ascii")
    return f'<link rel="icon" href="data:image/svg+xml;base64,{icon}"><style>{css}</style>'


def embed_theme(page):
    return page.replace("<!-- Theme -->", _head(), 1)
