"""Per-camera clock offsets for burst grouping (`cull --time-offset`)."""

import pytest
from click.testing import CliRunner
from PIL import Image

from fixxer.clustering import (
    cluster_images, cluster_settings, offset_report,
    parse_time_offsets, resolve_offset,
)
from fixxer.cli import cli
from fixxer.pipeline import Pipeline, PipelineConfig


# ── Parsing ───────────────────────────────────────────────────────────────────

class TestParse:
    def test_signed_and_fractional_seconds(self):
        assert parse_time_offsets(["R5=+2.5", "A7=-3600", "Z=0"]) == {
            "R5": 2.5, "A7": -3600.0, "Z": 0.0}

    def test_nothing_given_is_empty(self):
        assert parse_time_offsets(()) == {}
        assert parse_time_offsets(None) == {}

    def test_camera_names_may_contain_equals_and_spaces(self):
        assert parse_time_offsets(["Canon EOS R5 = mark ii=4"]) == {
            "Canon EOS R5 = mark ii": 4.0}

    @pytest.mark.parametrize("bad", [
        "R5", "=3", "R5=", "R5=abc", "R5=nan", "R5=inf", "R5=-inf", "  =2"])
    def test_malformed_specs_are_rejected(self, bad):
        with pytest.raises(ValueError):
            parse_time_offsets([bad])

    def test_the_same_camera_twice_is_rejected_whatever_the_case(self):
        with pytest.raises(ValueError, match="more than once"):
            parse_time_offsets(["R5=1", "r5=2"])


# ── Matching a camera to an offset ────────────────────────────────────────────

class TestResolve:
    def test_whole_name_and_partial_match_ignore_case(self):
        off = {"r5": 2.0}
        assert resolve_offset("Canon EOS R5", off) == 2.0
        assert resolve_offset("R5", off) == 2.0

    def test_no_match_no_camera_no_offsets_all_mean_zero(self):
        assert resolve_offset("Nikon Z6", {"R5": 2.0}) == 0.0
        assert resolve_offset(None, {"R5": 2.0}) == 0.0
        assert resolve_offset("", {"R5": 2.0}) == 0.0
        assert resolve_offset("Canon EOS R5", {}) == 0.0

    def test_a_whole_name_match_beats_a_partial_one(self):
        off = {"EOS R5": 1.0, "EOS R5 C": 9.0}
        assert resolve_offset("EOS R5", off) == 1.0
        assert resolve_offset("EOS R5 C", off) == 9.0

    def test_two_partial_matches_are_ambiguous_not_guessed(self):
        with pytest.raises(ValueError, match="more than one"):
            resolve_offset("Canon EOS R5 C", {"R5": 1.0, "EOS": 2.0})


class TestReport:
    ROWS = [{"camera": "Canon EOS R5"}, {"camera": "Canon EOS R5"},
            {"camera": "Sony A7"}, {"camera": None}]

    def test_counts_frames_per_offset_and_flags_unmatched_keys(self):
        applied, unmatched = offset_report(self.ROWS, {"R5": 1.0, "Fuji": 2.0})
        assert applied == {"R5": 2, "Fuji": 0}
        assert unmatched == ["Fuji"]


class TestSettingsFingerprint:
    def test_case_and_order_do_not_change_it(self):
        a = cluster_settings(12, 3.0, {"R5": 1.0, "A7": 2.0})
        b = cluster_settings(12, 3.0, {"a7": 2.0, "r5": 1.0})
        assert a == b

    def test_each_input_changes_it(self):
        base = cluster_settings(12, 3.0, {"R5": 1.0})
        assert cluster_settings(10, 3.0, {"R5": 1.0}) != base
        assert cluster_settings(12, 5.0, {"R5": 1.0}) != base
        assert cluster_settings(12, 3.0, {"R5": 1.5}) != base
        assert cluster_settings(12, 3.0, {}) != base


# ── Grouping behaviour ────────────────────────────────────────────────────────

