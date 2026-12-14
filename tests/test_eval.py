"""tests/test_eval.py — `kehpt eval` and its --min-stars rating filter."""

import json

import pytest
from click.testing import CliRunner

from kehpt.cli import cli
from kehpt.evaluate import evaluate
from kehpt.selection import run_selection


def _rated_project(make_project, ratings=None, unrated=()):
    """Five kept frames rated 0, 2, 3, 4 and 5 stars (defaults)."""
    ratings = ratings or {"p0.jpg": 0, "p1.jpg": 2, "p2.jpg": 3,
                          "p3.jpg": 4, "p4.jpg": 5}
    specs = [{"name": f"p{i}.jpg", "composite": 0.9 - i * 0.05, "group": i}
             for i in range(5)]
    db, folder = make_project(specs)
    run_selection(db, target_count=5, maybe_margin=0)
    for name, star in ratings.items():
        db.conn.execute("UPDATE selections SET star=? WHERE image_id="
                        "(SELECT id FROM images WHERE filename=?)", (star, name))
    for name in unrated:
        db.conn.execute("UPDATE selections SET star=NULL WHERE image_id="
                        "(SELECT id FROM images WHERE filename=?)", (name,))
    db.conn.commit()
    return db, folder


class TestEvaluate:
    def test_all_picks_counted_by_default(self, make_project):
        db, _ = _rated_project(make_project)
        result = evaluate(db, {f"p{i}" for i in range(5)})
        assert result["min_stars"] == 0
        assert result["kehpt_kept"] == 5
        assert result["precision"] == 1.0
        assert result["recall"] == 1.0

    @pytest.mark.parametrize("n, expected_kept", [(3, 3), (4, 2), (5, 1)])
    def test_threshold_is_inclusive(self, make_project, n, expected_kept):
        db, _ = _rated_project(make_project)
        result = evaluate(db, {f"p{i}" for i in range(5)}, min_stars=n)
        assert result["kehpt_kept"] == expected_kept
        assert result["min_stars"] == n

    def test_below_threshold_picks_become_misses(self, make_project):
        db, _ = _rated_project(make_project)
        result = evaluate(db, {f"p{i}" for i in range(5)}, min_stars=3)
        # p0 and p1 are truth stems Kehpt no longer counts as kept.
        assert result["recall"] == pytest.approx(0.6)
        assert result["false_positives"] == 0  # filtered stems aren't "extra"
        assert result["false_negatives"] == 2
        assert sorted(m["filename"] for m in result["missed"]) == ["p0.jpg", "p1.jpg"]

    def test_unrated_counts_as_zero(self, make_project):
        # p4 explicitly unrated (star NULL) counts as 0 stars, like copy-picks.
        db, _ = _rated_project(make_project, unrated={"p4.jpg"})
        result = evaluate(db, {f"p{i}" for i in range(5)}, min_stars=1)
        # p0 (rated 0) and p4 (unrated) drop out of Kehpt's counted picks.
        assert result["kehpt_kept"] == 3
        assert result["recall"] == pytest.approx(0.6)
        assert result["false_negatives"] == 2

    @pytest.mark.parametrize("bad", [-1, 6])
    def test_out_of_range_is_refused(self, make_project, bad):
        db, _ = _rated_project(make_project)
        with pytest.raises(ValueError):
            evaluate(db, {"p0"}, min_stars=bad)

    def test_no_selections_is_an_error(self, tmp_path):
        from kehpt.db import ProjectDB
        db = ProjectDB(tmp_path).connect()
        with pytest.raises(ValueError, match="No selections"):
            evaluate(db, {"p0"})
        db.close()


class TestEvalCommand:
    def _run(self, folder, *args):
        truth_file = folder / "truth.txt"
        truth_file.write_text("\n".join(f"p{i}.jpg" for i in range(5)))
        runner = CliRunner()
        return runner.invoke(cli, ["eval", str(folder), str(truth_file), *args])

    def test_min_stars_output(self, make_project):
        db, folder = _rated_project(make_project)
        result = self._run(folder, "--min-stars", "3")
        assert result.exit_code == 0, result.output
        assert "rated >= 3 stars" in result.output
        assert "Kehpt kept        : 3 of 5" in result.output

    def test_json_includes_filter(self, make_project):
        db, folder = _rated_project(make_project)
        result = self._run(folder, "--min-stars", "4", "--json")
        assert result.exit_code == 0, result.output
        payload = json.loads(result.output)
        assert payload["min_stars"] == 4
        assert payload["kehpt_kept"] == 2

    def test_default_shows_no_star_note(self, make_project):
        db, folder = _rated_project(make_project)
        result = self._run(folder)
        assert result.exit_code == 0, result.output
        assert "rated >=" not in result.output
        assert "Kehpt kept        : 5 of 5" in result.output

    def test_out_of_range_option_is_refused(self, make_project):
        db, folder = _rated_project(make_project)
        result = self._run(folder, "--min-stars", "6")
        assert result.exit_code == 2
