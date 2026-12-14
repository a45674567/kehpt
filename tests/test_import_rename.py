"""
tests/test_import_rename.py — `kehpt import --rename`: renamed copies.

The card's own files are never renamed. Sidecars follow their photo's new
name, duplicates are still caught by content, and {seq} carries on after the
photos already filed in a date folder.
"""

import json
from datetime import datetime

import pytest
from click.testing import CliRunner
from PIL import Image

from kehpt.cli import cli
from kehpt.importer import (
    IMPORT_LOG_DIR, camera_model, import_media, plan_import,
    validate_import_template,
)
from tests.test_import import D, make_jpeg, snapshot


def make_cam_jpeg(path, shade, when, make="Canon", model="EOS R6"):
    """A JPEG with a capture time and a camera make/model."""
    path.parent.mkdir(parents=True, exist_ok=True)
    img = Image.new("RGB", (16, 16), (shade % 256, (shade * 3) % 256, 200))
    ex = Image.Exif()
    ex[0x010F] = make
    ex[0x0110] = model
    ex[0x8769] = {0x9003: when.strftime("%Y:%m:%d %H:%M:%S")}
    img.save(path, "JPEG", exif=ex)
    return path


@pytest.fixture
def card(tmp_path):
    root = tmp_path / "card"
    make_cam_jpeg(root / "DCIM/100CANON/IMG_0001.JPG", 10, D(2024, 3, 5, 9))
    make_cam_jpeg(root / "DCIM/100CANON/IMG_0002.JPG", 20, D(2024, 3, 5, 9, 5))
    make_cam_jpeg(root / "DCIM/101CANON/IMG_0003.JPG", 30, D(2024, 3, 6, 18, 30))
    (root / "DCIM/100CANON/IMG_0001.xmp").write_text("<xmp>one</xmp>")
    return root


@pytest.fixture
def library(tmp_path):
    return tmp_path / "library"


def names(folder):
    return sorted(p.name for p in folder.iterdir() if p.is_file())


class TestTemplateValidation:
    @pytest.mark.parametrize("tpl", ["{name}", "{date}_{seq}_{camera}",
                                     "{date}-{time}_{name}", "shoot_{seq}"])
    def test_good_templates(self, tpl):
        validate_import_template(tpl)

    @pytest.mark.parametrize("tpl", ["{star}_{name}", "{tier}", "{scene}_{seq}"])
    def test_cull_only_tokens_are_refused(self, tpl):
        with pytest.raises(ValueError, match="not available at import"):
            validate_import_template(tpl)

    @pytest.mark.parametrize("tpl", ["", "  ", "a/{name}", "{name", "{nope}"])
    def test_broken_templates_are_refused(self, tpl):
        with pytest.raises(ValueError):
            validate_import_template(tpl)


class TestCameraModel:
    def test_reads_make_and_model(self, tmp_path):
        p = make_cam_jpeg(tmp_path / "a.jpg", 5, D(2024, 1, 1),
                          make="SONY", model="ILCE-7M4")
        assert camera_model(p) == "SONY ILCE-7M4"

    def test_unknown_when_no_exif(self, tmp_path):
        p = make_jpeg(tmp_path / "a.jpg", 5)
        assert camera_model(p) == "Unknown"