@pytest.fixture
def preview(tmp_path):
    """One shared preview file: every frame is visually identical, so only
    time decides grouping."""
    path = tmp_path / "p.jpg"
    Image.linear_gradient("L").resize((64, 64)).save(path)
    return str(path)


def frames(preview, spec):
    """spec: [(id, camera, ts)] -> rows shaped like the images table."""
    return [{"id": i, "camera": cam, "capture_ts": ts, "preview_path": preview}
            for i, cam, ts in spec]


def groups_of(result):
    return sorted(sorted(m["image_id"] for m in g) for g in result.values())


class TestGrouping:
    # Camera B's clock runs 10 s fast, so one moment is stamped 1000 / 1010.
    SPEC = [(1, "A", 1000.0), (2, "A", 1001.0),
            (3, "B", 1010.0), (4, "B", 1011.0)]

    def test_without_an_offset_the_two_bodies_never_meet(self, preview):
        res = cluster_images(frames(preview, self.SPEC))
        assert groups_of(res) == [[1, 2], [3, 4]]

    def test_an_offset_pulls_the_other_bodys_frames_into_the_burst(self, preview):
        res = cluster_images(frames(preview, self.SPEC), time_offsets={"B": -10.0})
        assert groups_of(res) == [[1, 2, 3, 4]]

    def test_the_sign_matters(self, preview):
        res = cluster_images(frames(preview, self.SPEC), time_offsets={"B": +10.0})
        assert groups_of(res) == [[1, 2], [3, 4]]

    def test_the_window_edge_is_inclusive(self, preview):
        spec = [(1, "A", 1000.0), (2, "B", 1005.0)]
        near = cluster_images(frames(preview, spec), timestamp_window=3.0,
                              time_offsets={"B": -2.0})          # gap 3.0
        far = cluster_images(frames(preview, spec), timestamp_window=3.0,
                             time_offsets={"B": -1.9})           # gap 3.1
        assert groups_of(near) == [[1, 2]]
        assert groups_of(far) == [[1], [2]]

    def test_an_offset_can_reorder_frames_and_the_chain_still_holds(self, preview):
        # Stamped order is A1, A3, B2; shifted order is B2, A1, A3.
        spec = [(1, "A", 1000.0), (2, "B", 1010.0), (3, "A", 1002.0)]
        assert groups_of(cluster_images(frames(preview, spec))) == [[1, 3], [2]]
        res = cluster_images(frames(preview, spec), time_offsets={"B": -11.0})
        assert groups_of(res) == [[1, 2, 3]]

    def test_offsets_do_not_bridge_frames_that_are_genuinely_far_apart(self, preview):
        spec = [(1, "A", 1000.0), (2, "B", 5000.0)]
        res = cluster_images(frames(preview, spec), time_offsets={"B": -10.0})
        assert groups_of(res) == [[1], [2]]

    def test_the_input_timestamps_are_never_modified(self, preview):
        rows = frames(preview, self.SPEC)
        cluster_images(rows, time_offsets={"B": -10.0})
        assert [r["capture_ts"] for r in rows] == [1000.0, 1001.0, 1010.0, 1011.0]

    def test_frames_without_a_camera_or_time_are_unaffected(self, preview):
        spec = [(1, None, 1000.0), (2, "B", 1001.0), (3, "B", None)]
        res = cluster_images(frames(preview, spec), time_offsets={"B": -0.5})
        assert groups_of(res) == [[1, 2], [3]]

    def test_rows_with_no_camera_field_still_cluster(self, preview):
        rows = [{"id": 1, "capture_ts": 1.0, "preview_path": preview},
                {"id": 2, "capture_ts": 2.0, "preview_path": preview}]
        assert groups_of(cluster_images(rows)) == [[1, 2]]
        assert groups_of(cluster_images(rows, time_offsets={"B": 5.0})) == [[1, 2]]


# ── Pipeline: the cluster stage rebuilds when settings change ────────────────

