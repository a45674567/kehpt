"""tests/test_weights.py — per-project weight overrides and `kehpt insights --apply`."""

import json
import time
from pathlib import Path

import pytest
from click.testing import CliRunner
from PIL import Image, ImageDraw

from kehpt import weights as W
from kehpt.cli import cli
from kehpt.db import ProjectDB
from kehpt.scoring import GENRE_WEIGHTS, compute_composite

# Fixtures and helpers from the insights tests.
from tests.test_insights import keep, overrule_and_rescue, shoot  # noqa: F401


# ── pure helpers ──────────────────────────────────────────────────────────────

class TestValidate:
    def test_clean_values_pass_and_round(self):
        assert W.validate({"sharpness": 0.123456}) == {"sharpness": 0.1235}

    @pytest.mark.parametrize("bad", [
        {"colour": 0.5}, {"sharpness": "high"}, {"sharpness": True},
        {"sharpness": -0.1}, {"exposure": 1.5},
    ])
    def test_bad_values_are_refused(self, bad):
        with pytest.raises(W.WeightsError):
            W.validate(bad)

    def test_all_score_weights_zero_is_refused(self):
        with pytest.raises(W.WeightsError):
            W.validate({"sharpness": 0, "exposure": 0, "expression": 0})

    def test_blink_penalty_may_be_zero(self):
        assert W.validate({"blink_penalty": 0}) == {"blink_penalty": 0.0}


class TestFile:
    def test_no_file_means_no_overrides(self, tmp_path):
        assert W.load_overrides(tmp_path) == ({}, None)

    def test_round_trip(self, tmp_path):
        at = W.save_overrides(tmp_path, {"sharpness": 0.3, "blink_penalty": 0.2},
                              genre="wedding")
        data, applied = W.load_overrides(tmp_path, "wedding")
        assert data == {"sharpness": 0.3, "blink_penalty": 0.2}
        assert applied == at
        assert json.loads((tmp_path / W.OVERRIDE_FILE).read_text())[
            "based_on_genre"] == "wedding"

    @pytest.mark.parametrize("text", ["{not json", "[1, 2]", '{"sharpness": 9}',
                                      '{"applied_at": "yesterday"}'])
    def test_broken_files_raise(self, tmp_path, text):
        (tmp_path / W.OVERRIDE_FILE).write_text(text)
        with pytest.raises(W.WeightsError):
            W.load_overrides(tmp_path)

    def test_clear(self, tmp_path):
        assert W.clear_overrides(tmp_path) is False
        W.save_overrides(tmp_path, {"sharpness": 0.3})
        assert W.clear_overrides(tmp_path) is True
        assert not (tmp_path / W.OVERRIDE_FILE).exists()

    def test_effective_weights_fill_in_the_genre(self):
        w = W.effective_weights("wedding", {"sharpness": 0.1})
        assert w["sharpness"] == 0.1
        assert w["exposure"] == GENRE_WEIGHTS["wedding"]["exposure"]

    def test_signature_is_stable_and_empty_for_none(self):
        assert W.signature({}) == ""
        assert W.signature({"b": 1, "a": 2}) == W.signature({"a": 2, "b": 1})


class TestComposite:
    def test_weights_beat_the_genre(self):
        args = dict(sharpness=0.9, exposure=0.3, blink_flag=0, expression=0.0)
        default = compute_composite(**args, genre="general")
        custom = compute_composite(
            **args, genre="general",
            weights={"sharpness": 0.0, "exposure": 1.0, "expression": 0.0,
                     "blink_penalty": 0.25})
        assert custom == 0.3 and custom != default

    def test_no_weights_is_unchanged(self):
        args = dict(sharpness=0.7, exposure=0.6, blink_flag=1, expression=0.2)
        assert (compute_composite(**args, genre="portrait")
                == compute_composite(**args, genre="portrait", weights=None))


class TestRecompute:
    def test_recalculates_from_stored_scores(self, make_project):
        db, _ = make_project([
            {"name": "a.jpg", "composite": 0.5, "group": 0,
             "sharpness": 0.9, "exposure": 0.3},
            {"name": "b.jpg", "composite": 0.5, "group": 1,
             "sharpness": 0.3, "exposure": 0.9, "blink": True},
        ])
        changed = W.recompute_composites(
            db, "general", {"sharpness": 0.0, "exposure": 1.0, "expression": 0.0})
        assert changed == 2
        got = {r["filename"]: r["composite"] for r in db.conn.execute(
            "SELECT i.filename, s.composite FROM images i "
            "JOIN scores s ON s.image_id = i.id")}
        assert got["a.jpg"] == 0.3
        assert got["b.jpg"] == round(0.9 - 0.25, 4)       # blink penalty applies
        assert W.recompute_composites(
            db, "general", {"sharpness": 0.0, "exposure": 1.0, "expression": 0.0}) == 0


# ── pipeline ──────────────────────────────────────────────────────────────────

