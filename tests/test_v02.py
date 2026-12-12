"""
tests/test_v02.py — Tests for the v0.2 additions.

Covers: fail-soft face detection, backend override, human overrides
surviving a re-cull, burst group ids in the review API, `fixxer eval`,
SHA-256 verified delivery, EXIF stats and the config file.
"""

import json

import numpy as np
import pytest
from click.testing import CliRunner
from PIL import Image

from fixxer.cli import cli
from fixxer.selection import run_selection


# ── Scoring robustness ────────────────────────────────────────────────────────

class TestScoringRobustness:
    def test_face_detector_failure_does_not_drop_image(self, tmp_path, monkeypatch):
        from fixxer import scoring

        img = tmp_path / "a.jpg"
        Image.fromarray(
            (np.random.RandomState(0).rand(120, 160, 3) * 255).astype("uint8")
        ).save(img)

        def boom(*a, **k):
            raise RuntimeError("detector exploded")

        monkeypatch.setattr(scoring, "score_faces", boom)
        result = scoring.score_image(str(img))

        assert result is not None
        assert result["face_count"] == 0
        assert result["blink_flag"] == 0
        assert 0.0 <= result["composite"] <= 1.0

    def test_backend_env_override(self, monkeypatch):
        from fixxer import scoring

        monkeypatch.setenv("FIXXER_FACE_BACKEND", "opencv")
        scoring.reset_backend_cache()
        assert scoring._resolve_backend() == "opencv"

    def test_invalid_backend_env_is_ignored(self, monkeypatch):
        from fixxer import scoring

        monkeypatch.setenv("FIXXER_FACE_BACKEND", "nonsense")
        monkeypatch.setattr(
            "fixxer.models.is_downloaded", lambda name: False)
        monkeypatch.setattr(
            "fixxer.models.ensure_model", lambda name, auto_download=True: None)
        scoring.reset_backend_cache()
        assert scoring._resolve_backend() == "opencv"
        scoring.reset_backend_cache()


# ── Human overrides survive re-selection ──────────────────────────────────────

def _specs():
    # Group 0 is a burst of three; the rest are singles.
    return [
        {"name": "a1.jpg", "composite": 0.90, "group": 0},
        {"name": "a2.jpg", "composite": 0.80, "group": 0},
        {"name": "a3.jpg", "composite": 0.70, "group": 0},
        {"name": "b.jpg",  "composite": 0.85, "group": 1},
        {"name": "c.jpg",  "composite": 0.60, "group": 2},
        {"name": "d.jpg",  "composite": 0.40, "group": 3},
    ]


def _selected(db):
    return {r["filename"]: bool(r["selected"]) for r in db.get_selections()}


def _override(db, filename, selected):
    row = next(r for r in db.get_selections() if r["filename"] == filename)
    db.upsert_selection(row["id"], {
        "selected": 1 if selected else 0,
        "star": 4 if selected else 0,
        "colour_label": "green" if selected else "",
        "pick_flag": "pick" if selected else "reject",
        "reason": "x [human-override]",
        "ai_confidence": 0.9,
        "human_override": 1,
    })


class TestOverridesSurviveReselection:
    def test_override_kept_after_rerun(self, make_project):
        db, _ = make_project(_specs())
        run_selection(db, target_count=2)
        before = _selected(db)
        assert before["d.jpg"] is False

        _override(db, "d.jpg", True)
        run_selection(db, target_count=2)

        after = _selected(db)
        assert after["d.jpg"] is True
        row = next(r for r in db.get_selections() if r["filename"] == "d.jpg")
        assert row["human_override"] == 1

    def test_rejected_override_stays_rejected(self, make_project):
        db, _ = make_project(_specs())
        run_selection(db, target_count=2)
        assert _selected(db)["a1.jpg"] is True

        _override(db, "a1.jpg", False)
        run_selection(db, target_count=2)

        after = _selected(db)
        assert after["a1.jpg"] is False
        # The AI must not elect the same burst's next-best frame in its place
        # unless it genuinely ranks into the target — a2 is eligible, so it may.
        assert sum(after.values()) == 2

    def test_overrides_count_toward_target(self, make_project):
        db, _ = make_project(_specs())
        run_selection(db, target_count=3)
        _override(db, "d.jpg", True)
        result = run_selection(db, target_count=3)

        assert result["kept"] == 3
        assert _selected(db)["d.jpg"] is True

    def test_burst_with_human_keep_gets_no_extra_ai_pick(self, make_project):
        db, _ = make_project(_specs())
        run_selection(db, target_count=3)
        _override(db, "a3.jpg", True)  # human prefers the weakest frame
        run_selection(db, target_count=3)

        after = _selected(db)
        assert after["a3.jpg"] is True
        assert after["a1.jpg"] is False and after["a2.jpg"] is False

    def test_without_overrides_behaviour_unchanged(self, make_project):
        db, _ = make_project(_specs())
        run_selection(db, target_count=3)
        first = _selected(db)
        run_selection(db, target_count=3)
        assert _selected(db) == first
        assert first["a1.jpg"] and first["b.jpg"] and first["c.jpg"]