@pytest.fixture
def pipe(tmp_path, preview):
    """A project with two bodies, 10 s apart, plus a helper to run clustering."""
    def build(**cfg):
        p = Pipeline(PipelineConfig(directory=tmp_path, **cfg))
        p.db.connect()
        if p.db.image_count() == 0:
            for i, (cam, ts) in enumerate(
                    [("A", 1000.0), ("A", 1001.0), ("B", 1010.0), ("B", 1011.0)]):
                p.db.upsert_image({
                    "path": str(tmp_path / f"f{i}.jpg"), "filename": f"f{i}.jpg",
                    "ext": ".jpg", "capture_ts": ts, "camera": cam,
                    "preview_path": preview})
        return p
    return build


def n_groups(p):
    return len(p.db.get_groups())


class TestClusterStage:
    def test_offsets_change_the_groups_and_leave_capture_times_alone(self, pipe):
        p = pipe(time_offsets={"B": -10.0})
        p._run_stage("cluster")
        assert n_groups(p) == 1
        stamps = sorted(r["capture_ts"] for r in p.db.get_images())
        assert stamps == [1000.0, 1001.0, 1010.0, 1011.0]

    def test_an_unchanged_rerun_is_skipped(self, pipe):
        p = pipe(time_offsets={"B": -10.0})
        assert p._run_stage("cluster") == (1, 0)
        assert p._run_stage("cluster") == (0, 4)

    def test_adding_an_offset_rebuilds_even_though_the_image_count_is_the_same(self, pipe):
        p = pipe()
        p._run_stage("cluster")
        assert n_groups(p) == 2
        p.config.time_offsets = {"B": -10.0}
        p._run_stage("cluster")
        assert n_groups(p) == 1

    def test_removing_an_offset_rebuilds_back(self, pipe):
        p = pipe(time_offsets={"B": -10.0})
        p._run_stage("cluster")
        p.config.time_offsets = {}
        p._run_stage("cluster")
        assert n_groups(p) == 2

    def test_a_changed_window_or_threshold_now_rebuilds_too(self, pipe):
        p = pipe(timestamp_window=3.0)
        p._run_stage("cluster")
        assert n_groups(p) == 2
        p.config.timestamp_window = 20.0
        p._run_stage("cluster")
        assert n_groups(p) == 1
        p.config.phash_threshold = 11
        assert p._run_stage("cluster")[0] > 0     # ran, not skipped

    def test_a_project_clustered_before_settings_were_recorded_rebuilds_once(self, pipe):
        p = pipe()
        p._run_stage("cluster")
        p.db.conn.execute("DELETE FROM project_meta WHERE key='cluster_settings'")
        p.db.conn.commit()
        assert p._run_stage("cluster")[0] > 0
        assert p._run_stage("cluster") == (0, 4)

    def test_an_unmatched_offset_warns_instead_of_failing(self, pipe, caplog):
        p = pipe(time_offsets={"Fuji": 5.0})
        with caplog.at_level("WARNING", logger="fixxer.pipeline"):
            p._run_stage("cluster")
        assert "Fuji" in caplog.text and n_groups(p) == 2

    def test_an_ambiguous_offset_fails_the_stage_with_a_clear_message(self, pipe):
        p = pipe()
        p.db.conn.execute("UPDATE images SET camera='Canon EOS R5 C' WHERE camera='A'")
        p.db.conn.commit()
        p.config.time_offsets = {"R5": 1.0, "EOS": 2.0}   # both match that body
        with pytest.raises(ValueError, match="more than one"):
            p._run_stage("cluster")


# ── CLI ───────────────────────────────────────────────────────────────────────

class TestCli:
    def test_help_documents_the_option(self):
        out = CliRunner().invoke(cli, ["cull", "--help"]).output
        assert "--time-offset" in out and "CAMERA=SECONDS" in out

    @pytest.mark.parametrize("bad", ["R5", "R5=soon", "=4"])
    def test_a_bad_value_is_a_usage_error_before_any_work_starts(self, tmp_path, bad):
        res = CliRunner().invoke(cli, ["cull", str(tmp_path), "--time-offset", bad])
        assert res.exit_code == 2 and "--time-offset" in res.output
        assert not (tmp_path / ".fixxer").exists()
