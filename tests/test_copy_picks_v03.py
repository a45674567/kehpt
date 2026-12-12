"""
tests/test_copy_picks_v03.py — copy-picks: scene folders, rename templates,
Maybe frames, and sidecars that follow their image.

Everything here concerns the COPIES. Originals are never renamed or moved.
"""

import json
import time

import pytest
from click.testing import CliRunner

from fixxer.cli import cli
from fixxer.delivery import (
    MANIFEST_NAME, assign_scenes, deliver_picks, plan_delivery,
    render_name, validate_template,
)
from fixxer.selection import run_selection

BASE_TS = 1_700_000_000.0   # arbitrary fixed instant


def _set_times(db, times):
    for name, ts in times.items():
        db.conn.execute("UPDATE images SET capture_ts=? WHERE filename=?",
                        (ts, name))
    db.conn.commit()


def _kept_project(make_project, specs=None, times=None, count=None):
    specs = specs or [{"name": f"p{i}.jpg", "composite": 0.9 - i * 0.05,
                       "group": i} for i in range(5)]
    db, folder = make_project(specs)
    if times:
        _set_times(db, times)
    run_selection(db, target_count=count or len(specs), maybe_margin=0)
    return db, folder


FIVE_FRAMES = {            # two scenes with a 300s default gap
    "p0.jpg": BASE_TS,
    "p1.jpg": BASE_TS + 10,
    "p2.jpg": BASE_TS + 20,
    "p3.jpg": BASE_TS + 1000,
    "p4.jpg": BASE_TS + 1010,
}


class TestScenes:
    def test_assign_scenes_splits_on_gap(self):
        from pathlib import Path
        frames = [{"source": Path(n), "capture_ts": t} for n, t in
                  [("a", 0), ("b", 100), ("c", 1000), ("d", 1050)]]
        assign_scenes(frames, scene_gap=300)
        assert [f["scene"] for f in frames] == [1, 1, 2, 2]

    def test_assign_scenes_handles_missing_times(self):
        from pathlib import Path
        frames = [{"source": Path("z"), "capture_ts": None},
                  {"source": Path("a"), "capture_ts": 0},
                  {"source": Path("b"), "capture_ts": 5000}]
        assign_scenes(frames, scene_gap=300)
        by = {f["source"].name: f["scene"] for f in frames}
        assert by["a"] == 1 and by["b"] == 2
        assert by["z"] == 2   # undated frames join the scene before them

    def test_by_scene_creates_scene_folders(self, make_project, tmp_path):
        db, _ = _kept_project(make_project, times=FIVE_FRAMES)
        dest = tmp_path / "out"
        result = deliver_picks(db, dest, by_scene=True)

        assert result["copied"] == 5
        assert sorted(p.name for p in (dest / "Scene_001").iterdir()) == \
            ["p0.jpg", "p1.jpg", "p2.jpg"]
        assert sorted(p.name for p in (dest / "Scene_002").iterdir()) == \
            ["p3.jpg", "p4.jpg"]

    def test_scene_gap_is_adjustable(self, make_project, tmp_path):
        db, _ = _kept_project(make_project, times=FIVE_FRAMES)
        dest = tmp_path / "out"
        deliver_picks(db, dest, by_scene=True, scene_gap=5000)
        assert (dest / "Scene_001").is_dir()
        assert not (dest / "Scene_002").exists()

    def test_tiers_and_scenes_nest_tier_first(self, make_project, tmp_path):
        db, _ = _kept_project(make_project, times=FIVE_FRAMES)
        dest = tmp_path / "out"
        deliver_picks(db, dest, tiers=True, by_scene=True)
        found = {p.relative_to(dest).parts[:2]
                 for p in dest.rglob("*.jpg")}
        assert all(parts[0].startswith("Tier_") and
                   parts[1].startswith("Scene_") for parts in found)

    def test_manifest_records_scene_and_options(self, make_project, tmp_path):
        db, _ = _kept_project(make_project, times=FIVE_FRAMES)
        dest = tmp_path / "out"
        deliver_picks(db, dest, by_scene=True, scene_gap=300)
        manifest = json.loads((dest / MANIFEST_NAME).read_text())
        assert manifest["by_scene"] is True
        assert {e["scene"] for e in manifest["entries"]} == {1, 2}


