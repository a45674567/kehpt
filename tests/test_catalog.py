import json
import os
from pathlib import Path

import pytest
from click.testing import CliRunner
from PIL import Image

from kehpt import catalog
from kehpt.cli import cli
from kehpt.delivery import IntegrityError, sha256_file
from kehpt.ui.library import create_library


@pytest.fixture
def drives(tmp_path):
    store = tmp_path / "store"
    first, second = tmp_path / "A", tmp_path / "B"
    for name, root, color in (("Field", first, "blue"), ("Studio", second, "red")):
        root.mkdir()
        Image.new("RGB", (40, 32), color).save(root / "IMG_01.jpg")
        catalog.scan(store, root, name, "deep")
    with catalog.connect(store) as db:
        catalog.label(db, [1, 2], "album", "Portfolio")
        catalog.label(db, [2], "tag", "Portrait")
    return store, first, second


def test_offline_and_reconnect(drives, tmp_path):
    store, first, second = drives
    dest = tmp_path / "out"
    second.rename(tmp_path / "away")
    with catalog.connect(store) as db:
        assert len(catalog.search(db, "studio portr")) == 1
        assert catalog.search(db, similar=1)[0]["id"] == 2
        result = catalog.gather(db, "portfolio", dest)
        assert "Studio" in result["missing"][0]
        assert not dest.exists()
    client = create_library(store).test_client()
    assert "Offline" in client.get("/?q=portrait").text
    assert client.get("/preview/2").data.startswith(b"\xff\xd8")
    (tmp_path / "away").rename(second)
    with catalog.connect(store) as db:
        assert catalog.gather(db, "Portfolio", dest, True)["files"] == 2
        assert not dest.exists()
        result = catalog.gather(db, "Portfolio", dest)
        assert result["completed"] and result["copied"] == 2
        for entry in json.loads(Path(result["manifest"]).read_text())["entries"]:
            assert (
                sha256_file(entry["dest"])
                == sha256_file(entry["source"])
                == entry["sha256"]
            )
        assert catalog.gather(db, "Portfolio", dest)["already_present"] == 2
        assert len(list(dest.rglob("IMG_01.jpg"))) == 2
        with pytest.raises(ValueError):
            catalog.gather(db, "Portfolio", first / "picks")


def test_stable_ids_changed_missing_and_restored(drives, tmp_path):
    store, _, second = drives
    path = second / "IMG_01.jpg"
    assert catalog.scan(store, second, "Studio", "deep")["cached"] == 1
    path.rename(tmp_path / "moved.jpg")
    assert catalog.scan(store, second, "Studio", "deep")["missing"] == 1
    with catalog.connect(store) as db:
        assert not catalog.search(db, "portrait")
        assert len(catalog.search(db, album="Portfolio")) == 2
        assert catalog.gather(db, "Portfolio", tmp_path / "out")["missing"]
    (tmp_path / "moved.jpg").rename(path)
    catalog.scan(store, second, "Studio", "deep")
    with catalog.connect(store) as db:
        assert catalog.search(db, "Portrait")[0]["id"] == 2
        path.write_bytes(b"changed")
        with pytest.raises(ValueError, match="changed"):
            catalog.gather(db, "Portfolio", tmp_path / "out")


def test_deep_gather_detects_different_bytes_even_with_same_stats(drives, tmp_path):
    store, first, second = drives
    path = second / "IMG_01.jpg"
    stat = path.stat()
    path.write_bytes(b"x" * stat.st_size)
    os.utime(path, ns=(stat.st_atime_ns, stat.st_mtime_ns))
    dest = tmp_path / "out"
    with catalog.connect(store) as db, pytest.raises(IntegrityError):
        catalog.gather(db, "Portfolio", dest)
    report = json.loads(next(dest.glob("*.json")).read_text())
    assert report["completed"] is False and report["error"]
    assert not (dest / "drive-2" / path.name).exists()


def test_rollback_scan_and_labels(drives, monkeypatch):
    store, first, _ = drives

    def failed(root):
        yield first / "IMG_01.jpg"
        raise OSError("disconnected")

    monkeypatch.setattr(catalog, "files", failed)
    with pytest.raises(OSError):
        catalog.scan(store, first, "Field", "metadata")
    with pytest.raises(ValueError):
        with catalog.connect(store) as db:
            catalog.label(db, [1, 999], "tag", "bad")
    with catalog.connect(store) as db:
        assert len(catalog.search(db)) == 2
        assert catalog.search(db)[0]["digest"]
        assert catalog.search(db, "bad") == []


def test_sources_are_distinct(drives):
    store, first, second = drives
    with pytest.raises(ValueError):
        catalog.scan(store, second, "Field")
    with pytest.raises(ValueError):
        catalog.scan(first / "cache", first, "Field")
    with pytest.raises(ValueError):
        catalog.scan(store, first, "Other")