class TestRenameImport:
    def test_renames_copies_and_keeps_extension_case(self, card, library):
        res = import_media(card, library, rename="{date}_{seq}_{name}")
        assert res["copied"] == 3
        assert names(library / "2024-03-05") == [
            "20240305_0001_IMG_0001.JPG", "20240305_0001_IMG_0001.xmp",
            "20240305_0002_IMG_0002.JPG"]
        assert names(library / "2024-03-06") == ["20240306_0001_IMG_0003.JPG"]

    def test_sidecar_follows_the_new_name(self, card, library):
        import_media(card, library, rename="{time}_{name}")
        assert (library / "2024-03-05/090000_IMG_0001.xmp").read_text() == "<xmp>one</xmp>"

    def test_full_style_sidecar_follows_too(self, card, library):
        (card / "DCIM/100CANON/IMG_0002.JPG.xmp").write_text("<xmp>two</xmp>")
        import_media(card, library, rename="{seq}")
        assert (library / "2024-03-05/0002.JPG.xmp").read_text() == "<xmp>two</xmp>"

    def test_camera_token(self, card, library):
        import_media(card, library, rename="{camera}_{seq}")
        assert "Canon_EOS_R6_0001.JPG" in names(library / "2024-03-05")

    def test_card_is_untouched(self, card, library):
        before = snapshot(card)
        import_media(card, library, rename="{date}_{seq}")
        assert snapshot(card) == before

    def test_seq_carries_on_after_photos_already_in_the_folder(self, tmp_path, card, library):
        import_media(card, library, rename="{date}_{seq}")
        card2 = tmp_path / "card2"
        make_cam_jpeg(card2 / "DCIM/IMG_9001.JPG", 90, D(2024, 3, 5, 20))
        make_cam_jpeg(card2 / "DCIM/IMG_9002.JPG", 91, D(2024, 3, 5, 21))
        import_media(card2, library, rename="{date}_{seq}")
        got = [n for n in names(library / "2024-03-05") if n.endswith(".JPG")]
        assert got == ["20240305_0001.JPG", "20240305_0002.JPG",
                       "20240305_0003.JPG", "20240305_0004.JPG"]

    def test_duplicates_still_skipped_by_content(self, card, library):
        import_media(card, library, rename="{date}_{seq}")
        again = import_media(card, library, rename="{date}_{seq}")
        assert again["copied"] == 0 and again["skipped_duplicates"] == 3

    def test_name_clash_gets_suffix_not_overwrite(self, card, library):
        # a template with no {seq} or {name} gives both photos one name
        res = import_media(card, library, rename="{date}")
        assert res["copied"] == 3
        assert names(library / "2024-03-05") == [
            "20240305.JPG", "20240305.xmp", "20240305_1.JPG"]

    def test_seq_not_spent_on_duplicates(self, tmp_path, card, library):
        card2 = tmp_path / "card2"
        # same bytes as IMG_0001 (a dupe), then a new photo
        (card2 / "DCIM").mkdir(parents=True)
        (card2 / "DCIM/COPY.JPG").write_bytes(
            (card / "DCIM/100CANON/IMG_0001.JPG").read_bytes())
        import_media(card, library, rename="{seq}")
        make_cam_jpeg(card2 / "DCIM/NEW.JPG", 99, D(2024, 3, 5, 22))
        import_media(card2, library, rename="{seq}")
        got = [n for n in names(library / "2024-03-05") if n.endswith(".JPG")]
        assert got == ["0001.JPG", "0002.JPG", "0003.JPG"]

    def test_audit_log_records_template_and_new_names(self, card, library):
        import_media(card, library, rename="{date}_{seq}")
        run = next(d for d in (library / IMPORT_LOG_DIR).iterdir() if d.is_dir())
        summary = json.loads((run / "summary.json").read_text())
        assert summary["rename"] == "{date}_{seq}"
        assert "20240305_0001.JPG" in (run / "copy_log.csv").read_text()

    def test_without_rename_nothing_changes(self, card, library):
        import_media(card, library)
        assert "IMG_0001.JPG" in names(library / "2024-03-05")

    def test_dry_run_shows_new_names_and_writes_nothing(self, card, library):
        res = import_media(card, library, rename="{date}_{seq}", dry_run=True)
        planned = {i["dest"].name for i in res["plan"] if i["kind"] == "image"}
        assert "20240305_0001.JPG" in planned
        assert not library.exists()

    def test_bad_template_stops_before_anything_is_written(self, card, library):
        with pytest.raises(ValueError):
            import_media(card, library, rename="{star}")
        assert not library.exists()


class TestRenameCli:
    def test_cli_rename(self, card, library):
        r = CliRunner().invoke(cli, ["import", str(card), str(library),
                                     "--rename", "{date}_{seq}", "--yes"])
        assert r.exit_code == 0, r.output
        assert (library / "2024-03-05/20240305_0001.JPG").exists()

    def test_cli_rejects_cull_only_token(self, card, library):
        r = CliRunner().invoke(cli, ["import", str(card), str(library),
                                     "--rename", "{star}_{name}", "--yes"])
        assert r.exit_code != 0
        assert "not available at import" in r.output
        assert not library.exists()
