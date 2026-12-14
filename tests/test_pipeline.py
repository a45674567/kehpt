"""
tests/test_pipeline.py — Test suite for the Kehpt pipeline.

Tests run against synthetic test data (generated JPEG images).
"""

import pytest
import tempfile
import numpy as np
from pathlib import Path
from PIL import Image, ImageDraw


def make_sharp_image(path: Path, size=(640, 480)):
    """Create a synthetic sharp image (high-frequency detail)."""
    img = Image.new("RGB", size, (128, 128, 128))
    draw = ImageDraw.Draw(img)
    for x in range(0, size[0], 10):
        draw.line([(x, 0), (x, size[1])], fill=(200, 200, 200), width=1)
    for y in range(0, size[1], 10):
        draw.line([(0, y), (size[0], y)], fill=(200, 200, 200), width=1)
    img.save(str(path), "JPEG", quality=95)
    return path


def make_blurry_image(path: Path, size=(640, 480)):
    """Create a synthetic blurry image (uniform, low frequency)."""
    img = Image.new("RGB", size)
    pixels = []
    for y in range(size[1]):
        for x in range(size[0]):
            v = int(128 + 20 * (x / size[0]))
            pixels.append((v, v, v))
    img.putdata(pixels)
    from PIL import ImageFilter
    img = img.filter(ImageFilter.GaussianBlur(radius=8))
    img.save(str(path), "JPEG", quality=95)
    return path


def make_dark_image(path: Path, size=(640, 480)):
    """Create an underexposed image."""
    img = Image.new("RGB", size, (15, 15, 15))
    img.save(str(path), "JPEG", quality=95)
    return path


@pytest.fixture
def test_dir():
    with tempfile.TemporaryDirectory() as tmpdir:
        d = Path(tmpdir)
        make_sharp_image(d / "sharp_001.jpg")
        make_sharp_image(d / "sharp_002.jpg")
        make_blurry_image(d / "blurry_001.jpg")
        make_dark_image(d / "dark_001.jpg")
        make_sharp_image(d / "sharp_portrait.jpg", size=(480, 640))
        yield d


@pytest.fixture
def db(test_dir):
    from kehpt.db import ProjectDB
    with ProjectDB(test_dir) as project:
        yield project


class TestSharpnessScoring:
    def test_sharp_image_scores_higher_than_blurry(self, test_dir):
        from kehpt.scoring import score_sharpness

        sharp_img = Image.open(test_dir / "sharp_001.jpg").convert("L")
        blurry_img = Image.open(test_dir / "blurry_001.jpg").convert("L")

        sharp_score, _ = score_sharpness(np.array(sharp_img))
        blurry_score, _ = score_sharpness(np.array(blurry_img))

        assert sharp_score > blurry_score, (
            f"Sharp score {sharp_score:.3f} should exceed blurry score {blurry_score:.3f}"
        )

    def test_sharpness_score_range(self, test_dir):
        from kehpt.scoring import score_sharpness

        for name in ["sharp_001.jpg", "blurry_001.jpg"]:
            img = Image.open(test_dir / name).convert("L")
            score, variance = score_sharpness(np.array(img))
            assert 0.0 <= score <= 1.0, f"Score out of range: {score}"
            assert variance >= 0, f"Variance negative: {variance}"


class TestExposureScoring:
    def test_dark_image_scores_lower_than_normal(self, test_dir):
        from kehpt.scoring import score_exposure

        normal_img = Image.open(test_dir / "sharp_001.jpg").convert("L")
        dark_img   = Image.open(test_dir / "dark_001.jpg").convert("L")

        normal_score, *_ = score_exposure(np.array(normal_img))
        dark_score, *_   = score_exposure(np.array(dark_img))

        assert normal_score > dark_score

    def test_dark_image_has_low_mean_luminance(self, test_dir):
        from kehpt.scoring import score_exposure

        dark_img = Image.open(test_dir / "dark_001.jpg").convert("L")
        _, mean_lum, _, _ = score_exposure(np.array(dark_img))
        assert mean_lum < 30, f"Dark image mean luminance too high: {mean_lum}"


