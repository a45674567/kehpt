"""
tests/test_sidecars.py — Sidecar protection in `fixxer export`.

A .xmp that Fixxer did not write (e.g. a Lightroom sidecar holding develop
settings) must never be overwritten by default. With --overwrite-sidecars it
is replaced, but only after a verified backup exists.
"""

from click.testing import CliRunner

from fixxer.cli import cli
from fixxer.export import (
    export_selections,
    is_fixxer_sidecar,
    write_sidecar,
    write_xmp_sidecar,
    WRITTEN,
    PROTECTED,
)
from fixxer.selection import run_selection

LIGHTROOM_XMP = (
    '<?xpacket begin="\ufeff" id="W5M0MpCehiHzreSzNTczkc9d"?>\n'
    '<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Adobe XMP Core 7.0">\n'
    ' <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">\n'
    '  <rdf:Description rdf:about="" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"\n'
    '   crs:Exposure2012="+0.85"/>\n'
    ' </rdf:RDF>\n'
    '</x:xmpmeta>\n'
    '<?xpacket end="w"?>'
)


def _project(make_project, n=3):
    specs = [{"name": f"IMG_{i}.jpg", "composite": 0.9 - i * 0.1, "group": i}
             for i in range(n)]
    db, folder = make_project(specs)
    run_selection(db, target_count=n)
    return db, folder


class TestDetection:
    def test_fixxer_written_sidecar_is_recognised(self, tmp_path):
        img = tmp_path / "a.jpg"
        img.write_bytes(b"x")
        status, path = write_sidecar(str(img), 4, "green", "pick")
        assert status == WRITTEN
        assert is_fixxer_sidecar(path)

    def test_lightroom_sidecar_is_foreign(self, tmp_path):
        xmp = tmp_path / "a.xmp"
        xmp.write_text(LIGHTROOM_XMP, encoding="utf-8")
        assert not is_fixxer_sidecar(xmp)

    def test_unreadable_or_garbage_counts_as_foreign(self, tmp_path):
        garbage = tmp_path / "b.xmp"
        garbage.write_bytes(b"\xff\xfe\x00not xml at all")
        assert not is_fixxer_sidecar(garbage)
        assert not is_fixxer_sidecar(tmp_path / "missing.xmp")


class TestProtectionByDefault:
    def test_foreign_sidecar_left_byte_identical(self, make_project):
        db, folder = _project(make_project)
        target = folder / "IMG_0.xmp"
        target.write_text(LIGHTROOM_XMP, encoding="utf-8")
        before = target.read_bytes()

        result = export_selections(db)

        assert target.read_bytes() == before
        assert result["protected"] == 1
        assert result["written"] == 2
        assert result["failed"] == 0
        assert result["backed_up"] == 0
        assert not list(folder.glob("*.fixxer-bak*"))

    def test_other_images_still_get_sidecars(self, make_project):
        db, folder = _project(make_project)
        (folder / "IMG_0.xmp").write_text(LIGHTROOM_XMP, encoding="utf-8")
        export_selections(db)
        assert is_fixxer_sidecar(folder / "IMG_1.xmp")
        assert is_fixxer_sidecar(folder / "IMG_2.xmp")

    def test_rerunning_export_refreshes_our_own_sidecars(self, make_project):
        db, folder = _project(make_project)
        export_selections(db)
        first = (folder / "IMG_1.xmp").read_text(encoding="utf-8")

        # The photographer changes a decision in the review UI, then re-exports.
        db.conn.execute(
            "UPDATE selections SET star = 1 WHERE image_id = "
            "(SELECT id FROM images WHERE filename = 'IMG_1.jpg')")
        db.conn.commit()
        result = export_selections(db)

        assert result["protected"] == 0
        assert result["written"] == 3
        assert (folder / "IMG_1.xmp").read_text(encoding="utf-8") != first

    def test_write_xmp_sidecar_wrapper_returns_none_when_protected(self, tmp_path):
        img = tmp_path / "a.jpg"
        img.write_bytes(b"x")
        (tmp_path / "a.xmp").write_text(LIGHTROOM_XMP, encoding="utf-8")
        assert write_xmp_sidecar(str(img), 3, "green", "pick") is None
        status, _ = write_sidecar(str(img), 3, "green", "pick")
        assert status == PROTECTED

    def test_dry_run_reports_protection_and_writes_nothing(self, make_project):
        db, folder = _project(make_project)
        (folder / "IMG_0.xmp").write_text(LIGHTROOM_XMP, encoding="utf-8")
        result = export_selections(db, dry_run=True)
        assert result["protected"] == 1
        assert result["written"] == 2
        assert not (folder / "IMG_1.xmp").exists()


