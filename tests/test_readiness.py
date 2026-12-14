import io
from pathlib import Path
from unittest.mock import Mock

import pytest
from click.testing import CliRunner
from PIL import Image

from kehpt import delivery, models
from kehpt.cli import cli
from kehpt.clustering import cluster_images
from kehpt.export import export_selections, write_sidecar
from kehpt.importer import import_media
from kehpt.ingestion import extract_preview, scan_directory
from kehpt.selection import run_selection
from kehpt.ui.server import create_app


@pytest.fixture
def project(make_project):
    db, root = make_project(
        [dict(name=f"pic-{i}.jpg", composite=0.9 - i / 10, group=i) for i in range(4)]
    )
    run_selection(db, target_count=1, maybe_margin=0)
    return db, root


def test_brush_is_atomic_and_persists(project):
    db, root = project
    client = create_app(root).test_client()
    result = client.post("/api/rate", json={"ids": [2, 3, 4], "star": 4})
    assert len(result.json["results"]) == 3
    assert len(db.get_corrections()) == 3
    assert (
        client.post("/api/rate", json={"ids": [1, 999], "star": 2}).status_code == 404
    )
    assert not db.get_selections([1])[0]["human_override"]
    run_selection(db, target_count=1)
    assert all(r["star"] == 4 for r in db.get_selections([2, 3, 4]))


@pytest.mark.parametrize("ids", [[], [1, 1], [True], ["1"], list(range(1, 252)), None])
def test_invalid_brush(project, ids):
    _, root = project
    client = create_app(root).test_client()
    assert client.post("/api/rate", json={"ids": ids, "star": 3}).status_code == 400


def test_selection_interruption_preserves_human_calls(project):
    db, root = project
    create_app(root).test_client().post("/api/rate/2", json={"star": 5})
    before = db.get_selections()

    def interrupt(*args):
        raise RuntimeError("crash")

    with pytest.raises(RuntimeError):
        run_selection(db, progress_callback=interrupt)
    assert db.get_selections() == before


def test_local_boundary_and_invalid_decision(project):
    db, root = project
    client = create_app(root).test_client()
    for headers in [
        {"Origin": "https://example.org"},
        {"Sec-Fetch-Site": "cross-site"},
        {"Host": "example.org"},
    ]:
        assert client.post("/api/export", headers=headers).status_code == 403
    assert client.post("/api/override/1", json={"selected": "false"}).status_code == 400
    assert client.get("/").headers["Cache-Control"] == "no-store"
    db.conn.execute("UPDATE images SET preview_path=path")
    db.conn.commit()
    assert client.get("/api/preview/1").status_code == 404


def test_handoff_uses_configured_app_only(project, monkeypatch):
    db, root = project
    launch = Mock()
    monkeypatch.setattr("kehpt.ui.server.subprocess.Popen", launch)
    assert (
        create_app(root).test_client().post("/api/open/1", json={}).status_code == 403
    )
    app = create_app(root, editor=root / "editor")
    client = app.test_client()
    assert client.post("/api/open/1", json={"editor": "other"}).status_code == 200
    launch.assert_called_once_with(
        [str(root / "editor"), str(root / "pic-0.jpg")], shell=False
    )


def test_copy_does_not_replace_existing_destination_or_part(tmp_path):
    src = tmp_path / "src"
    dst = tmp_path / "dst"
    part = tmp_path / "dst.part"
    src.write_bytes(b"new")
    dst.write_bytes(b"old")
    part.write_bytes(b"busy")
    with pytest.raises(FileExistsError):
        delivery._copy_verified(src, dst, delivery.sha256_file(src))
    assert dst.read_bytes() == b"old" and part.read_bytes() == b"busy"


def test_model_failure_keeps_valid_cache(tmp_path, monkeypatch):
    monkeypatch.setattr(models, "MODEL_DIR", tmp_path)
    path = models.model_path("face_landmarker")
    path.write_bytes(b"original")
    info = models.MODELS["face_landmarker"]
    monkeypatch.setitem(info, "sha256", delivery.sha256_file(path))
    monkeypatch.setattr(
        models.urllib.request, "urlopen", lambda *a, **k: io.BytesIO(b"bad")
    )
    assert models.download_model("face_landmarker", progress=False) is None
    assert models.is_downloaded("face_landmarker")
    assert not list(tmp_path.glob("*.part"))


