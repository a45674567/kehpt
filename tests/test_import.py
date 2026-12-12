"""
tests/test_import.py — `fixxer import`: verified card ingest into date folders.

The source (a card) is never written to, moved or deleted from. Every copy is
hash-verified, duplicates are skipped by content, and each run leaves an audit
folder behind.
"""

import csv
import hashlib
import json
import os
from datetime import datetime

import pytest
from click.testing import CliRunner
from PIL import Image

from fixxer import importer
from fixxer.cli import cli
from fixxer.delivery import IntegrityError
from fixxer.importer import (
    DUPLICATE, DUPLICATE_IN_SOURCE, IMPORT_LOG_DIR, LibraryIndex, NEW,
    capture_datetime, find_cards, import_media, plan_import,
    validate_folder_format,
)


def D(y, m, d, h=12, mi=0):
    return datetime(y, m, d, h, mi, 0)


def make_jpeg(path, shade, exif=None, mtime=None):
    """Write a small JPEG. A different `shade` gives different bytes."""
    path.parent.mkdir(parents=True, exist_ok=True)
    img = Image.new("RGB", (16, 16), (shade % 256, (shade * 3) % 256, 255 - shade % 256))
    kwargs = {}
    if exif is not None:
        ex = Image.Exif()
        ex[0x8769] = {0x9003: exif.strftime("%Y:%m:%d %H:%M:%S")}
        kwargs["exif"] = ex
    img.save(path, "JPEG", **kwargs)
    if mtime is not None:
        ts = mtime.timestamp()
        os.utime(path, (ts, ts))
    return path


def make_raw(path, payload, mtime):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(payload)
    os.utime(path, (mtime.timestamp(), mtime.timestamp()))
    return path


def snapshot(root):
    """{relative path: (bytes hash, mtime_ns)} for everything under root."""
    out = {}
    for p in sorted(root.rglob("*")):
        if p.is_file():
            out[p.relative_to(root).as_posix()] = (
                hashlib.sha256(p.read_bytes()).hexdigest(), p.stat().st_mtime_ns)
    return out


@pytest.fixture
def card(tmp_path):
    """A card with three photos on two days, one with a sidecar."""
    root = tmp_path / "card"
    make_jpeg(root / "DCIM/100CANON/IMG_0001.JPG", 10, exif=D(2024, 3, 5, 9))
    make_jpeg(root / "DCIM/100CANON/IMG_0002.JPG", 20, exif=D(2024, 3, 5, 9, 5))
    make_jpeg(root / "DCIM/101CANON/IMG_0003.JPG", 30, exif=D(2024, 3, 6, 18))
    (root / "DCIM/100CANON/IMG_0001.xmp").write_text("<xmp>one</xmp>")
    return root


@pytest.fixture
def library(tmp_path):
    return tmp_path / "library"


# ── Capture date ──────────────────────────────────────────────────────────────

class TestCaptureDate:
    def test_reads_exif_original_date(self, tmp_path):
        p = make_jpeg(tmp_path / "a.jpg", 5, exif=D(2023, 12, 31, 23, 59))
        assert capture_datetime(p) == (D(2023, 12, 31, 23, 59), "exif")

    def test_falls_back_to_modified_time(self, tmp_path):
        p = make_jpeg(tmp_path / "a.jpg", 5, mtime=D(2022, 7, 4, 8))
        assert capture_datetime(p) == (D(2022, 7, 4, 8), "mtime")

    def test_raw_without_readable_exif_uses_modified_time(self, tmp_path):
        p = make_raw(tmp_path / "a.CR3", b"not really a raw", D(2021, 1, 2, 3))
        dt, how = capture_datetime(p)
        assert dt.date() == D(2021, 1, 2).date() and how in ("mtime", "exif")

    def test_junk_exif_date_is_ignored(self, tmp_path):
        p = tmp_path / "a.jpg"
        img = Image.new("RGB", (8, 8))
        ex = Image.Exif()
        ex[0x8769] = {0x9003: "0000:00:00 00:00:00"}
        img.save(p, "JPEG", exif=ex)
        os.utime(p, (D(2020, 5, 5).timestamp(),) * 2)
        assert capture_datetime(p) == (D(2020, 5, 5), "mtime")


class TestFolderFormat:
    def test_default_and_nested_formats_are_valid(self):
        validate_folder_format("%Y-%m-%d")
        validate_folder_format("%Y/%Y-%m-%d")

    @pytest.mark.parametrize("bad", ["", "photos", "%Y\\%m", "/%Y", "%Y//%m",
                                     "../%Y", "%Y/.."])
    def test_unsafe_formats_are_rejected(self, bad):
        with pytest.raises(ValueError):
            validate_folder_format(bad)


