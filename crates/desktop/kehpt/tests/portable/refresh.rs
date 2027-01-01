//! A drive becomes available while the same shoot has also changed in both apps.
use super::*;

fn start(d: &Path) {
    seed(d);
    // The second drive is offline for the first copy. Its catalog records,
    // virtual copy, develop adjustments and collection already exist.
    Connection::open(d.join("work.lrcat"))
        .unwrap()
        .execute_batch(
            "
        INSERT INTO AgLibraryRootFolder VALUES(11,'Y:/Archive/');
        INSERT INTO AgLibraryFolder VALUES(4,11,'Day 1/');
        UPDATE AgLibraryFile SET folder=4,extension='jpg' WHERE id_local=2;
        INSERT INTO Adobe_images VALUES (8,2,3,1,'Recovered',7);
        INSERT INTO Adobe_imageDevelopSettings VALUES(21,8,'s = { Exposure2012 = 0.75 }');
        INSERT INTO AgLibraryCollectionImage VALUES(8,2);
    ",
        )
        .unwrap();
    let first = invoke(
        d,
        &[
            "migrate",
            "work.lrcat",
            "Project",
            "--root",
            "10=photos",
            "--write",
        ],
        None,
        true,
    );
    assert_eq!(first["missing"].as_array().unwrap().len(), 1);
}
const CHECK: [&str; 4] = ["migrate", "work.lrcat", "Project", "--refresh"];
fn apply(d: &Path, plan: &Value, ok: bool) -> Value {
    invoke(
        d,
        &[
            &CHECK[..],
            &["--write", "--expect", plan["plan"].as_str().unwrap()],
        ]
        .concat(),
        None,
        ok,
    )
}

#[test]
fn offline_photo_returns_with_versions_and_conflicts_are_visible_before_refresh() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    start(d);
    let open = || invoke(d, &["open", "Project"], None, true);
    let mut local = open()["photos"][0].clone();
    local["star"] = json!(5);
    local["settings"]["exposure"] = json!(-0.25);
    invoke(d, &["save", "Project"], Some(&local), true);
    let drive = d.join("reconnected");
    fs::create_dir_all(drive.join("Day 1")).unwrap();
    let original = drive.join("Day 1/absent.jpg");
    image::RgbImage::from_pixel(32, 24, image::Rgb([15, 95, 77]))
        .save(&original)
        .unwrap();
    Connection::open(d.join("work.lrcat"))
        .unwrap()
        .execute_batch(
            "
        UPDATE Adobe_images SET rating=1 WHERE id_local=5;
        UPDATE Adobe_images SET rating=4 WHERE id_local=6;
        INSERT INTO Adobe_images VALUES (9,1,2,0,'Latest',5);
    ",
        )
        .unwrap();
    let before = open();
    let args = [&CHECK[..], &["--root", "11=reconnected"]].concat();
    let plan = invoke(d, &args, None, true);
    let c = &plan["changes"];
    assert_eq!(plan["missing"], json!([]));
    assert_eq!(plan["conflicts"], 1);
    assert_eq!(
        c["newOriginals"],
        json!([{"photo":"Root-11/Day 1/absent.jpg","versions":2}])
    );
    assert_eq!(c["newBytes"], original.metadata().unwrap().len());
    assert_eq!(c["copies"][0]["previousStar"], 5);
    assert_eq!(c["copies"][0]["star"], 1);
    assert_eq!(c["copies"][0]["fields"], json!(["settings", "star"]));
    assert_eq!(c["updates"][0]["version"], "Film");
    assert_eq!(c["updates"][0]["fields"], json!(["star"]));
    assert_eq!(c["additions"][0]["version"], "Latest");
    assert_eq!(open(), before);
    let write = [
        &args[..],
        &["--write", "--expect", plan["plan"].as_str().unwrap()],
    ]
    .concat();
    fs::rename(&original, drive.join("hidden.jpg")).unwrap();
    invoke(d, &write, None, false);
    assert_eq!(open(), before);
    fs::rename(drive.join("hidden.jpg"), &original).unwrap();
    let applied = invoke(d, &write, None, true);
    assert_eq!(applied["changes"], *c);
    assert_eq!(applied["conflicts"], 1);
    let after = open();
    let rows = after["photos"].as_array().unwrap();
    assert_eq!(rows.len(), 6);
    let version = |id: &str| rows.iter().find(|row| row["id"] == id).unwrap();
    assert_eq!(version("lr-5")["settings"]["exposure"], -0.25);
    assert_eq!(version("lr-5")["star"], 5);
    assert_eq!(version("lr-6")["star"], 4);
    assert_eq!(version("lr-7")["star"], 2);
    assert_eq!(version("lr-8")["collections"], json!(["Clients / Final"]));
    assert_eq!(version("lr-8")["settings"]["exposure"], 0.75);
    assert_eq!(version("lr-9")["name"], "Latest");
    assert_eq!(version(c["copies"][0]["id"].as_str().unwrap())["star"], 1);
    let again = invoke(d, &CHECK, None, true);
    for key in ["copies", "updates", "additions", "newOriginals"] {
        assert_eq!(again["changes"][key], json!([]));
    }
    assert_eq!(again["changes"]["unchanged"], 5);
    assert_eq!(again["conflicts"], 0);
}

