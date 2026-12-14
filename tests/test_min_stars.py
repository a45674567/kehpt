"""tests/test_min_stars.py — copy-picks --min-stars and the review UI star filter."""

import json

import pytest
from click.testing import CliRunner

from kehpt.cli import cli
from kehpt.delivery import MANIFEST_NAME, deliver_picks, plan_delivery
from kehpt.selection import run_selection


def _rated_project(make_project):
    """Five kept frames rated 0, 2, 3, 4 and 5 stars."""
    specs = [{"name": f"p{i}.jpg", "composite": 0.9 - i * 0.05, "group": i}
             for i in range(5)]
    db, folder = make_project(specs)
    run_selection(db, target_count=5, maybe_margin=0)
    for name, star in {"p0.jpg": 0, "p1.jpg": 2, "p2.jpg": 3,
                       "p3.jpg": 4, "p4.jpg": 5}.items():
        db.conn.execute("UPDATE selections SET star=? WHERE image_id="
                        "(SELECT id FROM images WHERE filename=?)", (star, name))
    db.conn.commit()
    return db, folder


def _names(plan):
    return sorted(i["source"].name for i in plan if i["kind"] == "image")


class TestPlan:
    def test_default_copies_every_keeper(self, make_project, tmp_path):
        db, _ = _rated_project(make_project)
        assert len(_names(plan_delivery(db, tmp_path / "out"))) == 5

    @pytest.mark.parametrize("n, expected", [
        (1, ["p1.jpg", "p2.jpg", "p3.jpg", "p4.jpg"]),
        (3, ["p2.jpg", "p3.jpg", "p4.jpg"]),
        (4, ["p3.jpg", "p4.jpg"]),
        (5, ["p4.jpg"]),
    ])
    def test_threshold_is_inclusive(self, make_project, tmp_path, n, expected):
        db, _ = _rated_project(make_project)
        plan = plan_delivery(db, tmp_path / "out", min_stars=n)
        assert _names(plan) == expected

    @pytest.mark.parametrize("bad", [-1, 6])
    def test_out_of_range_is_refused(self, make_project, tmp_path, bad):
        db, _ = _rated_project(make_project)
        with pytest.raises(ValueError):
            plan_delivery(db, tmp_path / "out", min_stars=bad)

    def test_sidecars_follow_their_image(self, make_project, tmp_path):
        db, folder = _rated_project(make_project)
        for n in range(5):
            (folder / f"p{n}.xmp").write_text("<x/>")
        plan = plan_delivery(db, tmp_path / "out", min_stars=4)
        sidecars = sorted(i["source"].name for i in plan if i["kind"] == "sidecar")
        assert sidecars == ["p3.xmp", "p4.xmp"]

    def test_applies_to_maybe_frames(self, make_project, tmp_path):
        specs = [{"name": "a.jpg", "composite": 0.90, "group": 0},
                 {"name": "b.jpg", "composite": 0.88, "group": 1}]
        db, _ = make_project(specs)
        run_selection(db, target_count=1, maybe_margin=0.05)
        assert len(plan_delivery(db, tmp_path / "o1", include_maybes=True)) == 2
        plan = plan_delivery(db, tmp_path / "o2", include_maybes=True, min_stars=1)
        assert "b.jpg" not in _names(plan)


class TestDeliver:
    def test_manifest_lists_only_filtered_files(self, make_project, tmp_path):
        db, _ = _rated_project(make_project)
        dest = tmp_path / "out"
        result = deliver_picks(db, dest, min_stars=4)
        assert result["copied"] == 2
        assert sorted(p.name for p in dest.glob("*.jpg")) == ["p3.jpg", "p4.jpg"]
        manifest = json.loads((dest / MANIFEST_NAME).read_text())
        assert "p1.jpg" not in json.dumps(manifest)


class TestCli:
    def test_flag_filters_copies(self, make_project, tmp_path):
        _, folder = _rated_project(make_project)
        dest = tmp_path / "best"
        r = CliRunner().invoke(cli, ["copy-picks", str(folder), str(dest),
                                     "--min-stars", "4"])
        assert r.exit_code == 0, r.output
        assert sorted(p.name for p in dest.glob("*.jpg")) == ["p3.jpg", "p4.jpg"]

    def test_dry_run_counts_match(self, make_project, tmp_path):
        _, folder = _rated_project(make_project)
        r = CliRunner().invoke(cli, ["copy-picks", str(folder),
                                     str(tmp_path / "x"), "--min-stars", "3",
                                     "--no-xmp", "--dry-run"])
        assert r.exit_code == 0 and "3 files would be copied" in r.output

    def test_out_of_range_is_a_usage_error(self, make_project, tmp_path):
        _, folder = _rated_project(make_project)
        r = CliRunner().invoke(cli, ["copy-picks", str(folder),
                                     str(tmp_path / "x"), "--min-stars", "6"])
        assert r.exit_code == 2


class TestUiFilter:
    @pytest.fixture
    def client(self, make_project):
        from kehpt.ui.server import create_app
        _, folder = _rated_project(make_project)
        return create_app(folder).test_client()

    def test_api_filters_by_min_stars(self, client):
        names = lambda q: sorted(i["filename"] for i in
                                 client.get(f"/api/selections{q}").get_json())
        assert len(names("")) == 5
        assert names("?min_stars=4") == ["p3.jpg", "p4.jpg"]
        assert names("?min_stars=5") == ["p4.jpg"]

    def test_combines_with_other_filters(self, client):
        r = client.get("/api/selections?filter=rejected&min_stars=1")
        assert r.get_json() == []

    def test_bad_value_is_a_400(self, client):
        assert client.get("/api/selections?min_stars=lots").status_code == 400

    def test_page_has_the_control(self, client):
        html = client.get("/").get_data(as_text=True)
        assert 'id="star-filter"' in html and "setMinStars" in html
