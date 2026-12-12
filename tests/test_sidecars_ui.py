"""tests/test_sidecars_ui.py — the review UI honours sidecar protection."""

from fixxer.selection import run_selection

FOREIGN = '<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Adobe XMP Core"/>'


def test_ui_export_leaves_foreign_sidecars_alone_and_says_so(make_project):
    from fixxer.ui.server import create_app

    specs = [{"name": f"IMG_{i}.jpg", "composite": 0.9 - i * 0.1, "group": i}
             for i in range(3)]
    db, folder = make_project(specs)
    run_selection(db, target_count=3)
    (folder / "IMG_0.xmp").write_text(FOREIGN, encoding="utf-8")

    client = create_app(folder).test_client()
    data = client.post("/api/export").get_json()

    assert data["protected"] == 1 and data["written"] == 2
    assert (folder / "IMG_0.xmp").read_text(encoding="utf-8") == FOREIGN


def test_ui_script_reports_protected_count(make_project):
    from fixxer.ui.server import create_app

    db, folder = make_project([{"name": "a.jpg", "composite": 0.9, "group": 0}])
    html = create_app(folder).test_client().get("/").get_data(as_text=True)
    assert "left untouched" in html