# ── Core import ───────────────────────────────────────────────────────────────

class TestImport:
    def test_files_land_in_date_folders_byte_identical(self, card, library):
        result = import_media(card, library)
        assert result["copied"] == 3 and result["sidecars_copied"] == 1

        day1 = sorted(p.name for p in (library / "2024-03-05").iterdir())
        assert day1 == ["IMG_0001.JPG", "IMG_0001.xmp", "IMG_0002.JPG"]
        assert [p.name for p in (library / "2024-03-06").iterdir()] == ["IMG_0003.JPG"]
        src = card / "DCIM/101CANON/IMG_0003.JPG"
        assert (library / "2024-03-06/IMG_0003.JPG").read_bytes() == src.read_bytes()

    def test_modified_time_is_preserved_on_copies(self, tmp_path, library):
        src = make_jpeg(tmp_path / "card/a.jpg", 7, exif=D(2024, 1, 1),
                        mtime=D(2024, 1, 1, 8))
        import_media(tmp_path / "card", library)
        assert int((library / "2024-01-01/a.jpg").stat().st_mtime) == int(src.stat().st_mtime)

    def test_nothing_on_the_source_is_changed_or_removed(self, card, library):
        before = snapshot(card)
        import_media(card, library)
        assert snapshot(card) == before

    def test_custom_folder_format(self, card, library):
        import_media(card, library, folder_format="%Y/%m/%d")
        assert (library / "2024/03/05/IMG_0001.JPG").exists()

    def test_modified_time_fallback_decides_the_folder(self, tmp_path, library):
        make_jpeg(tmp_path / "card/a.jpg", 9, mtime=D(2019, 9, 9))
        import_media(tmp_path / "card", library)
        assert (library / "2019-09-09/a.jpg").exists()

    def test_hidden_and_non_photo_files_are_ignored(self, card, library):
        (card / "DCIM/100CANON/._IMG_0001.JPG").write_bytes(b"appledouble")
        (card / "DCIM/.DS_Store").write_bytes(b"x")
        (card / "notes.txt").write_text("hi")
        (card / ".Trashes").mkdir()
        make_jpeg(card / ".Trashes/IMG_9999.JPG", 99, exif=D(2024, 3, 7))
        result = import_media(card, library)
        assert result["copied"] == 3
        assert not list(library.rglob("*.txt"))
        assert not list(library.rglob("._*"))

    def test_raw_files_are_imported_with_their_sidecars(self, tmp_path, library):
        make_raw(tmp_path / "card/IMG_1.CR3", b"raw-bytes-1" * 100, D(2024, 4, 1))
        (tmp_path / "card/IMG_1.CR3.xmp").write_text("<xmp>full-name style</xmp>")
        make_raw(tmp_path / "card/IMG_2.NEF", b"raw-bytes-2" * 100, D(2024, 4, 1))
        (tmp_path / "card/IMG_2.xmp").write_text("<xmp>stem style</xmp>")
        import_media(tmp_path / "card", library)
        names = sorted(p.name for p in (library / "2024-04-01").iterdir())
        assert names == ["IMG_1.CR3", "IMG_1.CR3.xmp", "IMG_2.NEF", "IMG_2.xmp"]

    def test_empty_source_imports_nothing(self, tmp_path, library):
        (tmp_path / "card").mkdir()
        assert import_media(tmp_path / "card", library)["copied"] == 0


# ── Duplicates ────────────────────────────────────────────────────────────────