def _photo(path, bars):
    """A grey JPEG with `bars` lines: more lines means a sharper-scoring frame."""
    img = Image.new("RGB", (640, 480), (128, 128, 128))
    d = ImageDraw.Draw(img)
    for x in range(0, 640, 640 // bars):
        d.line([(x, 0), (x, 480)], fill=(230, 230, 230), width=1)
    img.save(str(path), "JPEG", quality=95)


@pytest.fixture
def folder(tmp_path):
    for n, bars in enumerate((4, 16, 64)):
        _photo(tmp_path / f"s{n}.jpg", bars)
    return tmp_path


def _cull(folder):
    from kehpt.pipeline import Pipeline, PipelineConfig
    return Pipeline(PipelineConfig(directory=folder, genre="general",
                                   target_count=1, maybe_margin=0)).run()


def _composites(folder):
    db = ProjectDB(folder)
    with db.connect():
        return {r["filename"]: r["composite"] for r in db.get_selections()}


class TestPipeline:
    def test_overrides_rescore_without_reopening_images(self, folder):
        assert _cull(folder).success
        before = _composites(folder)

        W.save_overrides(folder, {"sharpness": 0.0, "exposure": 1.0,
                                  "expression": 0.0})
        assert _cull(folder).success
        after = _composites(folder)
        assert after != before
        db = ProjectDB(folder)
        with db.connect():
            assert db.get_meta("weights_signature") != ""

        W.clear_overrides(folder)
        assert _cull(folder).success
        assert _composites(folder) == before

    def test_human_calls_survive_a_reweight(self, folder):
        from kehpt.ui.server import create_app
        _cull(folder)
        db = ProjectDB(folder)
        with db.connect():
            loser = next(r["id"] for r in db.get_selections() if not r["selected"])
        client = create_app(folder).test_client()
        client.post(f"/api/override/{loser}", json={"selected": True})

        W.save_overrides(folder, {"sharpness": 0.1, "exposure": 0.9})
        assert _cull(folder).success
        with db.connect():
            row = next(r for r in db.get_selections() if r["id"] == loser)
            assert (row["selected"], row["human_override"]) == (1, 1)

    def test_a_broken_file_fails_the_score_stage_with_a_reason(self, folder):
        (folder / W.OVERRIDE_FILE).write_text('{"sharpness": 5}')
        result = _cull(folder)
        assert not result.success
        assert any("between 0 and 1" in s.error for s in result.stages if s.error)


# ── insights --apply / --reset ────────────────────────────────────────────────

def run(folder, *args):
    return CliRunner().invoke(cli, ["insights", str(folder), *args])


def rescue_five(client, ids):
    for n in ("p06.jpg", "p07.jpg", "p08.jpg", "p09.jpg", "p10.jpg"):
        keep(client, ids, n)


def snapshot(folder):
    db = ProjectDB(folder)
    with db.connect():
        return ([tuple(r) for r in db.conn.execute("SELECT * FROM selections")],
                [tuple(r) for r in db.get_corrections()])


class TestApply:
    def test_plain_run_only_offers_the_change(self, shoot):
        client, folder, ids = shoot
        rescue_five(client, ids)
        r = run(folder)
        assert r.exit_code == 0 and "--apply" in r.output
        assert not (folder / W.OVERRIDE_FILE).exists()

    def test_apply_moves_one_step_and_writes_the_file(self, shoot):
        client, folder, ids = shoot
        rescue_five(client, ids)
        r = run(folder, "--apply")
        assert r.exit_code == 0, r.output
        assert "sharpness" in r.output and "0.35 -> 0.30" in r.output
        data, applied = W.load_overrides(folder)
        assert data["sharpness"] == 0.3 and applied is not None
        assert data["exposure"] == GENRE_WEIGHTS["general"]["exposure"]

    def test_apply_never_touches_your_calls(self, shoot):
        client, folder, ids = shoot
        rescue_five(client, ids)
        before = snapshot(folder)
        run(folder, "--apply")
        assert snapshot(folder) == before

    def test_report_and_advice_use_the_weights_in_force(self, shoot):
        client, folder, ids = shoot
        rescue_five(client, ids)
        run(folder, "--apply")
        r = run(folder)
        assert "custom overrides" in r.output
        assert "now 0.30 for general" in r.output

    def test_cannot_stack_changes_without_new_calls(self, shoot):
        client, folder, ids = shoot
        rescue_five(client, ids)
        run(folder, "--apply")
        r = run(folder, "--apply")
        assert r.exit_code == 1 and "Not applying again yet" in r.output
        assert W.load_overrides(folder)[0]["sharpness"] == 0.3

    def test_can_apply_again_after_enough_new_calls(self, shoot):
        client, folder, ids = shoot
        rescue_five(client, ids)
        run(folder, "--apply")
        path = folder / W.OVERRIDE_FILE
        data = json.loads(path.read_text())
        data["applied_at"] = 1.0              # as if applied long ago
        path.write_text(json.dumps(data))
        r = run(folder, "--apply")
        assert r.exit_code == 0, r.output
        assert W.load_overrides(folder)[0]["sharpness"] == 0.25

    def test_nothing_to_apply_without_a_pattern(self, shoot):
        _, folder, _ = shoot
        r = run(folder, "--apply")
        assert r.exit_code == 0 and "Nothing to apply" in r.output
        assert not (folder / W.OVERRIDE_FILE).exists()

    def test_json_has_the_proposed_changes(self, shoot):
        client, folder, ids = shoot
        rescue_five(client, ids)
        data = json.loads(run(folder, "--json").output)
        # p06 and p07 (2 of the 5 rescued) are blinks, so the penalty moves too.
        assert data["adjustments"] == [
            {"weight": "sharpness", "direction": "lower",
             "current": 0.35, "proposed": 0.3},
            {"weight": "blink_penalty", "direction": "lower",
             "current": 0.25, "proposed": 0.2}]
        assert data["has_overrides"] is False and data["weights"]["sharpness"] == 0.35

    def test_a_broken_file_stops_insights(self, shoot):
        _, folder, _ = shoot
        (folder / W.OVERRIDE_FILE).write_text("{oops")
        r = run(folder)
        assert r.exit_code == 1


class TestReset:
    def test_reset_removes_the_file(self, shoot):
        client, folder, ids = shoot
        rescue_five(client, ids)
        run(folder, "--apply")
        r = run(folder, "--reset")
        assert r.exit_code == 0 and "removed" in r.output
        assert not (folder / W.OVERRIDE_FILE).exists()

    def test_reset_with_nothing_to_remove(self, shoot):
        _, folder, _ = shoot
        assert "no weight overrides" in run(folder, "--reset").output

    def test_apply_and_reset_together_is_a_usage_error(self, shoot):
        _, folder, _ = shoot
        assert run(folder, "--apply", "--reset").exit_code == 2


def test_status_mentions_custom_weights(shoot):
    client, folder, ids = shoot
    W.save_overrides(folder, {"sharpness": 0.3})
    r = CliRunner().invoke(cli, ["status", str(folder)])
    assert r.exit_code == 0, r.output
    assert "Weights  : custom" in r.output


# ── genre change ──────────────────────────────────────────────────────────────

def _cull_genre(folder, genre):
    from kehpt.pipeline import Pipeline, PipelineConfig
    return Pipeline(PipelineConfig(directory=folder, genre=genre,
                                   target_count=1, maybe_margin=0)).run()


def _expected(folder, genre):
    db = ProjectDB(folder)
    with db.connect():
        return {r["filename"]: compute_composite(
                    r["sharpness"], r["exposure"], r["blink_flag"] or 0,
                    r["expression"] or 0.0, genre=genre)
                for r in db.conn.execute(
                    "SELECT i.filename, s.* FROM images i "
                    "JOIN scores s ON s.image_id = i.id")}


class TestGenreChange:
    def test_a_new_genre_rescores_scored_frames(self, folder):
        assert _cull_genre(folder, "general").success
        assert _composites(folder) == _expected(folder, "general")

        assert _cull_genre(folder, "landscape").success
        got = _composites(folder)
        assert got == _expected(folder, "landscape")
        assert got != _expected(folder, "general")

    def test_going_back_restores_the_original_scores(self, folder):
        _cull_genre(folder, "general")
        first = _composites(folder)
        _cull_genre(folder, "landscape")
        _cull_genre(folder, "general")
        assert _composites(folder) == first

    def test_same_genre_does_not_recompute(self, folder, monkeypatch):
        _cull_genre(folder, "wedding")
        calls = []
        monkeypatch.setattr(W, "recompute_composites",
                            lambda *a, **k: calls.append(1) or 0)
        _cull_genre(folder, "wedding")
        assert calls == []

    def test_projects_from_before_scoring_genre_existed(self, folder):
        _cull_genre(folder, "general")
        db = ProjectDB(folder)
        with db.connect():                      # as left by an older version
            db.conn.execute("DELETE FROM project_meta WHERE key IN "
                            "('scoring_genre', 'weights_signature')")
            db.conn.commit()
        _cull_genre(folder, "landscape")
        assert _composites(folder) == _expected(folder, "landscape")

    def test_overrides_still_win_over_the_new_genre(self, folder):
        _cull_genre(folder, "general")
        W.save_overrides(folder, {"sharpness": 0.0, "exposure": 1.0,
                                  "expression": 0.0}, genre="general")
        _cull_genre(folder, "landscape")
        db = ProjectDB(folder)
        with db.connect():
            rows = db.conn.execute(
                "SELECT exposure, composite FROM scores").fetchall()
        assert all(abs(r["composite"] - r["exposure"]) < 1e-3 for r in rows)

    def test_human_calls_survive_a_genre_change(self, folder):
        from kehpt.ui.server import create_app
        _cull_genre(folder, "general")
        db = ProjectDB(folder)
        with db.connect():
            loser = next(r["id"] for r in db.get_selections() if not r["selected"])
        create_app(folder).test_client().post(
            f"/api/override/{loser}", json={"selected": True})
        _cull_genre(folder, "portrait")
        with db.connect():
            row = next(r for r in db.get_selections() if r["id"] == loser)
            assert (row["selected"], row["human_override"]) == (1, 1)