class TestRename:
    def test_validate_template(self):
        validate_template("{date}_{seq}_{name}")
        for bad in ("", "   ", "{nope}", "a/{name}", "a\\{name}", "{name", "name}"):
            with pytest.raises(ValueError):
                validate_template(bad)

    def test_unknown_token_message_lists_available_tokens(self):
        with pytest.raises(ValueError) as exc:
            validate_template("{colour}")
        assert "{colour}" in str(exc.value) and "{seq}" in str(exc.value)

    def test_render_name_sanitises_values(self):
        out = render_name("{camera}_{name}", {"camera": "Canon EOS/R5: <x>",
                                               "name": "IMG_1"})
        assert "/" not in out and ":" not in out and "<" not in out
        assert out == "Canon_EOS_R5___x__IMG_1"

    def test_rename_uses_capture_order_and_keeps_extension(
            self, make_project, tmp_path):
        times = {"p0.jpg": BASE_TS + 30, "p1.jpg": BASE_TS + 20,
                 "p2.jpg": BASE_TS + 10, "p3.jpg": BASE_TS + 40,
                 "p4.jpg": BASE_TS + 50}
        db, _ = _kept_project(make_project, times=times)
        dest = tmp_path / "out"
        deliver_picks(db, dest, rename="shoot_{seq}_{name}")

        names = sorted(p.name for p in dest.glob("*.jpg"))
        assert names == ["shoot_0001_p2.jpg", "shoot_0002_p1.jpg",
                         "shoot_0003_p0.jpg", "shoot_0004_p3.jpg",
                         "shoot_0005_p4.jpg"]

    def test_date_time_and_scene_tokens(self, make_project, tmp_path):
        db, _ = _kept_project(make_project, times=FIVE_FRAMES)
        dest = tmp_path / "out"
        deliver_picks(db, dest, rename="{date}-{time}_S{scene}_{name}")

        first = time.strftime("%Y%m%d-%H%M%S", time.localtime(BASE_TS))
        assert (dest / f"{first}_S001_p0.jpg").exists()
        last = time.strftime("%Y%m%d-%H%M%S", time.localtime(BASE_TS + 1010))
        assert (dest / f"{last}_S002_p4.jpg").exists()

    def test_camera_star_and_tier_tokens(self, make_project, tmp_path):
        specs = [{"name": "p0.jpg", "composite": 0.9, "group": 0,
                  "camera": "Canon EOS R5"}]
        db, _ = _kept_project(make_project, specs=specs)
        dest = tmp_path / "out"
        deliver_picks(db, dest, rename="{camera}_{star}star_{tier}")
        assert (dest / "Canon_EOS_R5_5star_A.jpg").exists()

    def test_originals_are_never_renamed_or_changed(self, make_project, tmp_path):
        db, folder = _kept_project(make_project)
        before = {p.name: p.read_bytes() for p in folder.glob("p*.jpg")}
        deliver_picks(db, tmp_path / "out", rename="X_{seq}", by_scene=True)
        after = {p.name: p.read_bytes() for p in folder.glob("p*.jpg")}
        assert before == after

    def test_colliding_names_get_a_suffix_not_overwritten(
            self, make_project, tmp_path):
        db, _ = _kept_project(make_project)
        dest = tmp_path / "out"
        result = deliver_picks(db, dest, rename="same")   # all five -> "same"
        names = sorted(p.name for p in dest.glob("*.jpg"))
        assert result["copied"] == 5
        assert names == ["same.jpg", "same_2.jpg", "same_3.jpg",
                         "same_4.jpg", "same_5.jpg"]

    def test_rerun_with_same_template_is_idempotent(self, make_project, tmp_path):
        db, _ = _kept_project(make_project, times=FIVE_FRAMES)
        dest = tmp_path / "out"
        deliver_picks(db, dest, rename="{seq}_{name}", by_scene=True)
        second = deliver_picks(db, dest, rename="{seq}_{name}", by_scene=True)
        assert second["copied"] == 0
        assert second["already_present"] == 5

    def test_invalid_template_stops_before_touching_anything(
            self, make_project, tmp_path):
        db, _ = _kept_project(make_project)
        dest = tmp_path / "out"
        with pytest.raises(ValueError):
            deliver_picks(db, dest, rename="{bogus}")
        assert not dest.exists()

    def test_manifest_keeps_original_name(self, make_project, tmp_path):
        db, _ = _kept_project(make_project)
        dest = tmp_path / "out"
        deliver_picks(db, dest, rename="new_{seq}")
        manifest = json.loads((dest / MANIFEST_NAME).read_text())
        assert manifest["rename"] == "new_{seq}"
        assert {e["original_name"] for e in manifest["entries"]} == \
            {f"p{i}.jpg" for i in range(5)}