class TestDuplicates:
    def test_second_import_of_the_same_card_copies_nothing(self, card, library):
        import_media(card, library)
        before = snapshot(library)
        again = import_media(card, library)
        assert again["copied"] == 0
        assert again["skipped_duplicates"] == 3
        files = {k for k in snapshot(library) if not k.startswith(IMPORT_LOG_DIR)}
        assert files == {k for k in before if not k.startswith(IMPORT_LOG_DIR)}

    def test_content_already_in_the_library_is_skipped_wherever_it_is_filed(
            self, card, library):
        # Same photo, different name and folder, filed by hand earlier.
        src = (card / "DCIM/100CANON/IMG_0002.JPG").read_bytes()
        (library / "Favourites").mkdir(parents=True)
        (library / "Favourites/renamed.jpg").write_bytes(src)

        result = import_media(card, library)

        assert result["skipped_duplicates"] == 1 and result["copied"] == 2
        assert not (library / "2024-03-05/IMG_0002.JPG").exists()

    def test_a_library_file_that_was_removed_no_longer_counts(self, card, library):
        import_media(card, library)
        (library / "2024-03-06/IMG_0003.JPG").unlink()
        again = import_media(card, library)
        assert again["copied"] == 1
        assert (library / "2024-03-06/IMG_0003.JPG").exists()

    def test_same_content_twice_on_the_card_is_copied_once(self, tmp_path, library):
        a = make_jpeg(tmp_path / "card/DCIM/A/IMG_1.JPG", 40, exif=D(2024, 5, 1))
        (tmp_path / "card/DCIM/B").mkdir(parents=True)
        (tmp_path / "card/DCIM/B/IMG_1_copy.JPG").write_bytes(a.read_bytes())
        plan = plan_import(tmp_path / "card", library)
        statuses = sorted(i["status"] for i in plan if i["kind"] == "image")
        assert statuses == [DUPLICATE_IN_SOURCE, NEW]
        result = import_media(tmp_path / "card", library)
        assert result["copied"] == 1 and result["skipped_duplicates"] == 1

    def test_a_different_file_with_the_same_name_is_never_overwritten(
            self, tmp_path, library):
        # Two cards both number their first shot IMG_0001, taken the same day.
        make_jpeg(tmp_path / "cardA/IMG_0001.JPG", 50, exif=D(2024, 6, 1, 9))
        make_jpeg(tmp_path / "cardB/IMG_0001.JPG", 60, exif=D(2024, 6, 1, 10))
        import_media(tmp_path / "cardA", library)
        first = (library / "2024-06-01/IMG_0001.JPG").read_bytes()

        import_media(tmp_path / "cardB", library)

        assert (library / "2024-06-01/IMG_0001.JPG").read_bytes() == first
        assert (library / "2024-06-01/IMG_0001_1.JPG").exists()

    def test_sidecar_of_a_skipped_duplicate_is_skipped_too(self, card, library):
        import_media(card, library)
        (library / "2024-03-05/IMG_0001.xmp").write_text("<xmp>edited later</xmp>")
        import_media(card, library)
        assert (library / "2024-03-05/IMG_0001.xmp").read_text() == "<xmp>edited later</xmp>"
        assert not list(library.rglob("IMG_0001_1.xmp"))


# ── Sidecars ──────────────────────────────────────────────────────────────────

class TestSidecars:
    def test_no_xmp_flag_leaves_sidecars_behind(self, card, library):
        result = import_media(card, library, include_xmp=False)
        assert result["sidecars_copied"] == 0
        assert not list(library.rglob("*.xmp"))

    def test_sidecar_follows_a_collision_suffix(self, tmp_path, library):
        make_jpeg(tmp_path / "cardA/IMG_0001.JPG", 50, exif=D(2024, 6, 1, 9))
        make_jpeg(tmp_path / "cardB/IMG_0001.JPG", 60, exif=D(2024, 6, 1, 10))
        (tmp_path / "cardB/IMG_0001.xmp").write_text("<xmp>B</xmp>")
        import_media(tmp_path / "cardA", library)
        import_media(tmp_path / "cardB", library)
        assert (library / "2024-06-01/IMG_0001_1.xmp").read_text() == "<xmp>B</xmp>"

    def test_orphan_sidecars_are_ignored(self, tmp_path, library):
        (tmp_path / "card").mkdir()
        (tmp_path / "card/lonely.xmp").write_text("<xmp/>")
        make_jpeg(tmp_path / "card/a.jpg", 3, exif=D(2024, 1, 1))
        import_media(tmp_path / "card", library)
        assert not (library / "2024-01-01/lonely.xmp").exists()


# ── Dry run and safety checks ─────────────────────────────────────────────────

class TestDryRun:
    def test_dry_run_writes_nothing_not_even_the_destination(self, card, library):
        result = import_media(card, library, dry_run=True)
        assert result["dry_run"] and result["new"] == 3
        assert not library.exists()

    def test_dry_run_against_an_existing_library_leaves_it_untouched(
            self, card, library):
        import_media(card, library)
        before = snapshot(library)
        result = import_media(card, library, dry_run=True)
        assert result["duplicates"] == 3 and result["new"] == 0
        assert snapshot(library) == before

    def test_destination_inside_the_source_is_refused(self, card):
        with pytest.raises(importer.ImportUsageError):
            plan_import(card, card / "DCIM" / "library")

    def test_destination_equal_to_the_source_is_refused(self, card):
        with pytest.raises(importer.ImportUsageError):
            plan_import(card, card)

    def test_there_is_no_function_or_flag_that_deletes_the_source(self):
        assert not any("delete" in n.lower() or "remove" in n.lower()
                       for n in dir(importer) if not n.startswith("_"))
        out = CliRunner().invoke(cli, ["import", "--help"])
        assert "--delete" not in out.output and "--move" not in out.output