# ── Review API ────────────────────────────────────────────────────────────────

class TestReviewApi:
    def test_selections_include_group_id(self, make_project):
        from fixxer.ui.server import create_app

        db, directory = make_project(_specs())
        run_selection(db, target_count=3)
        client = create_app(directory).test_client()

        data = client.get("/api/selections").get_json()
        by_name = {r["filename"]: r for r in data}
        assert by_name["a1.jpg"]["group_id"] == by_name["a2.jpg"]["group_id"]
        assert by_name["a1.jpg"]["group_id"] != by_name["b.jpg"]["group_id"]

    def test_override_reason_not_duplicated(self, make_project):
        from fixxer.ui.server import create_app

        db, directory = make_project(_specs())
        run_selection(db, target_count=3)
        client = create_app(directory).test_client()
        image_id = next(r["id"] for r in db.get_selections()
                        if r["filename"] == "d.jpg")

        for decision in (True, False, True):
            r = client.post(f"/api/override/{image_id}", json={"selected": decision})
            assert r.status_code == 200

        reason = next(r["reason"] for r in client.get("/api/selections").get_json()
                      if r["filename"] == "d.jpg")
        assert reason.count("[human-override]") == 1


# ── fixxer eval ───────────────────────────────────────────────────────────────

class TestEvaluate:
    def _project(self, make_project):
        db, directory = make_project(_specs())
        run_selection(db, target_count=3)  # keeps a1, b, c
        return db, directory

    def test_truth_from_folder_matches_by_stem(self, make_project, tmp_path):
        from fixxer.evaluate import load_truth

        folder = tmp_path / "delivered"
        folder.mkdir()
        (folder / "A1.JPG").write_bytes(b"x")
        (folder / "b.tif").write_bytes(b"x")
        (folder / ".DS_Store").write_bytes(b"x")
        (folder / "notes.txt").write_bytes(b"x")

        assert load_truth(folder) == {"a1", "b"}

    def test_truth_from_csv_with_keep_column(self, tmp_path):
        from fixxer.evaluate import load_truth

        f = tmp_path / "t.csv"
        f.write_text("filename,keep\na1.jpg,yes\nb.jpg,no\nc.jpg,1\n")
        assert load_truth(f) == {"a1", "c"}

    def test_truth_csv_without_filename_column_errors(self, tmp_path):
        from fixxer.evaluate import load_truth

        f = tmp_path / "t.csv"
        f.write_text("foo,bar\n1,2\n")
        with pytest.raises(ValueError):
            load_truth(f)

    def test_truth_from_text_file_skips_comments(self, tmp_path):
        from fixxer.evaluate import load_truth

        f = tmp_path / "t.txt"
        f.write_text("# my picks\nA1.jpg\n\nb.jpg\n")
        assert load_truth(f) == {"a1", "b"}

    def test_metrics(self, make_project):
        from fixxer.evaluate import evaluate

        db, _ = self._project(make_project)
        # Photographer kept a1, c (both also kept by Fixxer) and d (missed).
        result = evaluate(db, {"a1", "c", "d"})

        assert result["fixxer_kept"] == 3
        assert result["true_positives"] == 2
        assert result["false_negatives"] == 1
        assert result["false_positives"] == 1  # b
        assert result["precision"] == pytest.approx(2 / 3, abs=1e-3)
        assert result["recall"] == pytest.approx(2 / 3, abs=1e-3)
        assert result["missed"][0]["filename"] == "d.jpg"

    def test_burst_aware_recall_forgives_swapped_frame(self, make_project):
        from fixxer.evaluate import evaluate

        db, _ = self._project(make_project)
        # Photographer picked a2 from the burst; Fixxer kept a1 from the
        # same burst. Strict recall misses it, burst-aware recall does not.
        result = evaluate(db, {"a2"})

        assert result["recall"] == 0.0
        assert result["group_recall"] == 1.0

    def test_unmatched_truth_reported(self, make_project):
        from fixxer.evaluate import evaluate

        db, _ = self._project(make_project)
        result = evaluate(db, {"a1", "does_not_exist"})

        assert result["truth_unmatched"] == 1
        assert "does_not_exist" in result["unmatched_examples"]

    def test_cli_eval_json(self, make_project, tmp_path):
        db, directory = self._project(make_project)
        truth = tmp_path / "truth.txt"
        truth.write_text("a1.jpg\nc.jpg\n")

        result = CliRunner().invoke(
            cli, ["eval", str(directory), str(truth), "--json"])
        assert result.exit_code == 0, result.output
        data = json.loads(result.output)
        assert data["true_positives"] == 2


