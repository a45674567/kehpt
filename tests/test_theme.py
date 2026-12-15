"""Regression checks for the offline UI shared by both applications."""

from importlib.resources import files

import pytest

from kehpt.ui import embed_theme


@pytest.mark.parametrize("name", ["review", "edit", "proof", "library", "transcript", "duplicates", "people", "cloud"])
def test_theme_is_local_and_self_contained(name):
    source = files("kehpt.ui.templates").joinpath(f"{name}.html").read_text(encoding="utf-8")
    page = embed_theme(source)
    assert "<!-- Theme -->" not in page
    assert page.count("data:image/svg+xml;base64,") == 1
    assert "prefers-color-scheme" in page
    assert "prefers-reduced-motion" in page
    assert "forced-colors" in page
    assert "@font-face" not in page
    assert 'data-theme="' not in page
    assert embed_theme(page) == page


def test_review_has_one_source():
    from kehpt.ui.server import _render_ui

    template = files("kehpt.ui.templates").joinpath("review.html").read_text(encoding="utf-8")
    assert _render_ui() == template