# ── Integrity ─────────────────────────────────────────────────────────────────

class TestIntegrity:
    @pytest.fixture
    def corrupting(self, monkeypatch):
        from fixxer import delivery
        real = delivery.shutil.copy2

        def corrupt(src, dst, *a, **k):
            real(src, dst, *a, **k)
            if "IMG_0002" in str(src):
                with open(dst, "r+b") as f:
                    f.seek(5)
                    f.write(b"\x00\x00\x00")
        monkeypatch.setattr(delivery.shutil, "copy2", corrupt)

    def test_a_corrupt_copy_stops_the_run_and_is_not_put_in_place(
            self, card, library, corrupting):
        before = snapshot(card)
        with pytest.raises(IntegrityError):
            import_media(card, library)

        assert not (library / "2024-03-05/IMG_0002.JPG").exists()
        assert not list(library.rglob("*.part"))
        assert snapshot(card) == before

    def test_an_aborted_run_is_still_documented(self, card, library, corrupting):
        with pytest.raises(IntegrityError):
            import_media(card, library)
        run = next(d for d in (library / IMPORT_LOG_DIR).iterdir() if d.is_dir())
        summary = json.loads((run / "summary.json").read_text())
        assert summary["aborted"] is True and "IMG_0002" in summary["error"]
        rows = list(csv.DictReader(open(run / "copy_log.csv", newline="")))
        assert rows[-1]["status"] == "hash-mismatch"

    def test_files_copied_before_the_failure_are_kept_and_not_reimported(
            self, card, library, corrupting, monkeypatch):
        with pytest.raises(IntegrityError):
            import_media(card, library)
        monkeypatch.undo()
        result = import_media(card, library)
        assert (library / "2024-03-05/IMG_0002.JPG").exists()
        assert result["copied"] == 2          # the one that failed + the one after
        assert result["skipped_duplicates"] == 1


# ── Audit log ─────────────────────────────────────────────────────────────────

class TestAuditLog:
    def test_a_run_writes_manifest_log_and_summary(self, card, library):
        result = import_media(card, library)
        run = library / IMPORT_LOG_DIR / result["run"]
        assert {p.name for p in run.iterdir()} == {
            "scan_manifest.csv", "copy_log.csv", "summary.json"}

        scan = list(csv.DictReader(open(run / "scan_manifest.csv", newline="")))
        assert len(scan) == 4                                  # 3 photos + 1 sidecar
        img1 = next(r for r in scan if r["relative_path"].endswith("IMG_0001.JPG"))
        src = card / "DCIM/100CANON/IMG_0001.JPG"
        assert img1["sha256"] == hashlib.sha256(src.read_bytes()).hexdigest()
        assert img1["date_source"] == "exif" and img1["status"] == "new"

        log = list(csv.DictReader(open(run / "copy_log.csv", newline="")))
        assert [r["status"] for r in log] == ["copied"] * 4
        assert all(r["destination"] for r in log)

        summary = json.loads((run / "summary.json").read_text())
        assert summary["copied"] == 3 and summary["aborted"] is False
        assert summary["algorithm"] == "sha256" and summary["source"] == str(card)

    def test_duplicates_are_logged_as_skipped(self, card, library):
        import_media(card, library)
        result = import_media(card, library)
        log = list(csv.DictReader(open(
            library / IMPORT_LOG_DIR / result["run"] / "copy_log.csv", newline="")))
        assert {r["status"] for r in log} == {"skipped-duplicate", "skipped-image-duplicate"}

    def test_every_run_gets_its_own_folder(self, card, library):
        a = import_media(card, library)["run"]
        b = import_media(card, library)["run"]
        assert a != b and len(list((library / IMPORT_LOG_DIR).glob("20*"))) == 2

    def test_the_log_folder_is_not_mistaken_for_library_photos(self, card, library):
        import_media(card, library)
        index = LibraryIndex(library).refresh()
        assert len(index) == 3


# ── Library index cache ───────────────────────────────────────────────────────