class TestCompositeScoring:
    def test_composite_range(self, test_dir):
        from kehpt.scoring import score_image

        for img_file in test_dir.glob("*.jpg"):
            result = score_image(str(img_file))
            assert result is not None
            assert 0.0 <= result["composite"] <= 1.0
            assert 0.0 <= result["sharpness"] <= 1.0
            assert 0.0 <= result["exposure"] <= 1.0

    def test_sharp_image_composite_higher_than_blurry(self, test_dir):
        from kehpt.scoring import score_image

        sharp  = score_image(str(test_dir / "sharp_001.jpg"))
        blurry = score_image(str(test_dir / "blurry_001.jpg"))

        assert sharp["composite"] > blurry["composite"]

    def test_genre_weights_affect_score(self, test_dir):
        from kehpt.scoring import score_image

        sharp_general  = score_image(str(test_dir / "sharp_001.jpg"), genre="general")
        sharp_landscape = score_image(str(test_dir / "sharp_001.jpg"), genre="landscape")

        assert sharp_general["sharpness"] == pytest.approx(
            sharp_landscape["sharpness"], abs=0.001
        )


class TestFaceDetectionBackend:
    """Test the MediaPipe/OpenCV backend resolution logic."""

    def test_backend_resolves_to_valid_value(self, test_dir):
        from kehpt.scoring import _resolve_backend, reset_backend_cache
        reset_backend_cache()
        backend = _resolve_backend()
        assert backend in ("mediapipe", "opencv")

    def test_score_faces_returns_valid_schema(self, test_dir):
        from kehpt.scoring import score_faces
        import cv2

        img_pil = Image.open(test_dir / "sharp_001.jpg").convert("RGB")
        img_rgb = np.array(img_pil)
        img_grey = cv2.cvtColor(img_rgb, cv2.COLOR_RGB2GRAY)

        result = score_faces(img_grey, img_rgb)
        assert "face_count" in result
        assert "blink_flag" in result
        assert "expression" in result
        assert isinstance(result["face_count"], int)
        assert result["blink_flag"] in (0, 1)


class TestClustering:
    def test_cluster_returns_groups(self, test_dir, db):
        from kehpt.ingestion import ingest_directory
        from kehpt.clustering import run_clustering

        ingest_directory(test_dir, db, workers=1)
        n_groups = run_clustering(db)

        assert n_groups > 0
        assert n_groups <= db.image_count()

    def test_each_group_has_exactly_one_candidate(self, db, test_dir):
        from kehpt.ingestion import ingest_directory
        from kehpt.clustering import run_clustering

        ingest_directory(test_dir, db, workers=1)
        run_clustering(db)

        groups = db.get_groups()
        for gid, members in groups.items():
            candidates = [m for m in members if m["is_candidate"]]
            assert len(candidates) == 1, (
                f"Group {gid} has {len(candidates)} candidates, expected 1"
            )


class TestPipeline:
    def test_full_pipeline_runs_end_to_end(self, test_dir):
        from kehpt.pipeline import Pipeline, PipelineConfig

        config = PipelineConfig(
            directory=test_dir,
            genre="general",
            target_pct=50.0,
        )
        pipeline = Pipeline(config)
        result = pipeline.run()

        assert result.success, f"Pipeline failed: {result.summary()}"
        assert len(result.stages) == 4

        stats = pipeline.get_stats()
        assert stats["total_images"] > 0
        assert stats["kept"] > 0
        assert stats["kept"] + stats["rejected"] == stats["total_images"]

    def test_pipeline_is_idempotent(self, test_dir):
        from kehpt.pipeline import Pipeline, PipelineConfig

        config = PipelineConfig(directory=test_dir, target_pct=50.0)
        p = Pipeline(config)

        r1 = p.run()
        stats1 = p.get_stats()

        r2 = p.run()
        stats2 = p.get_stats()

        assert stats1["kept"] == stats2["kept"]
        assert stats1["rejected"] == stats2["rejected"]