class TestSidecarsFollow:
    def _with_sidecars(self, make_project):
        db, folder = _kept_project(make_project, times=FIVE_FRAMES)
        for i in range(5):
            (folder / f"p{i}.xmp").write_text(f"<xmp>{i}</xmp>")
        return db, folder

    def test_sidecar_takes_the_renamed_stem_and_scene_folder(
            self, make_project, tmp_path):
        db, _ = self._with_sidecars(make_project)
        dest = tmp_path / "out"
        deliver_picks(db, dest, rename="{seq}_{name}", by_scene=True)

        assert (dest / "Scene_001" / "0001_p0.jpg").exists()
        assert (dest / "Scene_001" / "0001_p0.xmp").read_text() == "<xmp>0</xmp>"
        assert (dest / "Scene_002" / "0005_p4.xmp").read_text() == "<xmp>4</xmp>"
        assert not list(dest.rglob("p?.xmp"))

    def test_sidecar_follows_a_collision_suffix(self, make_project, tmp_path):
        db, _ = self._with_sidecars(make_project)
        dest = tmp_path / "out"
        dest.mkdir()
        # A different file already sits where p0 would land.
        (dest / "0001_p0.jpg").write_bytes(b"something else entirely")

        deliver_picks(db, dest, rename="{seq}_{name}")

        assert (dest / "0001_p0_1.jpg").exists()
        assert (dest / "0001_p0_1.xmp").read_text() == "<xmp>0</xmp>"

    def test_no_xmp_flag_copies_no_sidecars(self, make_project, tmp_path):
        db, _ = self._with_sidecars(make_project)
        dest = tmp_path / "out"
        deliver_picks(db, dest, rename="{seq}", include_xmp=False)
        assert not list(dest.glob("*.xmp"))

    def test_plan_pairs_each_sidecar_with_its_image(self, make_project, tmp_path):
        db, _ = self._with_sidecars(make_project)
        plan = plan_delivery(db, tmp_path / "out", rename="{seq}_{name}")
        for item in plan:
            if item["kind"] == "sidecar":
                parent = plan[item["parent"]]
                assert parent["kind"] == "image"
                assert item["dest"].stem == parent["dest"].stem
                assert item["dest"].parent == parent["dest"].parent


LADDER = [0.95, 0.90, 0.85, 0.80, 0.78, 0.77, 0.60, 0.50]


def _ladder_project(make_project):
    specs = [{"name": f"f{i}.jpg", "composite": c, "group": i}
             for i, c in enumerate(LADDER)]
    db, folder = make_project(specs)
    run_selection(db, target_count=4)    # f4 and f5 become Maybes
    return db, folder