class TestLibraryIndex:
    def test_cache_means_unchanged_files_are_not_rehashed(
            self, card, library, monkeypatch):
        import_media(card, library)
        assert (library / IMPORT_LOG_DIR / "hash_index.json").exists()
        calls = []
        real = importer.sha256_file
        monkeypatch.setattr(importer, "sha256_file",
                            lambda p: calls.append(p) or real(p))
        LibraryIndex(library).refresh()
        assert calls == []

    def test_a_changed_file_is_rehashed(self, card, library, monkeypatch):
        import_media(card, library)
        target = library / "2024-03-06/IMG_0003.JPG"
        target.write_bytes(b"replaced content")
        os.utime(target, (D(2025, 1, 1).timestamp(),) * 2)
        calls = []
        real = importer.sha256_file
        monkeypatch.setattr(importer, "sha256_file",
                            lambda p: calls.append(p.name) or real(p))
        LibraryIndex(library).refresh()
        assert calls == ["IMG_0003.JPG"]

    def test_a_corrupt_index_file_is_ignored(self, card, library):
        import_media(card, library)
        (library / IMPORT_LOG_DIR / "hash_index.json").write_text("{not json")
        again = import_media(card, library)
        assert again["copied"] == 0 and again["skipped_duplicates"] == 3


# ── Backup ────────────────────────────────────────────────────────────────────

class TestBackup:
    def test_backup_keeps_the_cards_own_structure(self, card, library, tmp_path):
        backup = tmp_path / "backup"
        result = import_media(card, library, backup=backup)
        assert result["backed_up"] == 4
        for rel in ("DCIM/100CANON/IMG_0001.JPG", "DCIM/100CANON/IMG_0001.xmp",
                    "DCIM/100CANON/IMG_0002.JPG", "DCIM/101CANON/IMG_0003.JPG"):
            assert (backup / rel).read_bytes() == (card / rel).read_bytes()

    def test_backup_includes_files_skipped_as_duplicates(self, card, library, tmp_path):
        import_media(card, library)
        backup = tmp_path / "backup"
        import_media(card, library, backup=backup)
        assert (backup / "DCIM/100CANON/IMG_0001.JPG").exists()

    def test_backup_never_overwrites_a_different_file(self, card, library, tmp_path):
        backup = tmp_path / "backup"
        (backup / "DCIM/100CANON").mkdir(parents=True)
        (backup / "DCIM/100CANON/IMG_0001.JPG").write_bytes(b"someone else's")
        import_media(card, library, backup=backup)
        assert (backup / "DCIM/100CANON/IMG_0001.JPG").read_bytes() == b"someone else's"
        assert (backup / "DCIM/100CANON/IMG_0001_1.JPG").exists()

    def test_backup_inside_the_source_or_library_is_refused(self, card, library):
        for bad in (card / "backup", library / "backup"):
            with pytest.raises(importer.ImportUsageError):
                import_media(card, library, backup=bad)

    def test_a_corrupt_backup_copy_also_stops_the_run(self, card, library, tmp_path,
                                                      monkeypatch):
        from fixxer import delivery
        real = delivery.shutil.copy2

        def corrupt(src, dst, *a, **k):
            real(src, dst, *a, **k)
            if "backup" in str(dst):
                with open(dst, "r+b") as f:
                    f.seek(3)
                    f.write(b"\xff\xff")
        monkeypatch.setattr(delivery.shutil, "copy2", corrupt)
        with pytest.raises(IntegrityError):
            import_media(card, library, backup=tmp_path / "backup")
        assert not list((tmp_path / "backup").rglob("*.JPG"))


# ── Card detection ────────────────────────────────────────────────────────────

class TestFindCards:
    def test_volumes_with_a_dcim_folder_are_cards(self, tmp_path):
        (tmp_path / "EOS/DCIM").mkdir(parents=True)
        (tmp_path / "SONY/dcim").mkdir(parents=True)
        (tmp_path / "Backup/Photos").mkdir(parents=True)
        roots = [tmp_path / "EOS", tmp_path / "SONY", tmp_path / "Backup"]
        assert find_cards(roots) == [tmp_path / "EOS", tmp_path / "SONY"]

    def test_missing_and_duplicate_roots_are_handled(self, tmp_path):
        (tmp_path / "EOS/DCIM").mkdir(parents=True)
        roots = [tmp_path / "EOS", tmp_path / "EOS", tmp_path / "gone"]
        assert find_cards(roots) == [tmp_path / "EOS"]


# ── CLI ───────────────────────────────────────────────────────────────────────

