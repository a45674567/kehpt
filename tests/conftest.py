"""
Shared test setup.

* Forces the OpenCV face backend so the suite never tries to download the
  MediaPipe model (keeps CI offline-safe and deterministic).
* Provides `make_project`, which builds a ready-to-select project database
  from a compact spec, without needing real photos or the scoring pipeline.
"""

import os

os.environ.setdefault("FIXXER_FACE_BACKEND", "opencv")

import pytest

from fixxer.db import ProjectDB


@pytest.fixture
def make_project(tmp_path):
    """Return a factory: make_project(specs) -> (ProjectDB, dir).

    Each spec is a dict with: name, composite, group (int) and optionally
    blink, sharpness, exposure, camera, lens, iso, focal_mm, content (bytes).
    Real files are written so delivery tests have something to copy.
    """
    created = []

    def _make(specs):
        db = ProjectDB(tmp_path).connect()
        created.append(db)
        for n, spec in enumerate(specs):
            path = tmp_path / spec["name"]
            path.write_bytes(spec.get("content", f"image-{n}".encode() * 50))
            image_id = db.upsert_image({
                "path": str(path),
                "filename": spec["name"],
                "ext": path.suffix.lower(),
                "size_bytes": path.stat().st_size,
                "capture_ts": 1_700_000_000.0 + n,
                "camera": spec.get("camera"),
                "lens": spec.get("lens"),
                "iso": spec.get("iso"),
                "focal_mm": spec.get("focal_mm"),
            })
            db.upsert_score(image_id, {
                "sharpness": spec.get("sharpness", 0.8),
                "lap_variance": 100.0,
                "exposure": spec.get("exposure", 0.8),
                "mean_luminance": 128.0,
                "highlight_clip": 0.0,
                "shadow_clip": 0.0,
                "face_count": spec.get("faces", 1),
                "blink_flag": 1 if spec.get("blink") else 0,
                "min_ear": None,
                "expression": 0.0,
                "composite": spec["composite"],
            })
            db.upsert_group_membership(
                group_id=spec["group"], image_id=image_id,
                phash="", is_candidate=False,
            )
        return db, tmp_path

    yield _make
    for db in created:
        db.close()
