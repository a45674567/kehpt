"""tests/test_taste.py — Phase 2 learned taste model from review calls."""

import json
import sys
import types
from pathlib import Path

import numpy as np
import pytest
from click.testing import CliRunner
from PIL import Image, ImageDraw

from kehpt import taste as T
from kehpt.cli import cli
from kehpt.config import load_config
from kehpt.db import ProjectDB
from kehpt.pipeline import Pipeline, PipelineConfig
from kehpt.selection import run_selection
from kehpt.ui.server import create_app


def _make_photo(path: Path, warm: bool = True, center_sharp: bool = True,
                size=(240, 160)):
    """Create a JPEG whose warmth and center-vs-edge detail vary predictably."""
    bg = (190, 130, 80) if warm else (80, 130, 190)
    img = Image.new("RGB", size, bg)
    d = ImageDraw.Draw(img)
    w, h = size
    if center_sharp:
        for x in range(w // 3, 2 * w // 3, 4):
            d.line([(x, h // 3), (x, 2 * h // 3)], fill=(245, 245, 245), width=1)
    else:
        for x in range(0, w, 6):
            if x < w // 4 or x > 3 * w // 4:
                d.line([(x, 0), (x, h)], fill=(235, 235, 235), width=1)
    img.save(str(path), "JPEG", quality=92)


@pytest.fixture
def isolated_taste_env(tmp_path, monkeypatch):
    """Point KEHPT_TASTE_MODEL at a temp path so ~/.kehpt is never touched."""
    model_file = tmp_path / "global_taste_model.json"
    monkeypatch.setenv("KEHPT_TASTE_MODEL", str(model_file))
    return model_file


@pytest.fixture
def reviewed_shoot(tmp_path, isolated_taste_env):
    """A 10-photo culled shoot where the user prefers warm, center-sharp frames."""
    shoot_dir = tmp_path / "shoot1"
    shoot_dir.mkdir()
    for i in range(10):
        warm = i % 2 == 0
        _make_photo(shoot_dir / f"img_{i:02d}.jpg", warm=warm, center_sharp=warm)

    res = Pipeline(PipelineConfig(
        directory=shoot_dir, genre="general", target_count=5, maybe_margin=0,
    )).run()
    assert res.success

    client = create_app(shoot_dir).test_client()
    db = ProjectDB(shoot_dir)
    with db.connect():
        rows = {r["filename"]: r for r in db.get_selections()}

    # Override every frame so warm+center-sharp (even) are kept and cool (odd) rejected.
    for name, row in rows.items():
        idx = int(name.split("_")[1].split(".")[0])
        want = idx % 2 == 0
        resp = client.post(f"/api/override/{row['id']}", json={"selected": want})
        assert resp.status_code == 200

    return shoot_dir, client, isolated_taste_env


# ── Feature extraction & ONNX embedding ──────────────────────────────────────

class TestFeatures:
    def test_extract_features_has_fixed_length_and_visual_signals(self, tmp_path):
        warm_p = tmp_path / "warm.jpg"
        cool_p = tmp_path / "cool.jpg"
        _make_photo(warm_p, warm=True, center_sharp=True, size=(240, 160))
        _make_photo(cool_p, warm=False, center_sharp=False, size=(160, 240))

        base = {"sharpness": 0.8, "exposure": 0.7, "expression": 0.2,
                "blink_flag": 0, "face_count": 1, "iso": 400, "focal_mm": 85}
        f_warm = T.extract_features({**base, "preview_path": str(warm_p)})
        f_cool = T.extract_features({**base, "preview_path": str(cool_p)})

        assert len(f_warm) == len(T.CORE_FEATURE_NAMES)
        assert len(f_cool) == len(T.CORE_FEATURE_NAMES)
        idx_warmth = T.CORE_FEATURE_NAMES.index("warmth")
        idx_center = T.CORE_FEATURE_NAMES.index("center_sharpness_ratio")
        idx_aspect = T.CORE_FEATURE_NAMES.index("aspect_landscape")
        assert f_warm[idx_warmth] > f_cool[idx_warmth]
        assert f_warm[idx_center] > f_cool[idx_center]
        assert f_warm[idx_aspect] == 1.0 and f_cool[idx_aspect] == 0.0

    def test_missing_preview_uses_neutral_defaults(self):
        feats = T.extract_features({"sharpness": 0.9, "exposure": 0.6})
        assert len(feats) == len(T.CORE_FEATURE_NAMES)
        assert all(isinstance(v, float) and np.isfinite(v) for v in feats)

    def test_onnx_embedding_integration(self, tmp_path, monkeypatch):
        img_p = tmp_path / "sample.jpg"
        _make_photo(img_p, warm=True)
        onnx_file = tmp_path / "embedder.onnx"
        onnx_file.write_bytes(b"fake-onnx")

        class _FakeInput:
            name = "pixel_values"
            shape = [1, 3, 32, 32]

        class _FakeSession:
            def __init__(self, path, providers=None):
                self.path = path

            def get_inputs(self):
                return [_FakeInput()]

            def run(self, _out, feeds):
                arr = feeds["pixel_values"]
                assert arr.shape == (1, 3, 32, 32)
                return [np.array([[3.0, 4.0, 0.0]], dtype=np.float32)]

        fake_ort = types.SimpleNamespace(InferenceSession=_FakeSession)
        monkeypatch.setitem(sys.modules, "onnxruntime", fake_ort)
        T._onnx_sessions.clear()

        vec = T.extract_onnx_embedding(str(img_p), onnx_path=onnx_file)
        assert vec == pytest.approx([0.6, 0.8, 0.0], abs=1e-5)

        feats = T.extract_features({"sharpness": 0.5, "exposure": 0.5,
                                    "preview_path": str(img_p)},
                                   onnx_path=onnx_file)
        assert len(feats) == len(T.CORE_FEATURE_NAMES) + 3
        assert feats[-3:] == pytest.approx([0.6, 0.8, 0.0], abs=1e-5)


# ── Review UI embedding capture ──────────────────────────────────────────────

class TestCorrectionsCapture:
    def test_override_and_rate_populate_embedding_json(self, make_project):
        db, folder = make_project([
            {"name": f"f{i}.jpg", "composite": 0.9 - i * 0.1, "group": i}
            for i in range(6)
        ])
        run_selection(db, target_count=3, maybe_margin=0)
        rows = {r["filename"]: r for r in db.get_selections()}
        client = create_app(folder).test_client()

        client.post(f"/api/override/{rows['f4.jpg']['id']}", json={"selected": True})
        client.post(f"/api/rate/{rows['f5.jpg']['id']}", json={"star": 5})
        # Rating an already-kept frame must NOT insert a correction row (insights rule).
        client.post(f"/api/rate/{rows['f0.jpg']['id']}", json={"star": 5})

        with ProjectDB(folder).connect() as check_db:
            corrs = check_db.get_corrections()
            assert len(corrs) == 2
            for c in corrs:
                vec = json.loads(c["embedding_json"])
                assert isinstance(vec, list)
                assert len(vec) == len(T.CORE_FEATURE_NAMES)

        sel_resp = client.get("/api/selections").get_json()
        assert "taste_score" in sel_resp[0]


# ── Training, validation, and solver backends ────────────────────────────────

class TestTraining:
    def test_trains_with_sklearn_and_scipy_fallback(self, reviewed_shoot, monkeypatch):
        shoot_dir, _, _ = reviewed_shoot
        db = ProjectDB(shoot_dir)
        with db.connect():
            samples, meta = T.collect_training_samples(db, project_dir=shoot_dir)

        assert meta["human_samples"] == 10
        has_sklearn = T._try_sklearn() is not None
        model_default = T.train_model(samples, human_count=meta["human_samples"])
        assert model_default["backend"] == ("sklearn" if has_sklearn else "scipy")
        assert model_default["stats"]["train_accuracy"] >= 0.9

        monkeypatch.setattr(T, "_try_sklearn", lambda: None)
        model_sp = T.train_model(samples, human_count=meta["human_samples"])
        assert model_sp["backend"] == "scipy"
        assert model_sp["stats"]["train_accuracy"] >= 0.9

        signals = T.explain_model(model_default, top_n=5)
        assert signals
        assert any(s["feature"] in ("warmth", "center_sharpness_ratio") for s in signals)

    def test_too_few_calls_raises_taste_error(self, make_project):
        db, folder = make_project([
            {"name": f"p{i}.jpg", "composite": 0.9 - i * 0.1, "group": i}
            for i in range(6)
        ])
        run_selection(db, target_count=3, maybe_margin=0)
        client = create_app(folder).test_client()
        rows = {r["filename"]: r for r in db.get_selections()}
        client.post(f"/api/override/{rows['p5.jpg']['id']}", json={"selected": True})

        with ProjectDB(folder).connect() as d:
            samples, meta = T.collect_training_samples(d, project_dir=folder)
        with pytest.raises(T.TasteError, match="Need at least"):
            T.train_model(samples, human_count=meta["human_samples"])

    def test_single_class_human_calls_pair_with_baseline(self, make_project):
        db, folder = make_project([
            {"name": f"p{i}.jpg", "composite": 0.95 - i * 0.04, "group": i,
             "sharpness": 0.9 if i < 6 else 0.3}
            for i in range(16)
        ])
        run_selection(db, target_count=6, maybe_margin=0)
        client = create_app(folder).test_client()
        rows = {r["filename"]: r for r in db.get_selections()}
        # User only rescues 6 of the 10 rejected frames (all label=1), leaving 4 untouched rejects.
        for i in range(6, 12):
            client.post(f"/api/override/{rows[f'p{i}.jpg']['id']}", json={"selected": True})

        with ProjectDB(folder).connect() as d:
            samples, meta = T.collect_training_samples(d, project_dir=folder)
        assert meta["human_samples"] == 6
        assert meta["baseline_samples"] == 4
        model = T.train_model(samples, human_count=meta["human_samples"],
                              baseline_count=meta["baseline_samples"])
        assert model["stats"]["positives"] == 6 and model["stats"]["negatives"] == 4

    def test_cumulative_training_across_shoots(self, reviewed_shoot, tmp_path):
        shoot1, _, model_file = reviewed_shoot
        T.train_from_directories([shoot1])
        first = T.load_model(model_file)

        shoot2 = tmp_path / "shoot2"
        shoot2.mkdir()
        for i in range(6):
            warm = i % 2 == 0
            _make_photo(shoot2 / f"b_{i:02d}.jpg", warm=warm, center_sharp=warm)
        assert Pipeline(PipelineConfig(directory=shoot2, target_count=3, maybe_margin=0)).run().success
        c2 = create_app(shoot2).test_client()
        with ProjectDB(shoot2).connect() as db2:
            rows2 = {r["filename"]: r for r in db2.get_selections()}
        for name, row in rows2.items():
            idx = int(name.split("_")[1].split(".")[0])
            c2.post(f"/api/override/{row['id']}", json={"selected": idx % 2 == 0})

        model2, _ = T.train_from_directories([shoot2])
        assert model2["stats"]["shoots"] == 2
        assert model2["stats"]["samples"] == first["stats"]["samples"] + 6

    @pytest.mark.parametrize("bad", [
        "not json", "[1, 2]", '{"version": 99}',
        '{"version": 1, "feature_names": ["a"], "scaler_mean": [0], "scaler_scale": [0], "coef": [1], "intercept": 0}',
        '{"version": 1, "feature_names": ["a"], "scaler_mean": [0, 1], "scaler_scale": [1], "coef": [1], "intercept": 0}',
    ])
    def test_invalid_model_files_raise(self, tmp_path, bad):
        p = tmp_path / "bad.json"
        p.write_text(bad)
        with pytest.raises(T.TasteError):
            T.load_model(p)


# ── Pipeline integration & re-scoring ────────────────────────────────────────

class TestPipelineTaste:
    def test_cull_with_taste_scores_and_restores_on_disable(self, reviewed_shoot, tmp_path):
        shoot1, _, model_file = reviewed_shoot
        T.train_from_directories([shoot1])

        # Fresh shoot where warm+center-sharp frames compete with cool+edge-sharp frames.
        shoot2 = tmp_path / "new_shoot"
        shoot2.mkdir()
        for i in range(6):
            warm = i < 3
            _make_photo(shoot2 / f"n_{i:02d}.jpg", warm=warm, center_sharp=warm)

        base_res = Pipeline(PipelineConfig(
            directory=shoot2, target_count=3, maybe_margin=0,
        )).run()
        assert base_res.success
        with ProjectDB(shoot2).connect() as db:
            before = {r["filename"]: (r["composite"], r["taste_score"])
                      for r in db.get_selections()}
        assert all(ts is None for _, ts in before.values())

        # Re-cull with global taste model enabled.
        taste_res = Pipeline(PipelineConfig(
            directory=shoot2, target_count=3, maybe_margin=0,
            use_taste=True, taste_weight=0.5,
        )).run()
        assert taste_res.success
        with ProjectDB(shoot2).connect() as db:
            after = {r["filename"]: (r["composite"], r["taste_score"])
                     for r in db.get_selections()}
            assert db.get_meta("taste_signature")
        assert all(ts is not None for _, ts in after.values())
        assert after["n_00.jpg"][1] > after["n_05.jpg"][1]

        # Re-cull with --no-taste restores exact base composites and clears taste_score.
        reset_res = Pipeline(PipelineConfig(
            directory=shoot2, target_count=3, maybe_margin=0, use_taste=False,
        )).run()
        assert reset_res.success
        with ProjectDB(shoot2).connect() as db:
            restored = {r["filename"]: (r["composite"], r["taste_score"])
                        for r in db.get_selections()}
            assert db.get_meta("taste_signature") == ""
        assert restored == before

    def test_broken_project_taste_file_fails_score_stage(self, tmp_path):
        shoot = tmp_path / "broken"
        shoot.mkdir()
        _make_photo(shoot / "a.jpg", warm=True)
        (shoot / T.PROJECT_TASTE_FILE).write_text('{"version": 999}')
        res = Pipeline(PipelineConfig(directory=shoot, target_count=1)).run()
        assert not res.success
        assert any("Unsupported taste model version" in s.error
                   for s in res.stages if s.error)

    def test_taste_weight_supported_in_config(self, monkeypatch, tmp_path):
        cfg = tmp_path / "cfg.json"
        cfg.write_text('{"taste_weight": 0.4}')
        monkeypatch.setenv("KEHPT_CONFIG", str(cfg))
        assert load_config()["taste_weight"] == 0.4


# ── CLI commands ─────────────────────────────────────────────────────────────

class TestCliTaste:
    def test_cli_train_status_apply_predict_cull_and_reset(self, reviewed_shoot, tmp_path):
        shoot1, _, model_file = reviewed_shoot
        runner = CliRunner()

        r_train = runner.invoke(cli, ["taste", "train", str(shoot1), "--json"])
        assert r_train.exit_code == 0, r_train.output
        data = json.loads(r_train.output)
        assert data["path"] == str(model_file)
        assert data["stats"]["positives"] == 5 and data["stats"]["negatives"] == 5

        r_status = runner.invoke(cli, ["taste", "status"])
        assert r_status.exit_code == 0, r_status.output
        assert "Learned preferences" in r_status.output

        shoot2 = tmp_path / "shoot2"
        shoot2.mkdir()
        for i in range(4):
            _make_photo(shoot2 / f"c_{i}.jpg", warm=(i < 2), center_sharp=(i < 2))
        assert runner.invoke(cli, ["cull", str(shoot2), "--no-export"]).exit_code == 0

        r_pred = runner.invoke(cli, ["taste", "predict", str(shoot2), "--json"])
        assert r_pred.exit_code == 0, r_pred.output
        assert json.loads(r_pred.output)["total"] == 4

        r_apply = runner.invoke(cli, ["taste", "apply", str(shoot2), "--weight", "0.4"])
        assert r_apply.exit_code == 0, r_apply.output
        assert (shoot2 / T.PROJECT_TASTE_FILE).exists()

        r_cull = runner.invoke(cli, ["cull", str(shoot2), "--no-export"])
        assert r_cull.exit_code == 0, r_cull.output
        assert "Taste     : .kehpt_taste.json" in r_cull.output

        r_proj_status = runner.invoke(cli, ["status", str(shoot2)])
        assert r_proj_status.exit_code == 0, r_proj_status.output
        assert "Taste    : active" in r_proj_status.output

        r_reset = runner.invoke(cli, ["taste", "reset", str(shoot2)])
        assert r_reset.exit_code == 0, r_reset.output
        assert not (shoot2 / T.PROJECT_TASTE_FILE).exists()

        r_reset_g = runner.invoke(cli, ["taste", "reset", "--global"])
        assert r_reset_g.exit_code == 0, r_reset_g.output
        assert not model_file.exists()

    def test_cull_with_missing_global_taste_fails_clearly(self, tmp_path, isolated_taste_env):
        shoot = tmp_path / "empty_taste"
        shoot.mkdir()
        _make_photo(shoot / "a.jpg", warm=True)
        r = CliRunner().invoke(cli, ["cull", str(shoot), "--taste", "--no-export"])
        assert r.exit_code == 1

    def test_genre_change_with_active_taste_preserves_taste_and_overrides(
        self, reviewed_shoot, tmp_path
    ):
        shoot1, _, _ = reviewed_shoot
        T.train_from_directories([shoot1])

        shoot2 = tmp_path / "genre_taste"
        shoot2.mkdir()
        for i in range(4):
            _make_photo(shoot2 / f"g_{i}.jpg", warm=(i < 2), center_sharp=(i < 2))

        assert Pipeline(PipelineConfig(
            directory=shoot2, genre="general", target_count=2,
            maybe_margin=0, use_taste=True, taste_weight=0.4,
        )).run().success

        with ProjectDB(shoot2).connect() as db:
            first_row = next(r for r in db.get_selections() if not r["selected"])
            first_id = first_row["id"]
            before_taste = {r["filename"]: r["taste_score"] for r in db.get_selections()}
        create_app(shoot2).test_client().post(
            f"/api/override/{first_id}", json={"selected": True}
        )

        assert Pipeline(PipelineConfig(
            directory=shoot2, genre="landscape", target_count=2,
            maybe_margin=0, use_taste=True, taste_weight=0.4,
        )).run().success

        with ProjectDB(shoot2).connect() as db:
            after_taste = {r["filename"]: r["taste_score"] for r in db.get_selections()}
            overridden = next(r for r in db.get_selections() if r["id"] == first_id)
        assert after_taste == before_taste
        assert (overridden["selected"], overridden["human_override"]) == (1, 1)
