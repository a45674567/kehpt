"""tests/test_ui_rating.py — star rating endpoint and survey mode (CULL-07)."""

import re

import pytest

from kehpt.db import ProjectDB
from kehpt.selection import run_selection


@pytest.fixture
def ui(make_project):
    """A culled project of four frames: one kept (A), three not kept.

    Returns (client, folder, ids) where ids maps filename -> image id.
    """
    from kehpt.ui.server import create_app

    specs = [
        {"name": "A.jpg", "composite": 0.90, "group": 0},
        {"name": "B.jpg", "composite": 0.40, "group": 1},
        {"name": "C.jpg", "composite": 0.30, "group": 2},
        {"name": "D.jpg", "composite": 0.20, "group": 3},
    ]
    db, folder = make_project(specs)
    run_selection(db, target_count=1)
    ids = {r["filename"]: r["id"] for r in db.get_selections()}
    return create_app(folder).test_client(), folder, ids


def sel(folder, image_id):
    db = ProjectDB(folder)
    with db.connect():
        return dict(next(r for r in db.get_selections() if r["id"] == image_id))


def corrections(folder):
    db = ProjectDB(folder)
    with db.connect():
        return [dict(r) for r in db.get_corrections()]


def test_setup_keeps_only_the_best_frame(ui):
    _, folder, ids = ui
    assert sel(folder, ids["A.jpg"])["selected"] == 1
    assert sel(folder, ids["B.jpg"])["selected"] == 0


def test_rating_an_unkept_frame_keeps_it_and_records_a_correction(ui):
    client, folder, ids = ui
    r = client.post(f"/api/rate/{ids['B.jpg']}", json={"star": 4})
    data = r.get_json()
    assert r.status_code == 200
    assert data["changed"] is True and data["selected"] is True and data["star"] == 4

    row = sel(folder, ids["B.jpg"])
    assert (row["selected"], row["star"], row["human_override"]) == (1, 4, 1)
    assert row["pick_flag"] == "pick" and row["colour_label"] == "green"
    assert "[human-override]" in row["reason"]

    found = corrections(folder)
    assert len(found) == 1
    assert (found[0]["image_id"], found[0]["ai_decision"],
            found[0]["human_decision"]) == (ids["B.jpg"], 0, 1)


def test_rating_a_kept_frame_changes_stars_only(ui):
    client, folder, ids = ui
    before = sel(folder, ids["A.jpg"])
    r = client.post(f"/api/rate/{ids['A.jpg']}", json={"star": 2})
    assert r.get_json()["star"] == 2
    after = sel(folder, ids["A.jpg"])
    assert after["selected"] == 1 and after["star"] == 2
    assert after["human_override"] == 1
    assert after["composite"] == before["composite"]
    assert corrections(folder) == []          # keep stayed a keep: no correction


def test_second_rating_does_not_add_another_correction(ui):
    client, folder, ids = ui
    client.post(f"/api/rate/{ids['B.jpg']}", json={"star": 3})
    client.post(f"/api/rate/{ids['B.jpg']}", json={"star": 5})
    assert sel(folder, ids["B.jpg"])["star"] == 5
    assert len(corrections(folder)) == 1


def test_rating_a_frame_the_photographer_rejected_is_not_a_correction(ui):
    client, folder, ids = ui
    client.post(f"/api/override/{ids['A.jpg']}", json={"selected": False})
    n = len(corrections(folder))             # the override itself is recorded
    client.post(f"/api/rate/{ids['A.jpg']}", json={"star": 5})
    assert sel(folder, ids["A.jpg"])["selected"] == 1
    assert len(corrections(folder)) == n     # the AI's view is no longer known


def test_zero_clears_stars_of_a_kept_frame_and_keeps_it(ui):
    client, folder, ids = ui
    r = client.post(f"/api/rate/{ids['A.jpg']}", json={"star": 0})
    assert r.get_json()["changed"] is True
    row = sel(folder, ids["A.jpg"])
    assert row["selected"] == 1 and row["star"] == 0 and row["human_override"] == 1