def test_no_writes_dry_run_and_tiff(tmp_path):
    source = tmp_path / "card"
    source.mkdir()
    path = source / "A.TiFf"
    Image.new("RGB", (20, 10), "green").save(path)
    (source / ".hidden.TIF").write_bytes(b"x")
    assert scan_directory(source, False) == [path]
    result = CliRunner().invoke(cli, ["cull", str(source), "--dry-run"])
    assert result.exit_code == 0 and not list(source.glob(".kehpt*"))
    assert import_media(source, tmp_path / "dest")["copied"] == 1
    preview = extract_preview(path, tmp_path / "cache", 10)
    with Image.open(preview) as im:
        assert im.size == (10, 5) and im.format == "JPEG"


def test_xmp_protects_existing_part_and_foreign_output(project, tmp_path):
    db, root = project
    part = root / "pic-0.xmp.part"
    part.write_bytes(b"keep")
    write_sidecar(str(root / "pic-0.jpg"), 5, "green", "pick")
    assert part.read_bytes() == b"keep"
    out = root / "out"
    out.mkdir()
    foreign = out / "pic-0.xmp"
    foreign.write_bytes(b"develop settings")
    export_selections(db, output_dir=out)
    assert foreign.read_bytes() == b"develop settings"
    assert (out / "pic-0_1.xmp").exists()


def test_embedding_can_split_variations_and_group_similar_frames(monkeypatch):
    frames = [dict(id=i, capture_ts=10 + i, preview_path=str(i)) for i in range(3)]
    monkeypatch.setattr(
        "kehpt.clustering.compute_phash", lambda path: "00" if path != "2" else "ff"
    )
    monkeypatch.setattr(
        "kehpt.taste.extract_onnx_embedding",
        lambda path, model: [0, 1] if path == "1" else [1, 0],
    )
    groups = cluster_images(frames, phash_threshold=1, moment_model=Path("model"))
    assert [[x["image_id"] for x in group] for group in groups.values()] == [
        [0, 2],
        [1],
    ]


def test_develop_settings_with_kehpt_namespace_are_still_protected(project):
    db, root = project
    export_selections(db)
    path = root / "pic-0.xmp"
    modified = path.read_text().replace(
        "<rdf:Description ",
        '<rdf:Description xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" crs:Exposure2012="0.80" ',
    )
    path.write_text(modified)
    assert export_selections(db)["protected"] == 1
    assert path.read_text() == modified


def test_cull_refreshes_changed_images_and_missing_previews(tmp_path):
    from kehpt.db import ProjectDB
    from kehpt.pipeline import Pipeline, PipelineConfig

    photo = tmp_path / "IMG_0042.jpg"
    Image.new("RGB", (48, 32), "red").save(photo)
    pipeline = Pipeline(PipelineConfig(directory=tmp_path))
    assert pipeline.run().success
    with ProjectDB(tmp_path) as db:
        original = Path(db.get_images()[0]["preview_path"])
        original.unlink()
    assert pipeline.run().success and original.exists()
    Image.new("RGB", (64, 32), "blue").save(photo)
    assert pipeline.run().success
    with ProjectDB(tmp_path) as db:
        assert db.image_count() == 1
        assert db.get_images()[0]["preview_path"] != str(original)
        assert len(db.get_scores()) == 1


def test_unreadable_photo_is_not_reported_as_success(tmp_path):
    (tmp_path / "broken.jpg").write_bytes(b"bad")
    result = CliRunner().invoke(cli, ["cull", str(tmp_path)])
    assert result.exit_code != 0 and "broken.jpg" in result.output
    assert not list(tmp_path.glob("*.xmp"))


def test_readonly_sources_verify_without_changing_permissions(tmp_path):
    import stat

    src = tmp_path / "locked.jpg"
    dst = tmp_path / "copy.jpg"
    src.write_bytes(b"locked")
    src.chmod(stat.S_IREAD)
    try:
        delivery._copy_verified(src, dst, delivery.sha256_file(src))
        assert src.read_bytes() == dst.read_bytes()
        assert not (src.stat().st_mode & stat.S_IWUSR)
        assert not (dst.stat().st_mode & stat.S_IWUSR)
    finally:
        src.chmod(stat.S_IREAD | stat.S_IWRITE)
        if dst.exists():
            dst.chmod(stat.S_IREAD | stat.S_IWRITE)