class TestMaybes:
    def test_maybes_excluded_by_default(self, make_project, tmp_path):
        db, _ = _ladder_project(make_project)
        dest = tmp_path / "out"
        result = deliver_picks(db, dest)
        assert result["copied"] == 4
        assert result["maybes"] == 0
        assert not (dest / "Maybe").exists()

    def test_maybes_go_to_their_own_folder(self, make_project, tmp_path):
        db, _ = _ladder_project(make_project)
        dest = tmp_path / "out"
        result = deliver_picks(db, dest, include_maybes=True)
        assert result["copied"] == 6
        assert result["maybes"] == 2
        assert sorted(p.name for p in (dest / "Maybe").iterdir()) == \
            ["f4.jpg", "f5.jpg"]
        assert sorted(p.name for p in dest.glob("*.jpg")) == \
            ["f0.jpg", "f1.jpg", "f2.jpg", "f3.jpg"]

    def test_maybes_never_land_in_tier_folders(self, make_project, tmp_path):
        db, _ = _ladder_project(make_project)
        dest = tmp_path / "out"
        deliver_picks(db, dest, tiers=True, include_maybes=True)
        assert (dest / "Maybe" / "f4.jpg").exists()
        assert not list(dest.glob("Tier_*/f4.jpg"))

    def test_maybes_with_scenes_and_rename(self, make_project, tmp_path):
        db, folder = _ladder_project(make_project)
        (folder / "f4.xmp").write_text("<xmp>maybe</xmp>")
        dest = tmp_path / "out"
        deliver_picks(db, dest, include_maybes=True, by_scene=True,
                      rename="{tier}_{name}")
        assert (dest / "Maybe" / "Scene_001" / "Maybe_f4.jpg").exists()
        assert (dest / "Maybe" / "Scene_001" / "Maybe_f4.xmp").exists()
        assert (dest / "Scene_001" / "A_f0.jpg").exists()

    def test_human_rejected_maybe_is_not_delivered(self, make_project, tmp_path):
        from fixxer.ui.server import create_app

        db, directory = _ladder_project(make_project)
        image_id = next(r["id"] for r in db.get_selections()
                        if r["filename"] == "f4.jpg")
        create_app(directory).test_client().post(
            f"/api/override/{image_id}", json={"selected": False})
        dest = tmp_path / "out"
        deliver_picks(db, dest, include_maybes=True)
        assert not (dest / "Maybe" / "f4.jpg").exists()
        assert (dest / "Maybe" / "f5.jpg").exists()

    def test_dry_run_lists_maybes_and_writes_nothing(self, make_project, tmp_path):
        db, _ = _ladder_project(make_project)
        dest = tmp_path / "out"
        result = deliver_picks(db, dest, include_maybes=True, dry_run=True)
        assert result["planned"] == 6 and result["maybes"] == 2
        assert not dest.exists()


class TestCli:
    def test_copy_picks_flags_end_to_end(self, make_project, tmp_path):
        db, folder = _ladder_project(make_project)
        dest = tmp_path / "out"
        out = CliRunner().invoke(cli, [
            "copy-picks", str(folder), str(dest),
            "--by-scene", "--maybes", "--rename", "{seq}_{name}"])
        assert out.exit_code == 0, out.output
        assert "6 copied" in out.output
        assert any((dest / "Maybe").rglob("*_f4.jpg"))

    def test_bad_template_is_a_usage_error(self, make_project, tmp_path):
        db, folder = _ladder_project(make_project)
        out = CliRunner().invoke(cli, [
            "copy-picks", str(folder), str(tmp_path / "out"),
            "--rename", "{wrong}"])
        assert out.exit_code == 2
        assert "unknown rename token" in out.output
        assert not (tmp_path / "out").exists()

    def test_bad_scene_gap_is_a_usage_error(self, make_project, tmp_path):
        db, folder = _ladder_project(make_project)
        out = CliRunner().invoke(cli, [
            "copy-picks", str(folder), str(tmp_path / "out"),
            "--scene-gap", "0"])
        assert out.exit_code == 2

    def test_dry_run_reports_maybe_count(self, make_project, tmp_path):
        db, folder = _ladder_project(make_project)
        out = CliRunner().invoke(cli, [
            "copy-picks", str(folder), str(tmp_path / "out"),
            "--maybes", "--dry-run"])
        assert out.exit_code == 0, out.output
        assert "2 Maybe" in out.output
        assert not (tmp_path / "out").exists()