class TestOverwriteWithBackup:
    def test_overwrite_backs_up_original_first(self, make_project):
        db, folder = _project(make_project)
        target = folder / "IMG_0.xmp"
        target.write_text(LIGHTROOM_XMP, encoding="utf-8")
        original = target.read_bytes()

        result = export_selections(db, overwrite_sidecars=True)

        assert result["protected"] == 0
        assert result["backed_up"] == 1
        assert result["written"] == 3
        assert is_fixxer_sidecar(target)
        backup = folder / "IMG_0.xmp.fixxer-bak"
        assert backup.read_bytes() == original

    def test_backups_are_never_overwritten(self, make_project):
        db, folder = _project(make_project)
        target = folder / "IMG_0.xmp"

        target.write_text(LIGHTROOM_XMP, encoding="utf-8")
        export_selections(db, overwrite_sidecars=True)

        second = LIGHTROOM_XMP.replace("+0.85", "-1.20")
        target.write_text(second, encoding="utf-8")
        export_selections(db, overwrite_sidecars=True)

        first_bak = folder / "IMG_0.xmp.fixxer-bak"
        second_bak = folder / "IMG_0.xmp.fixxer-bak.1"
        assert "+0.85" in first_bak.read_text(encoding="utf-8")
        assert "-1.20" in second_bak.read_text(encoding="utf-8")

    def test_overwriting_our_own_sidecar_makes_no_backup(self, make_project):
        db, folder = _project(make_project)
        export_selections(db)
        result = export_selections(db, overwrite_sidecars=True)
        assert result["backed_up"] == 0
        assert not list(folder.glob("*.fixxer-bak*"))


class TestSafeWrites:
    def test_failed_validation_never_replaces_existing_sidecar(
            self, tmp_path, monkeypatch):
        from fixxer import export

        img = tmp_path / "a.jpg"
        img.write_bytes(b"x")
        xmp = tmp_path / "a.xmp"
        xmp.write_text(LIGHTROOM_XMP, encoding="utf-8")
        before = xmp.read_bytes()

        monkeypatch.setattr(export, "_validate_xmp",
                            lambda p: (False, "forced failure"))
        status, path = write_sidecar(str(img), 3, "green", "pick",
                                     overwrite_sidecars=True)

        assert path is None
        assert status == export.FAILED
        assert xmp.read_bytes() == before
        assert not list(tmp_path.glob("*.part"))

    def test_no_temp_files_left_behind(self, make_project):
        db, folder = _project(make_project)
        export_selections(db)
        assert not list(folder.glob("*.part"))

    def test_dry_run_with_missing_confidence_does_not_crash(self, make_project):
        db, folder = _project(make_project)
        db.conn.execute("UPDATE selections SET ai_confidence = NULL")
        db.conn.commit()
        result = export_selections(db, dry_run=True)
        assert result["written"] == 3


class TestCli:
    def _cull_ready(self, make_project):
        db, folder = _project(make_project)
        return folder

    def test_export_cli_protects_by_default(self, make_project):
        folder = self._cull_ready(make_project)
        target = folder / "IMG_0.xmp"
        target.write_text(LIGHTROOM_XMP, encoding="utf-8")
        before = target.read_bytes()

        out = CliRunner().invoke(cli, ["export", str(folder), "--no-csv"])

        assert out.exit_code == 0, out.output
        assert target.read_bytes() == before
        assert "left untouched" in out.output
        assert "--overwrite-sidecars" in out.output

    def test_export_cli_overwrite_flag_backs_up(self, make_project):
        folder = self._cull_ready(make_project)
        target = folder / "IMG_0.xmp"
        target.write_text(LIGHTROOM_XMP, encoding="utf-8")
        original = target.read_bytes()

        out = CliRunner().invoke(
            cli, ["export", str(folder), "--no-csv", "--overwrite-sidecars"])

        assert out.exit_code == 0, out.output
        assert (folder / "IMG_0.xmp.fixxer-bak").read_bytes() == original
        assert "replaced" in out.output
