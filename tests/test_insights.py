"""tests/test_insights.py — `kehpt insights`: what review corrections say about taste."""

import json

import pytest
from click.testing import CliRunner

from kehpt.cli import cli
from kehpt.db import ProjectDB
from kehpt.insights import analyse, classify, suggest
from kehpt.selection import run_selection
from kehpt.ui.server import create_app


@pytest.fixture
def shoot(make_project):
    """14 frames. The AI keeps p00-p05 (p00-p02 soft, p03-p05 sharp).

    p06-p13 are rejected and soft; p06-p08 are flagged as blinks.
    Returns (client, folder, ids).
    """
    specs = []
    for i in range(14):
        spec = {"name": f"p{i:02d}.jpg", "composite": 0.95 - i * 0.04, "group": i}
        if i < 3:
            spec["sharpness"] = 0.5
        elif i < 6:
            spec["sharpness"] = 0.9
        else:
            spec["sharpness"] = 0.4
        spec["blink"] = i in (6, 7)
        specs.append(spec)
    db, folder = make_project(specs)
    run_selection(db, target_count=6, maybe_margin=0)
    ids = {r["filename"]: r["id"] for r in db.get_selections()}
    return create_app(folder).test_client(), folder, ids


def keep(client, ids, name):
    assert client.post(f"/api/override/{ids[name]}", json={"selected": True}).status_code == 200


def reject(client, ids, name):
    assert client.post(f"/api/override/{ids[name]}", json={"selected": False}).status_code == 200


def run_analysis(folder):
    db = ProjectDB(folder)
    with db.connect():
        return analyse(db)


def overrule_and_rescue(client, ids):
    for n in ("p00.jpg", "p01.jpg", "p02.jpg"):
        reject(client, ids, n)
    for n in ("p06.jpg", "p07.jpg", "p08.jpg"):
        keep(client, ids, n)


def test_ai_setup_keeps_the_top_six(shoot):
    _, folder, _ = shoot
    c = run_analysis(folder)["counts"]
    assert (c["ai_kept"], c["ai_rejected"]) == (6, 8)


def test_no_calls_means_nothing_to_learn(shoot):
    _, folder, _ = shoot
    r = run_analysis(folder)
    assert r["decided"] == 0 and r["agreement_rate"] is None
    assert suggest(r) == []


def test_rescued_and_overruled_are_counted(shoot):
    client, folder, ids = shoot
    overrule_and_rescue(client, ids)
    r = run_analysis(folder)
    assert r["counts"]["rescued"] == 3 and r["counts"]["overruled"] == 3
    assert r["disagreements"] == 6 and r["decided"] == 6
    assert r["agreement_rate"] == 0.0
    assert r["counts"]["ai_kept"] == 3


def test_changing_your_mind_is_not_a_disagreement(shoot):
    client, folder, ids = shoot
    reject(client, ids, "p02.jpg")
    keep(client, ids, "p02.jpg")          # back to the AI's call
    r = run_analysis(folder)
    assert r["counts"]["reverted"] == 1
    assert r["disagreements"] == 0 and r["agreement_rate"] == 1.0


def test_a_repeated_toggle_still_remembers_the_ai_call(shoot):
    client, folder, ids = shoot
    keep(client, ids, "p09.jpg")
    reject(client, ids, "p09.jpg")
    keep(client, ids, "p09.jpg")          # final call differs from the AI's
    r = run_analysis(folder)
    assert r["counts"]["rescued"] == 1 and r["counts"]["reverted"] == 0


def test_rating_a_kept_frame_is_a_confirmation(shoot):
    client, folder, ids = shoot
    client.post(f"/api/rate/{ids['p03.jpg']}", json={"star": 5})
    r = run_analysis(folder)
    assert r["counts"]["confirmed"] == 1 and r["disagreements"] == 0


def test_rating_a_rejected_frame_is_a_rescue_with_a_star_average(shoot):
    client, folder, ids = shoot
    client.post(f"/api/rate/{ids['p10.jpg']}", json={"star": 4})
    client.post(f"/api/rate/{ids['p11.jpg']}", json={"star": 2})
    r = run_analysis(folder)
    assert r["counts"]["rescued"] == 2 and r["avg_stars_rescued"] == 3.0