# ── Verified delivery ─────────────────────────────────────────────────────────

class TestDelivery:
    def _kept_project(self, make_project):
        db, directory = make_project(_specs())
        run_selection(db, target_count=3)
        return db, directory

    def test_copies_are_identical_and_manifest_written(self, make_project, tmp_path):
        from fixxer.delivery import deliver_picks, sha256_file, MANIFEST_NAME

        db, directory = self._kept_project(make_project)
        dest = tmp_path / "out"
        result = deliver_picks(db, dest)

        assert result["copied"] == 3
        for name in ("a1.jpg", "b.jpg", "c.jpg"):
            assert sha256_file(dest / name) == sha256_file(directory / name)
        assert not (dest / "d.jpg").exists()
        assert not list(dest.glob("*.part"))

        manifest = json.loads((dest / MANIFEST_NAME).read_text())
        assert manifest["algorithm"] == "sha256"
        assert len(manifest["entries"]) == 3
        assert all(e["status"] == "copied" for e in manifest["entries"])

    def test_originals_untouched(self, make_project, tmp_path):
        from fixxer.delivery import deliver_picks, sha256_file

        db, directory = self._kept_project(make_project)
        before = {p.name: sha256_file(p) for p in directory.glob("*.jpg")}
        deliver_picks(db, tmp_path / "out")
        after = {p.name: sha256_file(p) for p in directory.glob("*.jpg")}
        assert before == after

    def test_dry_run_copies_nothing(self, make_project, tmp_path):
        from fixxer.delivery import deliver_picks

        db, _ = self._kept_project(make_project)
        dest = tmp_path / "out"
        result = deliver_picks(db, dest, dry_run=True)

        assert result["planned"] == 3
        assert not dest.exists()

    def test_rerun_is_idempotent(self, make_project, tmp_path):
        from fixxer.delivery import deliver_picks

        db, _ = self._kept_project(make_project)
        dest = tmp_path / "out"
        deliver_picks(db, dest)
        second = deliver_picks(db, dest)

        assert second["copied"] == 0
        assert second["already_present"] == 3

    def test_never_overwrites_different_file(self, make_project, tmp_path):
        from fixxer.delivery import deliver_picks

        db, _ = self._kept_project(make_project)
        dest = tmp_path / "out"
        dest.mkdir()
        (dest / "a1.jpg").write_bytes(b"someone else's file")

        deliver_picks(db, dest)

        assert (dest / "a1.jpg").read_bytes() == b"someone else's file"
        assert (dest / "a1_1.jpg").exists()

    def test_tiers_use_star_rating(self, make_project, tmp_path):
        from fixxer.delivery import deliver_picks, tier_for_star

        assert [tier_for_star(s) for s in (5, 4, 3, 2, 0, None)] == \
            ["A", "A", "B", "C", "C", "C"]

        db, _ = self._kept_project(make_project)
        dest = tmp_path / "out"
        deliver_picks(db, dest, tiers=True)

        copied = [p for p in dest.rglob("*.jpg")]
        assert len(copied) == 3
        assert all(p.parent.name.startswith("Tier_") for p in copied)

    def test_sidecar_copied_alongside(self, make_project, tmp_path):
        from fixxer.delivery import deliver_picks

        db, directory = self._kept_project(make_project)
        (directory / "a1.xmp").write_text("<xmp/>")
        dest = tmp_path / "out"
        deliver_picks(db, dest)

        assert (dest / "a1.xmp").read_text() == "<xmp/>"

    def test_hash_mismatch_aborts_and_leaves_no_partial(self, make_project, tmp_path,
                                                        monkeypatch):
        from fixxer import delivery

        db, _ = self._kept_project(make_project)
        dest = tmp_path / "out"

        real_copy = delivery.shutil.copy2

        def corrupting_copy(src, dst, *a, **k):
            real_copy(src, dst, *a, **k)
            with open(dst, "ab") as fh:
                fh.write(b"corruption")

        monkeypatch.setattr(delivery.shutil, "copy2", corrupting_copy)

        with pytest.raises(delivery.IntegrityError):
            delivery.deliver_picks(db, dest)

        assert not list(dest.glob("*.jpg"))
        assert not list(dest.glob("*.part"))
        manifest = json.loads((dest / delivery.MANIFEST_NAME).read_text())
        assert manifest["aborted"] is True
        assert manifest["entries"][-1]["status"] == "hash-mismatch"

    def test_cli_copy_picks_dry_run(self, make_project, tmp_path):
        db, directory = self._kept_project(make_project)
        dest = tmp_path / "out"
        result = CliRunner().invoke(
            cli, ["copy-picks", str(directory), str(dest), "--dry-run"])

        assert result.exit_code == 0, result.output
        assert "DRY RUN" in result.output
        assert not dest.exists()