class TestCli:
    def test_import_with_yes_copies_and_reports(self, card, library):
        out = CliRunner().invoke(cli, ["import", str(card), str(library), "--yes"])
        assert out.exit_code == 0, out.output
        assert "3 photos copied" in out.output
        assert "Nothing was deleted from the source" in out.output
        assert (library / "2024-03-05/IMG_0001.JPG").exists()

    def test_dry_run_prints_a_plan_and_writes_nothing(self, card, library):
        out = CliRunner().invoke(cli, ["import", str(card), str(library), "--dry-run"])
        assert out.exit_code == 0, out.output
        assert "3 new" in out.output and "DRY RUN" in out.output
        assert "2024-03-05" in out.output
        assert not library.exists()

    def test_declining_the_confirmation_writes_nothing(self, card, library):
        out = CliRunner().invoke(cli, ["import", str(card), str(library)], input="n\n")
        assert out.exit_code == 0, out.output
        assert "Cancelled" in out.output
        assert not library.exists()

    def test_accepting_the_confirmation_copies(self, card, library):
        out = CliRunner().invoke(cli, ["import", str(card), str(library)], input="y\n")
        assert out.exit_code == 0, out.output
        assert (library / "2024-03-06/IMG_0003.JPG").exists()

    def test_second_run_reports_nothing_new(self, card, library):
        runner = CliRunner()
        runner.invoke(cli, ["import", str(card), str(library), "--yes"])
        out = runner.invoke(cli, ["import", str(card), str(library), "--yes"])
        assert out.exit_code == 0, out.output
        assert "Nothing new to import" in out.output

    def test_delete_options_do_not_exist(self, card, library):
        for flag in ("--delete-source", "--delete", "--move"):
            out = CliRunner().invoke(cli, ["import", str(card), str(library), flag])
            assert out.exit_code == 2 and "No such option" in out.output
        assert (card / "DCIM/100CANON/IMG_0001.JPG").exists()

    def test_bad_folder_format_is_a_usage_error(self, card, library):
        out = CliRunner().invoke(cli, ["import", str(card), str(library),
                                       "--folder-format", "../%Y"])
        assert out.exit_code == 2 and not library.exists()

    def test_destination_inside_source_is_a_usage_error(self, card):
        out = CliRunner().invoke(cli, ["import", str(card), str(card / "lib"), "--yes"])
        assert out.exit_code == 2

    def test_missing_arguments_are_a_usage_error(self, card):
        out = CliRunner().invoke(cli, ["import", str(card)])
        assert out.exit_code == 2 and "DESTINATION" in out.output

    def test_empty_source_exits_with_a_message(self, tmp_path, library):
        (tmp_path / "empty").mkdir()
        out = CliRunner().invoke(cli, ["import", str(tmp_path / "empty"), str(library)])
        assert out.exit_code == 1 and "No supported photos" in out.output

    def test_list_cards(self, tmp_path, monkeypatch):
        monkeypatch.setattr(importer, "find_cards", lambda roots=None: [tmp_path / "EOS"])
        out = CliRunner().invoke(cli, ["import", "--list-cards"])
        assert out.exit_code == 0 and "EOS" in out.output

    def test_list_cards_when_none(self, monkeypatch):
        monkeypatch.setattr(importer, "find_cards", lambda roots=None: [])
        out = CliRunner().invoke(cli, ["import", "--list-cards"])
        assert out.exit_code == 0 and "No camera cards found" in out.output

    def test_integrity_failure_exits_2_and_leaves_the_card_alone(
            self, card, library, monkeypatch):
        from fixxer import delivery
        real = delivery.shutil.copy2

        def corrupt(src, dst, *a, **k):
            real(src, dst, *a, **k)
            with open(dst, "r+b") as f:
                f.write(b"\x00\x00\x00\x00")
        monkeypatch.setattr(delivery.shutil, "copy2", corrupt)

        before = snapshot(card)
        out = CliRunner().invoke(cli, ["import", str(card), str(library), "--yes"])
        assert out.exit_code == 2
        assert "STOPPED" in out.output
        assert snapshot(card) == before

    def test_backup_flag(self, card, library, tmp_path):
        out = CliRunner().invoke(cli, ["import", str(card), str(library), "--yes",
                                       "--backup", str(tmp_path / "bk")])
        assert out.exit_code == 0, out.output
        assert "4 backed up" in out.output
        assert (tmp_path / "bk/DCIM/101CANON/IMG_0003.JPG").exists()
