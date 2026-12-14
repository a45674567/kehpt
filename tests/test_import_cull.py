"""
tests/test_import_cull.py — `kehpt import --cull`: import, then cull what arrived.

These run the real pipeline on small synthetic JPEGs (OpenCV face backend).
"""

import os
from datetime import datetime

import pytest
from click.testing import CliRunner
from PIL import Image, ImageDraw

from kehpt.cli import cli


@pytest.fixture(autouse=True)
def _opencv_backend(monkeypatch):
    monkeypatch.setenv("KEHPT_FACE_BACKEND", "opencv")
    monkeypatch.setenv("KEHPT_CONFIG", "/nonexistent/kehpt-config.json")


def make_photo(path, shade, when):
    """A 320x240 JPEG with detail, EXIF capture time `when`."""
    path.parent.mkdir(parents=True, exist_ok=True)
    img = Image.new("RGB", (320, 240), (100 + shade, 110, 120))
    d = ImageDraw.Draw(img)
    for x in range(0, 320, 8 + shade % 5):
        d.line([(x, 0), (x, 240)], fill=(220, 220, 220), width=1)
    ex = Image.Exif()
    ex[0x8769] = {0x9003: when.strftime("%Y:%m:%d %H:%M:%S")}
    img.save(path, "JPEG", quality=92, exif=ex)
    return path


@pytest.fixture
def card(tmp_path):
    root = tmp_path / "card"
    for n in range(3):
        make_photo(root / f"DCIM/A{n}.JPG", n * 7, datetime(2024, 3, 5, 9, n * 10))
    for n in range(2):
        make_photo(root / f"DCIM/B{n}.JPG", 50 + n * 9, datetime(2024, 3, 6, 18, n * 10))
    return root


@pytest.fixture
def library(tmp_path):
    return tmp_path / "library"


def run(*args):
    return CliRunner().invoke(cli, ["import", *map(str, args)])


class TestImportThenCull:
    def test_culls_every_date_folder_that_received_photos(self, card, library):
        r = run(card, library, "--cull", "--count", "1", "--yes")
        assert r.exit_code == 0, r.output
        for day in ("2024-03-05", "2024-03-06"):
            folder = library / day
            assert (folder / ".kehpt.db").exists(), day
            assert (folder / "kehpt_selections.csv").exists(), day
        assert "Culled 2 folder(s)" in r.output

    def test_without_cull_nothing_is_culled(self, card, library):
        r = run(card, library, "--yes")
        assert r.exit_code == 0, r.output
        assert not list(library.rglob(".kehpt.db"))

    def test_only_folders_with_new_photos_are_culled(self, card, library, tmp_path):
        assert run(card, library, "--yes").exit_code == 0
        card2 = tmp_path / "card2"
        make_photo(card2 / "DCIM/C0.JPG", 33, datetime(2024, 3, 7, 10))
        r = run(card2, library, "--cull", "--count", "1", "--yes")
        assert r.exit_code == 0, r.output
        assert (library / "2024-03-07/.kehpt.db").exists()
        assert not (library / "2024-03-05/.kehpt.db").exists()

    def test_second_run_with_nothing_new_culls_nothing(self, card, library):
        run(card, library, "--cull", "--count", "1", "--yes")
        r = run(card, library, "--cull", "--count", "1", "--yes")
        assert r.exit_code == 0, r.output
        assert "Nothing new to import" in r.output
        assert "Culling" not in r.output

    def test_dry_run_writes_and_culls_nothing(self, card, library):
        r = run(card, library, "--cull", "--genre", "wedding", "--dry-run")
        assert r.exit_code == 0, r.output
        assert "Would then cull 2 folder(s) as 'wedding'" in r.output
        assert not library.exists()

    def test_works_with_rename(self, card, library):
        r = run(card, library, "--cull", "--count", "1", "--rename",
                "{date}_{seq}", "--yes")
        assert r.exit_code == 0, r.output
        assert (library / "2024-03-05/20240305_0001.JPG").exists()
        assert (library / "2024-03-05/.kehpt.db").exists()

    def test_genre_target_count_need_cull(self, card, library):
        for flag, val in (("--genre", "wedding"), ("--target", "20"), ("--count", "3")):
            r = run(card, library, flag, val, "--yes")
            assert r.exit_code != 0
            assert "only apply with --cull" in r.output
        assert not library.exists()

    def test_card_is_untouched(self, card, library):
        before = sorted((p.name, p.stat().st_mtime_ns) for p in card.rglob("*") if p.is_file())
        run(card, library, "--cull", "--count", "1", "--yes")
        after = sorted((p.name, p.stat().st_mtime_ns) for p in card.rglob("*") if p.is_file())
        assert before == after

    def test_an_unexpected_error_in_one_folder_does_not_stop_the_others(
            self, card, library, monkeypatch):
        from kehpt import cli as cli_module

        calls = []

        def boom(**kwargs):
            calls.append(os.path.basename(kwargs["directory"]))
            raise RuntimeError("corrupt raw file")

        monkeypatch.setattr(cli_module.cull, "callback", boom)
        r = run(card, library, "--cull", "--count", "1", "--yes")
        assert r.exit_code == 1
        assert sorted(calls) == ["2024-03-05", "2024-03-06"]   # both were tried
        assert "culling failed for: 2024-03-05, 2024-03-06" in r.output
        assert "corrupt raw file" in r.output
        assert (library / "2024-03-05/A0.JPG").exists()        # the import landed
        assert (library / "2024-03-06/B0.JPG").exists()

    def test_one_failed_cull_is_reported_and_the_rest_still_run(self, card, library, monkeypatch):
        from kehpt import pipeline
        real_run = pipeline.Pipeline.run

        def flaky(self, *a, **k):
            if self.config.directory.name == "2024-03-05":
                raise SystemExit(1)
            return real_run(self, *a, **k)

        monkeypatch.setattr(pipeline.Pipeline, "run", flaky)
        r = run(card, library, "--cull", "--count", "1", "--yes")
        assert r.exit_code == 1
        assert "culling failed for: 2024-03-05" in r.output
        assert (library / "2024-03-06/.kehpt.db").exists()
        assert (library / "2024-03-05/A0.JPG").exists()   # the import itself still landed
