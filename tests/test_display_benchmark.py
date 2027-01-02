"""Check the external display sampler without an X server or physical input."""

import pytest

from script.rust.benchmark_display import (
    PaintLog,
    changes,
    check_encoder,
    check_routes,
    first_change_timing,
    marker,
    percentile95,
    sweep_stats,
    timing_summary,
)


def test_marker_requires_both_guards_and_uses_little_endian_frame_numbers():
    def cells(value):
        return [255 if value & (1 << i) else 0 for i in range(48)]

    valid = (0x5A << 40) | (0x8105FEA4 << 8) | 0xA5
    assert marker(cells(valid)) == 0x8105FEA4
    assert marker(cells(valid ^ 1)) is None
    assert marker(cells(valid ^ (1 << 47))) is None
    assert marker(cells(0)) is None


def test_partial_paint_is_not_visible_until_the_record_is_complete(tmp_path):
    trace = tmp_path / "trace"
    trace.write_bytes(b"input revision=1 kind=edit\npaint frame=2 revision=1 ex")
    log = PaintLog(trace)
    assert log.lookup(2) is None
    with trace.open("ab") as f:
        f.write(b"act=false\npaint frame=3 revision=1 exact=true\n")
    assert log.lookup(3)["exact"] == "true"
    assert log.lookup(2)["exact"] == "false"
    assert log.lookup(4) is None


def test_only_photo_changes_count_and_superseded_inputs_are_separate():
    trace = """unmatched revision=5 reason=superseded
input revision=10 kind=edit
paint frame=11 revision=10 exact=false
unmatched revision=10 reason=superseded
input revision=12 kind=edit
paint frame=13 revision=12 exact=true
input revision=14 kind=edit
paint frame=15 revision=14 exact=false
paint frame=16 revision=14 exact=true
"""
    events = [
        {"ms": 0, "rgb": [1]},
        {"ms": 10, "rgb": [1], "revision": "10", "exact": "false"},
        {"ms": 200, "rgb": [2], "revision": "14", "exact": "false"},
        {"ms": 1050, "rgb": [3], "revision": "14", "exact": "false"},
        {"ms": 1300, "rgb": [3], "revision": "14", "exact": "true"},
    ]
    assert changes(events) == [200, 1050]
    stats = sweep_stats(events, [0, 996], 1200, trace)
    assert stats["changes_in_first_second"] == 1
    assert stats["exact_changes_in_first_second"] == 0
    assert stats["first_change_ms"] == 200
    assert stats["worst_gap_ms"] == 800
    assert stats["edits"] == 3
    assert stats["superseded"] == stats["without_exact_paint"] == 1
    assert stats["exact_paint_not_captured"] == 1
    assert stats["settle_ms"] == 100
    assert stats["changed_before_release"] and stats["on_time"]


def test_exact_changes_must_show_new_pixels_for_a_sweep_edit_in_the_first_second():
    events = [
        {"ms": 0, "rgb": [0]},
        {"ms": 5, "rgb": [1], "revision": "6", "exact": "true"},
        {"ms": 20, "rgb": [2], "revision": "8", "exact": "false"},
        {"ms": 40, "rgb": [2], "revision": "8", "exact": "true"},
        {"ms": 1000, "rgb": [3], "revision": "9", "exact": "true"},
        {"ms": 1001, "rgb": [4], "revision": "10", "exact": "true"},
    ]
    trace = "".join(f"input revision={i} kind=edit\n" for i in (8, 9, 10))
    stats = sweep_stats(events, [0, 996], 1200, trace)
    assert stats["changes_in_first_second"] == 3
    assert stats["exact_changes_in_first_second"] == 1


def test_late_input_and_changes_only_after_release_cannot_pass():
    events = [
        {"ms": 0, "rgb": [1]},
        {"ms": 1201, "rgb": [2], "revision": "8", "exact": "true"},
    ]
    stats = sweep_stats(events, [0, 1002], 1200, "")
    assert not stats["on_time"]
    assert not stats["changed_before_release"]
    assert stats["changes_in_first_second"] == 0
    assert stats["worst_gap_ms"] == 1000
    assert percentile95(list(range(100, 0, -1))) == 95


