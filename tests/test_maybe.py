"""
tests/test_maybe.py — the Maybe tier.

A group's best frame that narrowly misses the cut is not rejected outright:
it gets a yellow label and no pick/reject flag so it can be reviewed. A Maybe
is never "kept".
"""

from click.testing import CliRunner

from fixxer.cli import cli
from fixxer.selection import (
    MAYBE_LABEL, MAYBE_REASON, is_maybe, run_selection,
)

LADDER = [0.95, 0.90, 0.85, 0.80, 0.78, 0.77, 0.60, 0.50]


def _ladder_specs(**overrides):
    specs = [{"name": f"f{i}.jpg", "composite": c, "group": i}
             for i, c in enumerate(LADDER)]
    for name, extra in overrides.items():
        for spec in specs:
            if spec["name"] == name:
                spec.update(extra)
    return specs


def _by_name(db):
    return {r["filename"]: r for r in db.get_selections()}


class TestSelection:
    def test_borderline_group_bests_become_maybes(self, make_project):
        db, _ = make_project(_ladder_specs())
        result = run_selection(db, target_count=4)
        rows = _by_name(db)

        assert result["kept"] == 4
        assert result["maybe"] == 2
        assert {n for n, r in rows.items() if is_maybe(r)} == {"f4.jpg", "f5.jpg"}

    def test_maybe_is_not_kept_and_carries_a_yellow_unflagged_label(
            self, make_project):
        db, _ = make_project(_ladder_specs())
        run_selection(db, target_count=4)
        row = _by_name(db)["f4.jpg"]

        assert row["selected"] == 0
        assert row["colour_label"] == MAYBE_LABEL == "yellow"
        assert (row["pick_flag"] or "") == ""
        assert row["star"] == 0
        assert row["reason"] == MAYBE_REASON
        assert not row["human_override"]

    def test_frames_below_the_margin_are_plain_rejects(self, make_project):
        db, _ = make_project(_ladder_specs())
        run_selection(db, target_count=4)
        rows = _by_name(db)
        for name in ("f6.jpg", "f7.jpg"):
            assert not is_maybe(rows[name])
            assert rows[name]["pick_flag"] == "reject"

    def test_rejected_count_still_includes_maybes(self, make_project):
        db, _ = make_project(_ladder_specs())
        result = run_selection(db, target_count=4)
        assert result["kept"] + result["rejected"] == len(LADDER)
        assert result["rejected"] == 4          # 2 maybes + 2 plain rejects

    def test_margin_zero_turns_the_tier_off(self, make_project):
        db, _ = make_project(_ladder_specs())
        result = run_selection(db, target_count=4, maybe_margin=0)
        assert result["maybe"] == 0
        assert not any(is_maybe(r) for r in db.get_selections())

    def test_wider_margin_admits_more_frames_up_to_the_cap(self, make_project):
        db, _ = make_project(_ladder_specs())
        result = run_selection(db, target_count=4, maybe_margin=0.5)
        assert result["maybe"] == 2             # cap: half the keep target

    def test_cap_limits_maybes_to_half_the_keep_target(self, make_project):
        comps = [0.90, 0.85, 0.84, 0.83, 0.82, 0.81]
        specs = [{"name": f"c{i}.jpg", "composite": c, "group": i}
                 for i, c in enumerate(comps)]
        db, _ = make_project(specs)
        result = run_selection(db, target_count=2)
        assert result["maybe"] == 1             # 4 frames qualify, cap is 1
        assert is_maybe(_by_name(db)["c2.jpg"])  # the closest to the cut wins

    def test_blink_or_soft_frames_are_never_maybes(self, make_project):
        specs = _ladder_specs(**{"f4.jpg": {"blink": True},
                                 "f5.jpg": {"sharpness": 0.1}})
        db, _ = make_project(specs)
        result = run_selection(db, target_count=4)
        assert result["maybe"] == 0

    def test_underexposed_frame_is_never_a_maybe(self, make_project):
        db, _ = make_project(_ladder_specs(**{"f4.jpg": {"exposure": 0.1}}))
        run_selection(db, target_count=4)
        rows = _by_name(db)
        assert not is_maybe(rows["f4.jpg"])
        assert is_maybe(rows["f5.jpg"])

    def test_only_the_best_frame_of_a_burst_can_be_a_maybe(self, make_project):
        specs = [
            {"name": "k0.jpg", "composite": 0.95, "group": 0},
            {"name": "k1.jpg", "composite": 0.90, "group": 1},
            # one burst, both frames borderline: only the better one qualifies
            {"name": "b0.jpg", "composite": 0.86, "group": 2},
            {"name": "b1.jpg", "composite": 0.85, "group": 2},
        ]
        db, _ = make_project(specs)
        run_selection(db, target_count=2)
        rows = _by_name(db)
        assert is_maybe(rows["b0.jpg"])
        assert not is_maybe(rows["b1.jpg"])
        assert "duplicate" in rows["b1.jpg"]["reason"]

    def test_rerun_gives_the_same_maybes(self, make_project):
        db, _ = make_project(_ladder_specs())
        run_selection(db, target_count=4)
        first = {n for n, r in _by_name(db).items() if is_maybe(r)}
        run_selection(db, target_count=4)
        second = {n for n, r in _by_name(db).items() if is_maybe(r)}
        assert first == second == {"f4.jpg", "f5.jpg"}

    def test_empty_project_reports_zero_maybes(self, make_project):
        db, _ = make_project([])
        assert run_selection(db, target_count=3)["maybe"] == 0