class TestExport:
    def test_xmp_write_creates_files(self, test_dir):
        from kehpt.pipeline import Pipeline, PipelineConfig
        from kehpt.db import ProjectDB
        from kehpt.export import export_selections

        config = PipelineConfig(directory=test_dir, target_pct=50.0)
        Pipeline(config).run()

        with ProjectDB(test_dir) as db:
            result = export_selections(db)

        assert result["written"] > 0
        assert result["failed"] == 0

        xmp_files = list(test_dir.glob("*.xmp"))
        assert len(xmp_files) > 0

    def test_xmp_content_is_valid(self, test_dir):
        from kehpt.pipeline import Pipeline, PipelineConfig
        from kehpt.db import ProjectDB
        from kehpt.export import export_selections

        config = PipelineConfig(directory=test_dir, target_pct=50.0)
        Pipeline(config).run()

        with ProjectDB(test_dir) as db:
            export_selections(db)

        for xmp_file in test_dir.glob("*.xmp"):
            content = xmp_file.read_text(encoding="utf-8")
            assert 'xmlns:xmp=' in content
            assert 'xmp:Rating=' in content
            assert 'xmpDM:pick=' in content

    def test_csv_export(self, test_dir):
        from kehpt.pipeline import Pipeline, PipelineConfig
        from kehpt.db import ProjectDB
        from kehpt.export import export_summary_csv
        import csv

        config = PipelineConfig(directory=test_dir, target_pct=50.0)
        Pipeline(config).run()

        csv_path = test_dir / "test_export.csv"
        with ProjectDB(test_dir) as db:
            success = export_summary_csv(db, csv_path)

        assert success
        assert csv_path.exists()

        with csv_path.open(encoding="utf-8", newline="") as stream:
            rows = list(csv.DictReader(stream))
        assert len(rows) > 0
        assert "filename" in rows[0]
        assert "selected" in rows[0]
        assert "composite" in rows[0]


class TestDB:
    def test_upsert_is_idempotent(self, test_dir, db):
        data = {
            "path": str(test_dir / "test.jpg"),
            "filename": "test.jpg",
            "ext": ".jpg",
            "size_bytes": 12345,
        }
        id1 = db.upsert_image(data)
        id2 = db.upsert_image(data)
        assert id1 == id2

    def test_meta_roundtrip(self, test_dir, db):
        db.set_meta("genre", "wedding")
        assert db.get_meta("genre") == "wedding"

        db.set_meta("config", {"target": 20.0, "workers": 4})
        cfg = db.get_meta("config")
        assert cfg["target"] == 20.0

    def test_selection_stats(self, test_dir):
        from kehpt.pipeline import Pipeline, PipelineConfig
        from kehpt.db import ProjectDB

        config = PipelineConfig(directory=test_dir, target_pct=40.0)
        Pipeline(config).run()

        with ProjectDB(test_dir) as db:
            stats = db.selection_stats()
            assert stats["total"] == db.image_count()
        assert stats["kept"] + stats["rejected"] == stats["total"]


class TestModelManager:
    """Test the model download/cache manager (without network calls)."""

    def test_model_path_resolves(self):
        from kehpt.models import model_path
        p = model_path("face_landmarker")
        assert p.name == "face_landmarker.task"

    def test_model_status_returns_all_models(self):
        from kehpt.models import model_status
        status = model_status()
        assert "face_landmarker" in status
        assert "downloaded" in status["face_landmarker"]

    def test_is_downloaded_false_for_missing_model(self, tmp_path, monkeypatch):
        from kehpt import models
        monkeypatch.setattr(models, "MODEL_DIR", tmp_path / "nonexistent")
        assert models.is_downloaded("face_landmarker") is False


class TestOpenCVFallback:
    """The Haar cascade fallback must work, or switch itself off cleanly."""

    @pytest.fixture(autouse=True)
    def fresh_cascade_state(self, monkeypatch):
        import threading
        from kehpt import scoring
        monkeypatch.setattr(scoring, "_cv_thread_local", threading.local())
        monkeypatch.setattr(scoring, "_cv_warned", False)

    def test_installed_opencv_provides_cascades(self):
        from kehpt import scoring
        assert scoring._get_cv_cascades() is not None

    @pytest.mark.parametrize("failure", ["empty", "missing_class"])
    def test_unusable_cascades_warn_once(self, monkeypatch, caplog, failure):
        import cv2
        from kehpt import scoring

        class EmptyCascade:
            def __init__(self, path):
                pass

            def empty(self):
                return True

        if failure == "empty":
            monkeypatch.setattr(cv2, "CascadeClassifier", EmptyCascade, raising=False)
        else:
            monkeypatch.delattr(cv2, "CascadeClassifier", raising=False)

        grey = np.zeros((64, 64), dtype=np.uint8)
        for _ in range(3):
            result = scoring._score_faces_opencv(grey)

        assert result == {"face_count": 0, "blink_flag": 0,
                          "min_ear": None, "expression": 0.0}
        assert sum("Haar cascades" in r.getMessage() for r in caplog.records) == 1
