import io
import json
from pathlib import Path

import numpy as np
import pytest
from click.testing import CliRunner
from PIL import Image

from kehpt.cli import cli
from kehpt.delivery import sha256_file
from kehpt.develop import export_images, read_style, render
from kehpt.selection import run_selection


@pytest.fixture
def shoot(make_project):
    pixels = np.tile(np.arange(256, dtype="uint8"), (128, 1))
    im = Image.fromarray(pixels).convert("RGB")
    buf = io.BytesIO()
    exif = Image.Exif()
    exif[270] = "private description"
    im.save(buf, "JPEG", exif=exif)
    db, project = make_project(
        [
            dict(
                name=f"private-{n}.jpg",
                composite=0.95 - n * 0.2,
                group=n,
                content=buf.getvalue(),
            )
            for n in range(3)
        ]
    )
    run_selection(db, target_count=2, maybe_margin=0)
    return project


def test_proofs_are_private_by_default(shoot, tmp_path):
    # New destinations must be siblings of the shoot.
    out = tmp_path.parent / (tmp_path.name + "-proofs")
    before = {p: sha256_file(p) for p in shoot.glob("*.jpg")}
    result = CliRunner().invoke(
        cli,
        [
            "gallery",
            str(shoot),
            str(out),
            "--title",
            "<b>Client</b>",
            "--max-edge",
            "100",
            "--look",
            "warm",
        ],
    )
    assert result.exit_code == 0, result.output
    html = (out / "index.html").read_text()
    manifest = (out / "manifest.json").read_text()
    assert "private-" not in html + manifest and str(shoot) not in html + manifest
    assert "&lt;b&gt;Client&lt;/b&gt;" in html
    data = json.loads(manifest)
    assert data["completed"] and len(data["entries"]) == 2
    assert data["gallery_id"] in html
    for entry in data["entries"]:
        path = out / entry["file"]
        assert sha256_file(path) == entry["sha256"]
        with Image.open(path) as proof:
            assert proof.width == 100 and not proof.getexif()
    assert all(sha256_file(p) == digest for p, digest in before.items())
    with pytest.raises(FileExistsError):
        export_images(shoot, out)
    with pytest.raises(ValueError):
        export_images(shoot, shoot / "nested")


def test_learn_and_apply(shoot, tmp_path):
    original = shoot / "private-0.jpg"
    after = shoot / "edited.jpg"
    with Image.open(original) as im:
        im.point(lambda x: x * 0.75).save(after)
    profile = tmp_path / "profile.json"
    runner = CliRunner()
    learn = runner.invoke(
        cli, ["learn-style", str(profile), "--pair", str(original), str(after)]
    )
    assert learn.exit_code == 0, learn.output
    curves = read_style(profile)
    assert len(curves) == 768 and 91 <= curves[128] <= 99
    out = tmp_path.parent / (tmp_path.name + "-export")
    result = runner.invoke(
        cli,
        ["develop", str(shoot), str(out), "--min-stars", "5", "--style", str(profile)],
    )
    assert result.exit_code == 0, result.output
    entries = json.loads((out / "manifest.json").read_text())["entries"]
    assert len(entries) == 1 and entries[0]["source"] == original.name
    with Image.open(out / entries[0]["file"]) as im:
        assert 90 <= im.getpixel((128, 64))[0] <= 100


@pytest.mark.parametrize(
    "value", [None, {"version": 1, "curves": [[320] * 256] * 3}, {"version": 2}]
)
def test_style_validation(tmp_path, value):
    path = tmp_path / "style.json"
    path.write_text(json.dumps(value))
    with pytest.raises(ValueError):
        read_style(path)


def test_raw_render_uses_full_decode(shoot, monkeypatch):
    from kehpt import develop

    class FakeRaw:
        def __enter__(self):
            return self

        def __exit__(self, *args):
            pass

        def postprocess(self, **kwargs):
            assert kwargs["use_camera_wb"] and kwargs["output_bps"] == 8
            return np.zeros((80, 120, 3), dtype=np.uint8)

    monkeypatch.setattr(develop.rawpy, "imread", lambda p: FakeRaw())
    assert develop.load_image(Path("frame.ARW")).size == (120, 80)


def test_face_filter_no_boxes_preserves_pixels():
    im = Image.new("RGB", (100, 100), "red")
    result, count = render(im, "neutral", 0, 1, 1, None, 0.5)
    assert count == 0 and result.tobytes() == im.tobytes()


def test_failed_render_reports_partial_run(shoot, tmp_path):
    (shoot / "private-1.jpg").write_bytes(b"bad data")
    out = tmp_path.parent / (tmp_path.name + "-broken")
    result = CliRunner().invoke(cli, ["gallery", str(shoot), str(out)])
    assert result.exit_code == 1
    assert not json.loads((out / "manifest.json").read_text())["completed"]
    assert not (out / "index.html").exists()