# ── EXIF stats ────────────────────────────────────────────────────────────────

class TestStats:
    def test_breakdowns_and_keep_rates(self, make_project):
        from fixxer.stats import exif_stats

        specs = [
            {"name": "1.jpg", "composite": 0.9, "group": 0, "camera": "Canon R7",
             "lens": "RF 70-200", "iso": 800, "focal_mm": 135.0},
            {"name": "2.jpg", "composite": 0.8, "group": 1, "camera": "Canon R7",
             "lens": "RF 70-200", "iso": 3200, "focal_mm": 200.0},
            {"name": "3.jpg", "composite": 0.2, "group": 2, "camera": "Canon R7",
             "lens": "RF 24-70", "iso": 100, "focal_mm": 35.0},
            {"name": "4.jpg", "composite": 0.1, "group": 3},
        ]
        db, _ = make_project(specs)
        run_selection(db, target_count=2)

        s = exif_stats(db)
        assert s["total"] == 4 and s["kept"] == 2
        assert s["cameras"]["Canon R7"]["count"] == 3
        assert s["lenses"]["RF 70-200"]["keep_rate"] == 1.0
        assert s["lenses"]["RF 24-70"]["keep_rate"] == 0.0
        assert s["focal_lengths"]["tele (135-299mm)"]["count"] == 2
        assert s["iso"]["ISO 1601-6400"]["count"] == 1
        assert s["no_exif"] == 1

    def test_cli_stats_runs(self, make_project):
        db, directory = make_project([
            {"name": "1.jpg", "composite": 0.9, "group": 0, "camera": "Canon R7"}])
        run_selection(db, target_count=1)
        result = CliRunner().invoke(cli, ["stats", str(directory)])
        assert result.exit_code == 0, result.output
        assert "Canon R7" in result.output


# ── Config ────────────────────────────────────────────────────────────────────

class TestConfig:
    @pytest.fixture(autouse=True)
    def _clean_env(self, monkeypatch, tmp_path):
        for key in ("GENRE", "TARGET", "COUNT", "WORKERS", "SCORE_WORKERS",
                    "PHASH_THRESHOLD", "TIMESTAMP_WINDOW"):
            monkeypatch.delenv(f"FIXXER_{key}", raising=False)
        monkeypatch.setenv("FIXXER_CONFIG", str(tmp_path / "config.json"))

    def test_no_file_gives_no_defaults(self):
        from fixxer.config import load_config
        assert load_config() == {}

    def test_file_values_loaded_and_typed(self, tmp_path):
        from fixxer.config import load_config

        (tmp_path / "config.json").write_text(
            json.dumps({"genre": "wedding", "target": 20, "workers": "8"}))
        cfg = load_config()
        assert cfg == {"genre": "wedding", "target": 20.0, "workers": 8}

    def test_env_overrides_file(self, tmp_path, monkeypatch):
        from fixxer.config import load_config

        (tmp_path / "config.json").write_text(json.dumps({"genre": "wedding"}))
        monkeypatch.setenv("FIXXER_GENRE", "sport")
        assert load_config()["genre"] == "sport"

    def test_bad_values_and_unknown_keys_ignored(self, tmp_path):
        from fixxer.config import load_config

        (tmp_path / "config.json").write_text(json.dumps(
            {"genre": "astrophotography", "target": "lots", "bogus": 1,
             "workers": 4}))
        assert load_config() == {"workers": 4}

    def test_corrupt_file_ignored(self, tmp_path):
        from fixxer.config import load_config

        (tmp_path / "config.json").write_text("{not json")
        assert load_config() == {}

    def test_cull_uses_config_default_but_flag_wins(self, tmp_path, monkeypatch):
        (tmp_path / "config.json").write_text(
            json.dumps({"genre": "portrait", "target": 30}))
        shoot = tmp_path / "shoot"
        shoot.mkdir()

        captured = {}

        class FakePipeline:
            def __init__(self, config, on_progress=None):
                captured["genre"] = config.genre
                captured["target"] = config.target_pct

            def run(self, stages=None):
                raise SystemExit(0)

        monkeypatch.setattr("fixxer.pipeline.Pipeline", FakePipeline)

        runner = CliRunner()
        runner.invoke(cli, ["cull", str(shoot)])
        assert captured == {"genre": "portrait", "target": 30.0}

        runner.invoke(cli, ["cull", str(shoot), "--genre", "sport"])
        assert captured["genre"] == "sport"
        assert captured["target"] == 30.0

    def test_config_command_runs(self):
        result = CliRunner().invoke(cli, ["config"])
        assert result.exit_code == 0, result.output
        assert "Config file" in result.output