def test_zero_on_an_unkept_frame_changes_nothing(ui):
    client, folder, ids = ui
    before = sel(folder, ids["B.jpg"])
    r = client.post(f"/api/rate/{ids['B.jpg']}", json={"star": 0})
    assert r.get_json()["changed"] is False
    assert sel(folder, ids["B.jpg"]) == before
    assert corrections(folder) == []


def test_rating_a_maybe_frame_keeps_it(make_project):
    from kehpt.selection import is_maybe
    from kehpt.ui.server import create_app

    specs = [{"name": f"M{i}.jpg", "composite": 0.80 - i * 0.02, "group": i}
             for i in range(6)]
    db, folder = make_project(specs)
    run_selection(db, target_count=2, maybe_margin=0.2)
    maybes = [dict(r) for r in db.get_selections() if is_maybe(r)]
    assert maybes, "fixture should produce at least one Maybe"

    client = create_app(folder).test_client()
    data = client.post(f"/api/rate/{maybes[0]['id']}", json={"star": 3}).get_json()
    assert data["selected"] is True and data["maybe"] is False
    assert not is_maybe(sel(folder, maybes[0]["id"]))


@pytest.mark.parametrize("bad", [-1, 6, 3.5, "3", None, True, [3]])
def test_invalid_star_is_rejected(ui, bad):
    client, folder, ids = ui
    before = sel(folder, ids["B.jpg"])
    r = client.post(f"/api/rate/{ids['B.jpg']}", json={"star": bad})
    assert r.status_code == 400
    assert sel(folder, ids["B.jpg"]) == before


def test_missing_star_and_bad_body_are_rejected(ui):
    client, _, ids = ui
    assert client.post(f"/api/rate/{ids['B.jpg']}", json={}).status_code == 400
    assert client.post(f"/api/rate/{ids['B.jpg']}", data="nope").status_code == 400


def test_unknown_image_is_404(ui):
    client, _, _ = ui
    assert client.post("/api/rate/99999", json={"star": 3}).status_code == 404


def test_rating_survives_a_re_cull(ui):
    client, folder, ids = ui
    client.post(f"/api/rate/{ids['C.jpg']}", json={"star": 5})
    db = ProjectDB(folder).connect()
    try:
        run_selection(db, target_count=1)
    finally:
        db.close()
    row = sel(folder, ids["C.jpg"])
    assert (row["selected"], row["star"], row["human_override"]) == (1, 5, 1)


def test_rating_is_written_to_the_sidecar(ui):
    client, folder, ids = ui
    client.post(f"/api/rate/{ids['B.jpg']}", json={"star": 4})
    assert client.post("/api/export").status_code == 200
    xmp = (folder / "B.xmp").read_text(encoding="utf-8")
    assert re.search(r'Rating(="|>)4', xmp)


def test_override_still_derives_stars_from_the_score(ui):
    client, folder, ids = ui
    data = client.post(f"/api/override/{ids['B.jpg']}", json={"selected": True}).get_json()
    assert data["success"] is True and data["selected"] is True
    assert data["star"] == 3                  # composite 0.40 -> 3 stars
    assert sel(folder, ids["B.jpg"])["star"] == 3
    data = client.post(f"/api/override/{ids['B.jpg']}", json={"selected": False}).get_json()
    assert data["star"] == 0


def test_page_ships_survey_and_rating_controls(ui):
    client, _, _ = ui
    html = client.get("/").get_data(as_text=True)
    for needle in ('id="survey"', "function surveyOpen", "function doRate",
                   "/api/rate/", 'id="lb-stars"', 'class="signature" role="img" aria-label="Kehpt"'):
        assert needle in html, needle
    assert "--primitive-butter: #FFE569" in html
    assert "<!-- Horizon -->" not in html
    assert "fix<span>xer" not in html
    # Browser shortcuts must not trigger keep/reject.
    assert "e.metaKey" in html
