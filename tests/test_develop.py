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


def edit_state(client, asset=1):
    response = client.get(f"/edit/{asset}")
    assert response.status_code == 200
    assert "img-src 'self' blob:" in response.headers["Content-Security-Policy"]
    return json.JSONDecoder().raw_decode(response.text.split("const state=")[1])[0]


def test_develop_in_review_and_reuse_in_batch(shoot, tmp_path):
    from kehpt.ui.server import create_app

    client = create_app(shoot).test_client()
    original = shoot / "private-0.jpg"
    digest = sha256_file(original)
    payload = edit_state(client)
    assert payload["digest"] == digest
    payload["settings"].update(exposure=1, look="warm")
    for action in ("preview", "download"):
        response = client.post("/edit/1/" + action, json=payload)
        assert response.status_code == 200
        assert response.mimetype == "image/jpeg"
        assert response.headers["Cache-Control"] == "no-store"
        if action == "download":
            assert "attachment" in response.headers["Content-Disposition"]
        with Image.open(io.BytesIO(response.data)) as im:
            assert im.size == (256, 128)
            assert im.getpixel((128, 64))[0] > 160
            assert not im.getexif()
    assert edit_state(client)["revision"] is None
    saved = client.post("/edit/1/save", json=payload)
    assert saved.status_code == 200
    assert client.post("/edit/1/save", json=payload).status_code == 409
    refreshed = edit_state(client)
    assert refreshed["revision"] == saved.json["revision"]
    assert refreshed["settings"] == payload["settings"]
    for cmd in ("develop", "gallery"):
        out = tmp_path.parent / (tmp_path.name + "-" + cmd)
        result = CliRunner().invoke(cli, [cmd, str(shoot), str(out), "--saved-edits"])
        assert result.exit_code == 0, result.output
        report = json.loads((out / "manifest.json").read_text())
        assert report["completed"] and report["saved_edits"]
        assert len(report["entries"]) == 2
        for entry in report["entries"]:
            with Image.open(out / entry["file"]) as image:
                assert (image.getpixel((128, 64))[0] > 160) == (entry["id"] == 1)
            assert ("adjustments" in entry) == (entry["id"] == 1 and cmd == "develop")
    assert sha256_file(original) == digest


def test_editor_rejects_replaced_original(shoot, tmp_path):
    from kehpt.ui.server import create_app

    client = create_app(shoot).test_client()
    payload = edit_state(client)
    payload["settings"]["look"] = "warm"
    assert client.post("/edit/1/save", json=payload).status_code == 200
    Image.new("RGB", (96, 96), "blue").save(shoot / "private-0.jpg")
    for action in ("save", "preview", "download"):
        assert client.post("/edit/1/" + action, json=payload).status_code == 409
    updated = edit_state(client)
    assert updated["changed"] and updated["settings"]["look"] == "neutral"
    out = tmp_path.parent / (tmp_path.name + "-changed")
    with pytest.raises(ValueError, match="Original changed"):
        export_images(shoot, out, saved_edits=True)
    assert not out.exists()


def test_editor_adjustment_validation_and_local_access(shoot):
    from kehpt.ui.server import create_app

    client = create_app(shoot).test_client()
    payload = edit_state(client)
    assert client.get("/edit/99").status_code == 404
    assert (
        client.post(
            "/edit/1/save", json=payload, headers={"Origin": "https://example.com"}
        ).status_code
        == 403
    )
    for key, value in (
        ("exposure", 5),
        ("contrast", False),
        ("look", "film"),
        ("saturation", -2),
        ("soften", float("nan")),
        ("path", "other"),
    ):
        invalid = dict(payload, settings={**payload["settings"], key: value})
        assert client.post("/edit/1/save", json=invalid).status_code == 400
    assert (
        client.post("/edit/1/download", json=dict(payload, digest="wrong")).status_code
        == 409
    )
    assert edit_state(client)["revision"] is None


def test_apply_one_saved_edit_to_a_batch(shoot, tmp_path):
    from kehpt.ui.server import create_app

    client = create_app(shoot).test_client()
    payload = edit_state(client)
    payload["settings"]["exposure"] = -1
    assert client.post("/edit/1/save", json=payload).status_code == 200
    out = tmp_path.parent / (tmp_path.name + "-matched")
    with pytest.raises(ValueError, match="on its own"):
        export_images(shoot, out, match_edit=1, saved_edits=True)
    with pytest.raises(ValueError, match="Save edits"):
        export_images(shoot, out, match_edit=2)
    result = CliRunner().invoke(
        cli, ["develop", str(shoot), str(out), "--match-edit", "1"]
    )
    assert result.exit_code == 0, result.output
    report = json.loads((out / "manifest.json").read_text())
    assert report["exposure"] == -1 and len(report["entries"]) == 2
    for item in report["entries"]:
        with Image.open(out / item["file"]) as im:
            assert im.getpixel((128, 64))[0] < 110
    assert edit_state(client, 2)["revision"] is None