#[test]
fn reviewed_refresh_expires_after_a_local_change_even_if_counts_are_identical() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    start(d);
    let info = d.join("Project/.kehpt/project.json");
    let marker = fs::read(&info).unwrap();
    let edit = d.join("Project/Root-10/Day 1/a.JPG.kehpt.json");
    Connection::open(d.join("work.lrcat"))
        .unwrap()
        .execute_batch("UPDATE Adobe_images SET rating=1 WHERE id_local=5;")
        .unwrap();
    let plan = invoke(d, &CHECK, None, true);
    let mut other = invoke(d, &["open", "Project"], None, true)["photos"][1].clone();
    other["star"] = json!(5);
    invoke(d, &["save", "Project"], Some(&other), true);
    let changed = fs::read(&edit).unwrap();
    let next = invoke(d, &CHECK, None, true);
    assert_eq!(next["changes"], plan["changes"]);
    assert_ne!(next["plan"], plan["plan"]);
    apply(d, &plan, false);
    assert_eq!(fs::read(&info).unwrap(), marker);
    assert_eq!(fs::read(&edit).unwrap(), changed);
    fs::write(&edit, b"broken").unwrap();
    invoke(d, &CHECK, None, false);
    assert_eq!(fs::read(info).unwrap(), marker);
    assert_eq!(fs::read(edit).unwrap(), b"broken");
}

#[test]
fn paused_refresh_previews_local_edits_and_rejects_stale_resume() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    invoke(
        d,
        &[
            "migrate",
            "work.lrcat",
            "New",
            "--root",
            "10=photos",
            "--write",
        ],
        None,
        true,
    );
    Connection::open(d.join("work.lrcat"))
        .unwrap()
        .execute_batch("UPDATE Adobe_images SET rating=2 WHERE id_local=5;")
        .unwrap();
    pause_with_options(d, &["--refresh"]);
    let open = || invoke(d, &["open", "New"], None, true);
    let args = ["migrate", "work.lrcat", "New", "--resume"];
    let check = || invoke(d, &args, None, true);
    let resume = |plan: &Value, ok| {
        invoke(
            d,
            &[
                &args[..],
                &["--write", "--expect", plan["plan"].as_str().unwrap()],
            ]
            .concat(),
            None,
            ok,
        )
    };
    let before = check();
    assert_eq!(before["changes"]["updates"][0]["star"], 2);
    assert_eq!(before["conflicts"], 0);
    let mut local = open()["photos"][0].clone();
    local["star"] = json!(5);
    local["settings"]["exposure"] = json!(-0.75);
    invoke(d, &["save", "New"], Some(&local), true);
    let edited = open();
    assert_eq!(edited["project"]["complete"], false);
    let plan = check();
    let copy = &plan["changes"]["copies"][0];
    assert_eq!(plan["conflicts"], 1);
    assert_eq!(copy["previousStar"], 5);
    assert_eq!(copy["star"], 2);
    assert_ne!(plan["plan"], before["plan"]);
    resume(&before, false);
    assert_eq!(open(), edited);
    let result = resume(&plan, true);
    assert_eq!(result["changes"], plan["changes"]);
    let completed = open();
    assert_eq!(completed["project"]["complete"], true);
    assert_eq!(completed["photos"][0]["settings"]["exposure"], -0.75);
    assert_eq!(completed["photos"][0]["star"], 5);
    assert_eq!(completed["photos"][2]["id"], copy["id"]);
    assert_eq!(completed["photos"][2]["star"], 2);
    assert_eq!(completed["photos"][2]["settings"]["exposure"], 1.25);
    resume(&plan, false);
    assert_eq!(open(), completed);
}

#[test]
fn stack_order_changes_are_reviewed_and_local_versions_survive_a_move() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let catalog = d.join("work.lrcat");
    let update = |sql| {
        Connection::open(&catalog)
            .unwrap()
            .execute_batch(sql)
            .unwrap()
    };
    update("INSERT INTO AgLibraryFolderStackImage VALUES(6,20,2);");
    let imported = invoke(
        d,
        &[
            "migrate",
            "work.lrcat",
            "Project",
            "--root",
            "10=photos",
            "--write",
        ],
        None,
        true,
    );
    assert_eq!(imported["stacks"], 1);
    let open = || invoke(d, &["open", "Project"], None, true);
    let mut film = open()["photos"][1].clone();
    assert_eq!(film["name"], "Film");
    assert_eq!(film["position"], 2);
    film["star"] = json!(5);
    invoke(d, &["save", "Project"], Some(&film), true);
    update(
        "UPDATE AgLibraryFolderStackImage SET position=2 WHERE image=5;
            UPDATE AgLibraryFolderStackImage SET stack=31,position=1 WHERE image=6;",
    );
    let bytes = fs::read(&catalog).unwrap();
    let plan = invoke(d, &CHECK, None, true);
    let shift = &plan["changes"]["updates"][0];
    assert_eq!(shift["fields"], json!(["position"]));
    assert_eq!(shift["previousPosition"], 1);
    assert_eq!(shift["position"], 2);
    let moved = &plan["changes"]["copies"][0];
    assert_eq!(moved["fields"], json!(["star", "stack", "position"]));
    assert_eq!(moved["previousStack"], 20);
    assert_eq!(moved["stack"], 31);
    assert_eq!(open()["photos"][0]["position"], 1);
    assert_eq!(apply(d, &plan, true)["conflicts"], 1);
    let saved = open();
    let versions = saved["photos"].as_array().unwrap();
    assert_eq!(versions.len(), 3);
    assert!(versions
        .iter()
        .any(|v| v["id"] == "lr-5" && v["position"] == 2));
    assert!(versions
        .iter()
        .any(|v| v["id"] == "lr-6" && v["stack"] == 20 && v["star"] == 5));
    assert!(versions
        .iter()
        .any(|v| v["stack"] == 31 && v["position"] == 1 && v["star"] == 3));
    let again = invoke(d, &CHECK, None, true);
    assert_eq!(again["changes"]["unchanged"], 2);
    assert_eq!(fs::read(&catalog).unwrap(), bytes);
}