class TestIsMaybe:
    def test_kept_frames_are_not_maybes(self, make_project):
        db, _ = make_project(_ladder_specs())
        run_selection(db, target_count=4)
        assert not is_maybe(_by_name(db)["f0.jpg"])

    def test_a_human_decision_on_a_yellow_frame_is_not_a_maybe(self):
        row = {"selected": 0, "colour_label": "yellow", "pick_flag": "reject",
               "human_override": 1}
        assert not is_maybe(row)

    def test_garbage_rows_are_not_maybes(self):
        assert not is_maybe(None)
        assert not is_maybe({})


class TestHumanDecisions:
    def test_a_human_keep_removes_the_maybe_and_survives_a_recull(
            self, make_project):
        from fixxer.ui.server import create_app

        db, folder = make_project(_ladder_specs())
        run_selection(db, target_count=4)
        image_id = _by_name(db)["f4.jpg"]["id"]

        client = create_app(folder).test_client()
        assert client.post(f"/api/override/{image_id}",
                           json={"selected": True}).status_code == 200
        assert not is_maybe(_by_name(db)["f4.jpg"])

        run_selection(db, target_count=4)
        row = _by_name(db)["f4.jpg"]
        assert row["selected"] == 1 and row["human_override"]
        assert not is_maybe(row)


class TestStats:
    def test_selection_stats_count_maybes(self, make_project):
        db, _ = make_project(_ladder_specs())
        run_selection(db, target_count=4)
        stats = db.selection_stats()
        assert stats["maybe"] == 2
        assert stats["kept"] == 4
        assert stats["rejected"] == 4           # includes the maybes

    def test_a_decided_frame_stops_counting_as_a_maybe(self, make_project):
        from fixxer.ui.server import create_app

        db, folder = make_project(_ladder_specs())
        run_selection(db, target_count=4)
        image_id = _by_name(db)["f5.jpg"]["id"]
        create_app(folder).test_client().post(
            f"/api/override/{image_id}", json={"selected": False})
        assert db.selection_stats()["maybe"] == 1


class TestExportOfMaybes:
    def test_xmp_gets_yellow_label_and_no_pick_flag(self, make_project):
        from fixxer.export import export_selections

        db, folder = make_project(_ladder_specs())
        run_selection(db, target_count=4)
        export_selections(db)
        xmp = (folder / "f4.xmp").read_text(encoding="utf-8")
        assert 'xmp:Label="Yellow"' in xmp
        assert 'xmpDM:pick="0"' in xmp
        assert 'xmp:Rating="0"' in xmp

    def test_csv_says_maybe(self, make_project, tmp_path):
        import csv
        from fixxer.export import export_summary_csv

        db, _ = make_project(_ladder_specs())
        run_selection(db, target_count=4)
        out = tmp_path / "sel.csv"
        assert export_summary_csv(db, out)
        with open(out, newline="", encoding="utf-8") as f:
            decisions = {r["filename"]: r["selected"] for r in csv.DictReader(f)}
        assert decisions["f0.jpg"] == "KEEP"
        assert decisions["f4.jpg"] == "MAYBE"
        assert decisions["f7.jpg"] == "REJECT"


class TestReviewApi:
    def _client(self, make_project):
        from fixxer.ui.server import create_app

        db, folder = make_project(_ladder_specs())
        run_selection(db, target_count=4)
        return db, create_app(folder).test_client()

    def test_selections_flag_maybes(self, make_project):
        _, client = self._client(make_project)
        rows = {r["filename"]: r for r in client.get("/api/selections").get_json()}
        assert rows["f4.jpg"]["maybe"] is True
        assert rows["f0.jpg"]["maybe"] is False
        assert rows["f7.jpg"]["maybe"] is False

    def test_maybe_filter(self, make_project):
        _, client = self._client(make_project)
        data = client.get("/api/selections?filter=maybe").get_json()
        assert sorted(r["filename"] for r in data) == ["f4.jpg", "f5.jpg"]

    def test_rejected_filter_excludes_maybes(self, make_project):
        _, client = self._client(make_project)
        data = client.get("/api/selections?filter=rejected").get_json()
        assert sorted(r["filename"] for r in data) == ["f6.jpg", "f7.jpg"]

    def test_project_counts_split_maybe_from_rejected(self, make_project):
        _, client = self._client(make_project)
        proj = client.get("/api/project").get_json()
        assert (proj["kept"], proj["maybe"], proj["rejected"]) == (4, 2, 2)

    def test_ui_has_a_maybe_filter_button(self, make_project):
        _, client = self._client(make_project)
        html = client.get("/").get_data(as_text=True)
        assert "setFilter('maybe')" in html


class TestCli:
    def test_status_shows_maybe_line(self, make_project):
        db, folder = make_project(_ladder_specs())
        run_selection(db, target_count=4)
        out = CliRunner().invoke(cli, ["status", str(folder)])
        assert out.exit_code == 0, out.output
        assert "Maybe" in out.output
        assert "Rejected     : 2" in out.output

    def test_status_hides_maybe_line_when_there_are_none(self, make_project):
        db, folder = make_project(_ladder_specs())
        run_selection(db, target_count=4, maybe_margin=0)
        out = CliRunner().invoke(cli, ["status", str(folder)])
        assert "Maybe" not in out.output

    def test_cull_help_documents_the_margin(self):
        out = CliRunner().invoke(cli, ["cull", "--help"])
        assert "--maybe-margin" in out.output
