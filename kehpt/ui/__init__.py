"""Local browser screens and self-contained gallery exports."""

from functools import lru_cache
from importlib.resources import files


@lru_cache(maxsize=1)
def _horizon():
    return files("kehpt.ui.templates").joinpath("horizon.html").read_text(encoding="utf-8")


def embed_theme(page):
    return page.replace("<!-- Horizon -->", _horizon(), 1)
