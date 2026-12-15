"""Regression checks for the offline UI shared by both applications."""

from importlib.resources import files

import pytest

from kehpt.ui import embed_theme


@pytest.mark.parametrize("name", ["review", "edit", "proof", "library", "transcript"])
def test_theme_is_local_and_self_contained(name):
    source = files("kehpt.ui.templates").joinpath(f"{name}.html").read_text(encoding="utf-8")
    page = embed_theme(source)
    assert "<!-- Horizon -->" not in page
    assert page.count("--primitive-butter: #FFE569") == 1
    assert 'class="signature" role="img" aria-label="Kehpt"' in page
    assert "prefers-reduced-motion" in page
    assert "https://fonts." not in page
    assert page.count("data:font/woff2;base64,") == 2
    assert page.count("data:image/svg+xml;base64,") == 3
    assert page.count("data:font/ttf;base64,") == 1
    assert "--font-rounded: Quicksand" in page
    assert "The Quicksand Project Authors" in page
    assert "../Type/" not in page
    assert "SIL OPEN FONT LICENSE" in page
    theme = "light" if name == "proof" else "dark"
    assert f'data-theme="{theme}"' in page
    assert embed_theme(page) == page


def test_review_has_one_source():
    from kehpt.ui.server import _render_ui

    template = files("kehpt.ui.templates").joinpath("review.html").read_text(encoding="utf-8")
    assert _render_ui() == template