def test_saved_search_and_metadata_scan(tmp_path):
    store = tmp_path / "store"
    root = tmp_path / "source"
    root.mkdir()
    runner = CliRunner()

    def call(*args):
        r = runner.invoke(cli, ["library", "--store", str(store), *args])
        assert r.exit_code == 0, r.output
        return r.output

    (root / "file-one.mov").write_bytes(b"sample")
    call("scan", str(root), "--name", "Films")
    assert "one" in call("find", "file", "--save", "All films")
    (root / "file-two.wav").write_bytes(b"sample")
    call("scan", str(root), "--name", "Films")
    assert "two" in call("find", "--bin", "All films")
    call("label", "album", "Demo", "1", "2")
    assert "file-two" in call("find", "--album", "Demo")
    assert not (store / "previews").exists()
    assert json.loads(call("gather", "Demo", str(tmp_path / "copies")))["copied"] == 2
    client = create_library(store).test_client()
    response = client.get("/play/1", headers={"Range": "bytes=0-2"})
    assert response.status_code == 206 and response.data == b"sam"
    assert client.get("/preview/1").status_code == 404


def test_organize_and_remove(drives):
    store, *_ = drives
    client = create_library(store).test_client()
    form = dict(name="New <tag>", kind="tag", ids=["1", "2"])
    assert client.post("/organize", data=form).status_code == 303
    assert client.get("/?q=new").text.count("New &lt;tag&gt;") == 2
    assert client.post("/organize", data={**form, "remove": "1"}).status_code == 303
    assert "No matching files" in client.get("/?q=new").text
    assert client.get("/play/1").status_code == 404
    assert (
        client.post(
            "/organize", data=form, headers={"Origin": "https://example.com"}
        ).status_code
        == 403
    )


def test_light_scan_and_refresh(drives):
    store, first, _ = drives
    Image.new("RGB", (128, 64), "blue").save(first / "copy.tif")
    report = catalog.scan(store, first, "Field", "light")
    assert report["files"] == 2
    with catalog.connect(store) as db:
        match = catalog.search(db, similar=1)[0]
        assert match["path"] == "copy.tif" and not match["digest"]
        assert catalog.search(db, drive="Field", offset=1)[0]["path"] == "copy.tif"


def test_deep_search_by_subtitles_and_technical_metadata(tmp_path, monkeypatch):
    store, root = tmp_path / "store", tmp_path / "drive"
    sub = root / "Shoot_12" / "Sunday"
    sub.mkdir(parents=True)
    (sub / "ceremony.mp4").write_bytes(b"test video")
    text = sub / "ceremony.vtt"
    text.write_text("WEBVTT\n\n00:01.000 --> 00:02.500\nWelcome <i>friends</i>\n")
    monkeypatch.setattr(
        catalog, "probe", lambda path: {"Video": "h264", "Frame rate": "24 fps"}
    )
    catalog.scan(store, root, "Archive", "deep")
    text.write_text("WEBVTT\n\n00:01.000 --> 00:02.500\nWelcome <i>family</i>\n")
    catalog.scan(store, root, "Archive", "deep")
    root.rename(tmp_path / "offline")
    with catalog.connect(store) as db:
        assert not catalog.search(db, "friends")
        assert (
            catalog.search(db, "family h264")[0]["path"]
            == "Shoot_12/Sunday/ceremony.mp4"
        )
        assert catalog.subfolders(db, "Archive", "Shoot_12/")[0]["name"] == "Sunday"
        assert not catalog.subfolders(db, "Archive", "Shoot%/")
    client = create_library(store).test_client()
    assert "Sunday/" in client.get("/?drive=Archive&folder=Shoot_12/").text
    assert "24 fps" in client.get("/?q=family").text


def test_media_probe_is_optional_and_reads_local_streams(monkeypatch, tmp_path):
    from kehpt import media
    from types import SimpleNamespace

    path = tmp_path / "example.mov"
    monkeypatch.setattr(media.shutil, "which", lambda tool: None)
    assert media.probe(path) == {}
    monkeypatch.setattr(media.shutil, "which", lambda tool: "ffprobe")

    def run(command, **kwargs):
        assert command[-1] == str(path.resolve())
        assert command[command.index("-protocol_whitelist") + 1] == "file"
        assert kwargs["timeout"] > 0
        return SimpleNamespace(
            stdout=json.dumps(
                {
                    "format": {"duration": "20.5", "bit_rate": "24000"},
                    "streams": [
                        {
                            "codec_type": "video",
                            "avg_frame_rate": "24000/1001",
                            "codec_name": "h264",
                            "width": 1920,
                            "height": 1080,
                        },
                        {
                            "codec_type": "audio",
                            "codec_name": "aac",
                            "sample_rate": "44100",
                        },
                    ],
                }
            )
        )

    monkeypatch.setattr(media.subprocess, "run", run)
    result = media.probe(path)
    assert result["Frame rate"] == "23.976 fps" and result["Audio"] == "aac"