def test_cross_process_clock_splits_the_observed_interval_and_checks_order():
    edit = {"mono_us": "1010200", "revision": "5"}
    frame = {"mono_us": "1022700", "revision": "5", "ms": 30.012}
    timing = first_change_timing(1, edit, frame)
    assert timing == {
        "injected_mono_us": 1000000,
        "injection_to_edit_ms": 10.2,
        "edit_to_paint_ms": 12.5,
        "paint_to_sample_ms": 7.312,
    }
    step = {"timing": timing}
    assert timing_summary([step])["paint_to_sample_ms"] == {
        "median": 7.312,
        "p95": 7.312,
    }
    assert timing_summary([{"timing": None}]) is None
    with pytest.raises(RuntimeError, match="missing"):
        timing_summary([step, {"timing": None}])
    assert first_change_timing(1, {}, {}) is None
    with pytest.raises(RuntimeError, match="partial"):
        first_change_timing(1, {}, frame)
    with pytest.raises(RuntimeError, match="mismatched"):
        first_change_timing(1, edit, dict(frame, revision="6"))
    for stamp in ["1010199", "1030013"]:
        with pytest.raises(RuntimeError, match="unordered"):
            first_change_timing(1, edit, dict(frame, mono_us=stamp))
    with pytest.raises(RuntimeError, match="unordered"):
        first_change_timing(1.1, edit, frame)


def test_incomplete_worker_trace_cannot_prove_zero_decodes():
    from script.rust.benchmark_display import worker_stats

    log = """preview id=7 resident=true launched=false
stages id=9 decoded=false
preview id=9 resident=true launched=false
"""
    assert worker_stats(log)["missing_stages"] == 1
    stats = worker_stats(log + "stages id=7 decoded=true\n")
    assert stats["missing_stages"] == 0
    assert stats["repeat_decodes"] == 1
    assert stats["resident"] == 2


def test_encoder_check_requires_actual_counts_by_request_including_odd_sizes():
    workers = "preview id=1 bytes=63\npreview id=2 bytes=57\n"
    stages = "stages id=2 vector_pixels=8\nstages id=1 vector_pixels=16\n"
    check_encoder(workers + stages, "vector")
    scalar = "stages id=1 vector_pixels=0\nstages id=2 vector_pixels=0\n"
    check_encoder(workers + scalar, "scalar")
    for invalid in [scalar, stages.replace("16", "0"), stages + stages, ""]:
        with pytest.raises(RuntimeError):
            check_encoder(workers + invalid, "vector")
    for invalid in [stages, "stages id=1\nstages id=2\n", ""]:
        with pytest.raises(RuntimeError):
            check_encoder(workers + invalid, "scalar")


def test_requested_preview_routes_cannot_silently_fall_back():
    gpu = {"source": "gpu-confirmed", "edge": "800", "exact": "true"}
    cpu = {"source": "cpu", "edge": "1600", "exact": "true"}
    report = {
        "steps": [],
        "sweep": {"events": [gpu, cpu]},
        "gpu_requested": True,
        "shared_requested": False,
        "transfers": 2,
        "shared": 0,
    }
    check_routes(report)
    report["sweep"]["events"] = [gpu, dict(cpu, edge="800"), cpu]
    with pytest.raises(RuntimeError, match="gpu-confirmed"):
        check_routes(report)
    report["sweep"]["events"] = [gpu, cpu]
    report["steps"] = [{"events": [gpu, cpu]}]
    with pytest.raises(RuntimeError, match="gpu-confirmed"):
        check_routes(report)
    report["steps"] = []
    report["sweep"]["events"] = [cpu, cpu]
    with pytest.raises(RuntimeError, match="gpu-confirmed"):
        check_routes(report)
    report.update(gpu_requested=False, shared_requested=True)
    for count in [0, 1]:
        report["shared"] = count
        with pytest.raises(RuntimeError, match="every RGB transfer"):
            check_routes(report)
    report["shared"] = 2
    check_routes(report)