def test_profiles_compare_groups(shoot):
    client, folder, ids = shoot
    overrule_and_rescue(client, ids)
    p = run_analysis(folder)["profiles"]
    assert p["ai_kept"]["sharpness"] == 0.9
    assert p["rescued"]["sharpness"] == 0.4
    assert p["overruled"]["sharpness"] == 0.5
    assert p["rescued"]["blink_share"] == round(2 / 3, 4)


def test_opposite_pulls_on_one_score_are_reported_as_mixed(shoot):
    client, folder, ids = shoot
    overrule_and_rescue(client, ids)
    text = " ".join(suggest(run_analysis(folder), "general"))
    assert "Mixed signal on sharpness" in text
    assert "lowering the sharpness weight" not in text
    assert "raising the sharpness weight" not in text
    assert "lowering the blink penalty" in text
    assert "0.25" in text                       # the genre's current weight


def test_keeping_soft_frames_suggests_lowering_the_weight(shoot):
    client, folder, ids = shoot
    for n in ("p06.jpg", "p07.jpg", "p08.jpg", "p09.jpg", "p10.jpg"):
        keep(client, ids, n)
    text = " ".join(suggest(run_analysis(folder), "general"))
    assert "lowering the sharpness weight" in text and "0.35" in text


def test_rejecting_soft_frames_suggests_raising_the_weight(shoot):
    client, folder, ids = shoot
    for n in ("p00.jpg", "p01.jpg", "p02.jpg"):
        reject(client, ids, n)
    for n in ("p09.jpg", "p10.jpg"):            # too few rescues to judge
        keep(client, ids, n)
    text = " ".join(suggest(run_analysis(folder), "general"))
    assert "raising the sharpness weight" in text
    assert "lowering" not in text


def test_blink_penalty_is_not_suggested_for_landscape(shoot):
    client, folder, ids = shoot
    overrule_and_rescue(client, ids)
    text = " ".join(suggest(run_analysis(folder), "landscape"))
    assert "blink" not in text


def test_too_few_disagreements_give_no_advice(shoot):
    client, folder, ids = shoot
    for n in ("p06.jpg", "p07.jpg", "p08.jpg", "p09.jpg"):
        keep(client, ids, n)
    r = run_analysis(folder)
    assert r["disagreements"] == 4
    assert suggest(r) == []


def test_analysis_changes_nothing(shoot):
    client, folder, ids = shoot
    overrule_and_rescue(client, ids)

    def snapshot():
        db = ProjectDB(folder)
        with db.connect():
            return ([tuple(r) for r in db.conn.execute("SELECT * FROM selections")],
                    [tuple(r) for r in db.get_corrections()])
    before = snapshot()
    run_analysis(folder)
    CliRunner().invoke(cli, ["insights", str(folder)])
    assert snapshot() == before


def test_classify_unknown_row_is_not_a_correction():
    row = {"selected": 0, "human_override": 0, "ai_first": None}
    assert classify(row) == "ai_rejected"


class TestCli:
    def test_report(self, shoot):
        client, folder, ids = shoot
        overrule_and_rescue(client, ids)
        r = CliRunner().invoke(cli, ["insights", str(folder)])
        assert r.exit_code == 0, r.output
        assert "Agreed with the AI : 0%" in r.output
        assert "rescued" in r.output and "overruled" in r.output
        assert "Suggestions (nothing has been changed" in r.output
        assert "Mixed signal on sharpness" in r.output

    def test_json(self, shoot):
        client, folder, ids = shoot
        overrule_and_rescue(client, ids)
        r = CliRunner().invoke(cli, ["insights", str(folder), "--json"])
        data = json.loads(r.output)
        assert data["genre"] == "general" and data["disagreements"] == 6
        assert data["suggestions"]

    def test_no_calls_yet(self, shoot):
        _, folder, _ = shoot
        r = CliRunner().invoke(cli, ["insights", str(folder)])
        assert r.exit_code == 0 and "haven't made any calls" in r.output

    def test_too_few_calls_say_how_many_are_needed(self, shoot):
        client, folder, ids = shoot
        keep(client, ids, "p06.jpg")
        r = CliRunner().invoke(cli, ["insights", str(folder)])
        assert "need 5, you have 1" in r.output

    def test_no_project(self, tmp_path):
        r = CliRunner().invoke(cli, ["insights", str(tmp_path)])
        assert r.exit_code == 1 and "No Kehpt project found" in r.output