def test_returned_favourites_only_export_issued_keepers(shoot, tmp_path):
    proof = tmp_path.parent / (tmp_path.name + "-issued")
    out = tmp_path.parent / (tmp_path.name + "-delivery")
    report = export_images(shoot, proof, gallery_title="Gallery")
    source = shoot / "private-1.jpg"
    assert sha256_file(source) not in (proof / "manifest.json").read_text()
    chosen = "photo-000002.jpg"
    picks = tmp_path / "favourites.json"

    def submit(names, group=report["gallery_id"], *extra):
        picks.write_text(json.dumps(dict(gallery_id=group, favourites=names)))
        return CliRunner().invoke(
            cli, ["develop", str(shoot), str(out), "--favourites", str(picks), *extra]
        )

    for names in (
        ["../" + chosen],
        ["photo-000003.jpg"],
        [chosen, chosen],
        [],
        [42],
        None,
    ):
        assert submit(names).exit_code != 0
    assert "Unknown gallery" in submit([chosen], "a" * 32).output
    assert (
        "minimum rating"
        in submit([chosen], report["gallery_id"], "--min-stars", "5").output
    )
    assert not out.exists()
    result = submit([chosen])
    assert result.exit_code == 0, result.output
    assert [p.name for p in out.glob("*.jpg")] == [chosen]
    source.write_bytes(b"new content")
    out = tmp_path.parent / (tmp_path.name + "-retry")
    assert "changed since proofing" in submit([chosen]).output
    assert not out.exists()


def test_editor_reads_original_settings_schema_without_rewriting(shoot, tmp_path):
    from kehpt import develop, native
    from kehpt.db import ProjectDB
    from kehpt.ui.server import create_app

    client = create_app(shoot).test_client()
    first = edit_state(client)
    legacy = dict(
        revision="old-revision",
        sha256=first["digest"],
        settings=dict(look="mono", exposure=0.5, contrast=1, saturation=1, soften=0),
    )
    with ProjectDB(shoot) as db:
        db.set_meta(develop.edit_key(1), legacy)
    state = edit_state(client)
    assert state["settings"] == {**legacy["settings"], **native.DEFAULTS}
    assert client.post("/edit/1/preview", json=state).status_code == 200
    for name, opts in (
        ("individual", dict(saved_edits=True)),
        ("match", dict(match_edit=1)),
    ):
        out = tmp_path.parent / (tmp_path.name + "-" + name)
        assert export_images(shoot, out, **opts)["completed"]
    with ProjectDB(shoot) as db:
        assert db.get_meta(develop.edit_key(1)) == legacy


def test_native_effects_require_helper_and_validate_before_export(
    shoot, tmp_path, monkeypatch
):
    from kehpt.ui.server import create_app

    monkeypatch.setenv("KEHPT_RENDERER", str(tmp_path / "missing"))
    client = create_app(shoot).test_client()
    page = client.get("/edit/1")
    assert "Install <code>kehpt-render" in page.text
    state = edit_state(client)
    state["settings"]["vignette"] = -40
    assert client.post("/edit/1/preview", json=state).status_code == 422
    assert client.post("/edit/1/save", json=state).status_code == 422
    state["settings"]["grain"] = -1
    assert client.post("/edit/1/preview", json=state).status_code == 400
    dest = tmp_path.parent / (tmp_path.name + "-absent")
    result = CliRunner().invoke(
        cli, ["develop", str(shoot), str(dest), "--grain", "15"]
    )
    assert "cargo install" in result.output and result.exit_code != 0
    assert not dest.exists()


@pytest.mark.parametrize(
    "data", [b"wrong", b"KRGB1" + bytes(256), b"KRGB1" + bytes(256 + 25)]
)
def test_native_render_pipe_rejects_invalid_result(data):
    from kehpt import native

    with pytest.raises(ValueError, match="Rust renderer"):
        native._read_pixels(io.BytesIO(data), (4, 2))


def test_strip_roundtrip_and_partial_last_block():
    from kehpt import native

    raw = np.random.default_rng(47).integers(0, 256, (733, 1053, 3), dtype=np.uint8)
    image = Image.fromarray(raw)
    blocks = list(native._strips(*image.size))
    assert len(blocks) == 3 and blocks[-1][1] < blocks[0][1]
    result, lut = native._read_pixels(
        io.BytesIO(b"KRGB1" + bytes(range(256)) + raw.tobytes()), image.size
    )
    assert lut == bytes(range(256))
    np.testing.assert_array_equal(raw, np.asarray(result))


def test_stalled_renderer_stops_without_finishing_the_export():
    import sys

    from kehpt import native

    image = Image.new("RGB", (1200, 900))
    command = [sys.executable, "-c", "import time; time.sleep(20)"]
    with pytest.raises(ValueError, match="Rust renderer"):
        native._stream(command, image, None, timeout=0.3)


def test_native_editor_batch_and_cli_match(shoot, tmp_path):
    from kehpt import native
    from kehpt.ui.server import create_app

    if native.executable() is None:
        pytest.skip("Install the optional Rust renderer")
    client = create_app(shoot).test_client()
    state = edit_state(client)
    state["settings"].update(shadows=50, lights=5, vignette=-45, grain=30)
    preview = client.post("/edit/1/preview", json=state)
    assert preview.status_code == 200
    curve = bytes.fromhex(preview.headers["X-Kehpt-Curve"])
    assert len(curve) == 256 and curve[32] > 32 and sorted(curve) == list(curve)
    assert client.post("/edit/1/save", json=state).status_code == 200
    assert edit_state(client)["settings"] == state["settings"]
    download = client.post("/edit/1/download", json=state)
    assert download.status_code == 200
    with Image.open(io.BytesIO(download.data)) as photo:
        expected = np.asarray(photo)
    for name, options in (
        ("saved", ["--saved-edits"]),
        (
            "flags",
            ["--shadows", "50", "--lights", "5", "--vignette", "-45", "--grain", "30"],
        ),
    ):
        dest = tmp_path.parent / (tmp_path.name + "-" + name)
        result = CliRunner().invoke(cli, ["develop", str(shoot), str(dest), *options])
        assert result.exit_code == 0, result.output
        with Image.open(dest / "photo-000001.jpg") as image:
            np.testing.assert_array_equal(expected, np.asarray(image))
