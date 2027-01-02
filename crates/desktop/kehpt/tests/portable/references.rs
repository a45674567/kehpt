use super::*;

const PLAN: &[&str] = &[
    "migrate",
    "work.lrcat",
    "Linked",
    "--reference",
    "--root",
    "10=photos",
    "--root",
    "11=second",
];

fn setup(d: &Path) {
    seed(d);
    fs::create_dir_all(d.join("second/Day 1")).unwrap();
    image::RgbImage::from_pixel(32, 48, image::Rgb([130, 0, 99]))
        .save(d.join("second/Day 1/a.JPG"))
        .unwrap();
    fs::write(d.join("second/Day 1/a.JPG.gcd"), b"preserve me").unwrap();
    Connection::open(d.join("work.lrcat"))
        .unwrap()
        .execute_batch(
            "
        INSERT INTO AgLibraryRootFolder VALUES (11,'K:/Travel/');
        INSERT INTO AgLibraryFolder VALUES (4,11,'Day 1/');
        INSERT INTO AgLibraryFile VALUES (3,4,'a','JPG');
        INSERT INTO Adobe_images VALUES (8,3,5,1,NULL,NULL);
    ",
        )
        .unwrap();
}

fn write(d: &Path, args: &[&str], plan: &Value, ok: bool) -> Value {
    invoke(
        d,
        &[
            args,
            &["--write", "--expect", plan["plan"].as_str().unwrap()],
        ]
        .concat(),
        None,
        ok,
    )
}

fn create(d: &Path) {
    let p = invoke(d, PLAN, None, true);
    assert_eq!(p["storage"], "referenced");
    assert_eq!(p["files"], 2);
    assert_eq!(p["virtualCopies"], 1);
    assert_eq!(p["companions"], 0);
    assert_eq!(p["review"][0]["skipped"], json!(["UnknownBrush"]));
    assert_eq!(p["missingRootIds"], json!([10]));
    assert!(p["referencedBytes"].as_u64().unwrap() > 0);
    assert!(!d.join("Linked").exists());
    assert_eq!(write(d, PLAN, &p, true)["written"], true);
}

fn inventory(
    d: &Path,
) -> std::collections::BTreeMap<std::path::PathBuf, (std::time::SystemTime, Vec<u8>)> {
    ["photos", "second", "work.lrcat"]
        .iter()
        .flat_map(|p| walkdir::WalkDir::new(d.join(p)))
        .map(|e| {
            let e = e.unwrap();
            let bytes = if e.file_type().is_file() {
                fs::read(e.path()).unwrap()
            } else {
                vec![]
            };
            (
                e.path().to_owned(),
                (e.metadata().unwrap().modified().unwrap(), bytes),
            )
        })
        .collect()
}

#[test]
fn two_roots_keep_distinct_photos_and_all_writes_in_the_project() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    setup(d);
    let first = d.join("photos/Day 1/a.JPG");
    let mut ro = first.metadata().unwrap().permissions();
    ro.set_readonly(true);
    fs::set_permissions(&first, ro).unwrap();
    let before = inventory(d);
    let plan = invoke(d, PLAN, None, true);
    let copy = [
        "migrate",
        "work.lrcat",
        "Linked",
        "--root",
        "10=photos",
        "--root",
        "11=second",
    ];
    let check = invoke(d, &copy, None, true);
    assert_eq!(check["storage"], "copy");
    assert_ne!(check["plan"], plan["plan"]);
    write(d, PLAN, &check, false);
    invoke(d, &[PLAN, &["--write"]].concat(), None, false);
    create(d);
    let open = || invoke(d, &["open", "Linked"], None, true);
    let project = open();
    assert_eq!(project["project"]["format"], "kehpt.project/2");
    assert_eq!(project["photos"].as_array().unwrap().len(), 3);
    assert_eq!(project["presets"][0]["settings"]["exposure"], 0.75);
    assert_eq!(project["orphaned"], 0);
    assert_eq!(project["photos"][1]["name"], "Film");
    assert_eq!(
        invoke(d, &["missing", "Linked"], None, true)["missing"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let mut row = project["photos"][0].clone();
    let other = &project["photos"][2];
    assert_eq!(row["path"], "Root-10/Day 1/a.JPG");
    assert_eq!(other["path"], "Root-11/Day 1/a.JPG");
    assert_ne!(row["source"], other["source"]);
    assert_eq!(row["settings"]["exposure"], 1.25);
    row["star"] = json!(2);
    invoke(d, &["save", "Linked"], Some(&row), true);
    invoke(d, &["save", "Linked"], Some(&row), false);
    let conflict = invoke(
        d,
        &["save", "Linked", "--review-conflicts"],
        Some(&row),
        true,
    );
    assert_eq!(conflict["disk"]["path"], row["path"]);
    assert_eq!(open()["photos"][0]["star"], 2);
    assert_eq!(open()["photos"][2], *other);
    assert!(d.join("Linked/Root-10/Day 1/a.JPG.kehpt.json").is_file());
    let preview = project_pixels(d, "Linked", &row, "preview", &["--edge", "128"]);
    assert!(image::load_from_memory(&preview).is_ok());
    invoke(
        d,
        &["export", "Linked", "photos/blocked.jpg"],
        Some(&row),
        false,
    );
    invoke(d, &["export", "Linked", "out.jpg"], Some(&row), true);
    assert_eq!(image::open(d.join("out.jpg")).unwrap().width(), 64);
    for e in walkdir::WalkDir::new(d.join("Linked")) {
        let e = e.unwrap();
        if e.file_type().is_file() {
            let data = fs::read(e.path()).unwrap();
            for (p, (_, original)) in &before {
                if p.extension().is_some_and(|v| v == "JPG") {
                    assert_ne!(&data, original);
                }
            }
        }
    }
    assert_eq!(inventory(d), before);
}

#[test]
fn linked_and_copied_catalogs_keep_the_same_versions_and_render_identically() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    setup(d);
    let before = inventory(d);
    let copy = [
        "migrate",
        "work.lrcat",
        "Copied",
        "--root",
        "10=photos",
        "--root",
        "11=second",
    ];
    let plan = invoke(d, &copy, None, true);
    let linked = invoke(d, PLAN, None, true);
    for key in ["files", "virtualCopies", "review", "missingRootIds"] {
        assert_eq!(plan[key], linked[key], "{key}");
    }
    write(d, PLAN, &linked, true);
    write(d, &copy, &plan, true);
    let linked = invoke(d, &["open", "Linked"], None, true);
    let copied = invoke(d, &["open", "Copied"], None, true);
    for key in [
        "folders",
        "collections",
        "presets",
        "presetReview",
        "warnings",
    ] {
        assert_eq!(linked[key], copied[key], "{key}");
    }
    let missing = |folder| invoke(d, &["missing", folder], None, true)["missing"].clone();
    assert_eq!(missing("Linked"), missing("Copied"));
    let rows = linked["photos"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    let copies = copied["photos"].as_array().unwrap();
    assert_eq!(copies.len(), rows.len());
    for (i, (row, copy)) in rows.iter().zip(copies).enumerate() {
        // Copying a file may give it a different modification time.
        let mut normalized = copy.clone();
        normalized["stamp"] = row["stamp"].clone();
        assert_eq!(*row, normalized);
        let render = |folder: &str, row: &Value| {
            let preview = project_pixels(d, folder, row, "detail", &["--edge", "128"]);
            let output = format!("{folder}-{i}.jpg");
            invoke(d, &["export", folder, &output], Some(row), true);
            let jpeg = fs::read(d.join(output)).unwrap();
            assert!(image::load_from_memory(&jpeg).is_ok());
            (preview, jpeg)
        };
        let (preview, jpeg) = render("Linked", row);
        let (other_preview, other_jpeg) = render("Copied", copy);
        assert!(preview == other_preview, "Detail differs for version {i}");
        assert!(jpeg == other_jpeg, "JPEG differs for version {i}");
    }
    assert_eq!(inventory(d), before);
}

#[test]
fn linked_exports_reject_a_decodable_replacement_with_the_same_stamp() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    setup(d);
    let source = d.join("photos/Day 1/a.JPG");
    // Bytes after the JPEG end marker affect the approved hash, not decoding.
    let mut bytes = fs::read(&source).unwrap();
    bytes.push(0);
    fs::write(&source, &bytes).unwrap();
    create(d);
    let mut row = invoke(d, &["open", "Linked"], None, true)["photos"][0].clone();
    row["settings"] = json!({"linear":{}});
    invoke(
        d,
        &["working-tiff", "Linked", "before.tif"],
        Some(&row),
        true,
    );
    let modified = source.metadata().unwrap().modified().unwrap();
    *bytes.last_mut().unwrap() = 1;
    fs::write(&source, &bytes).unwrap();
    fs::File::options()
        .write(true)
        .open(&source)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    assert!(image::open(&source).is_ok());
    assert_eq!(
        row["stamp"],
        invoke(d, &["open", "Linked"], None, true)["photos"][0]["stamp"]
    );
    invoke(
        d,
        &["working-tiff", "Linked", "after.tif"],
        Some(&row),
        false,
    );
    invoke(d, &["export", "Linked", "after.jpg"], Some(&row), false);
    invoke(d, &["deliver", "Linked", "Selects"], None, false);
    for path in ["after.tif", "after.jpg", "Selects"] {
        assert!(!d.join(path).exists());
    }
}

#[test]
fn linked_delivery_cannot_change_approved_roots_while_waiting_for_the_selection() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    setup(d);
    create(d);
    let rows = invoke(d, &["open", "Linked"], None, true)["photos"].clone();
    let selected = json!([rows[2], rows[1], rows[0]]);
    let args = ["deliver", "Linked", "Exports/Selects", "--selection"];
    fs::create_dir_all(d.join("Exports/Day 1")).unwrap();
    // Preserve the digest and stamp. Only the approval changes, bringing
    // the proposed output inside the new source tree.
    fs::hard_link(d.join("photos/Day 1/a.JPG"), d.join("Exports/Day 1/a.JPG")).unwrap();
    let before = inventory(d);
    let plan = invoke(d, &args, Some(&selected), true);
    let approval = fs::read_dir(d.join(".kehpt/reference-roots"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let saved = fs::read(&approval).unwrap();
    let mut roots: Value = serde_json::from_slice(&saved).unwrap();
    let base = Path::new(roots["10"].as_str().unwrap()).with_file_name("Exports");
    roots["10"] = json!(base);

    // Delivery opens the write lock after checking the output, then reads
    // the selection from stdin. Hold the pipe open to avoid racing a render.
    let lock = d.join("Linked/.kehpt/write.lock");
    fs::remove_file(&lock).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_kehpt"))
        .current_dir(d)
        .env("HOME", d)
        .env("USERPROFILE", d)
        .arg("project")
        .args(args)
        .args(["--write", "--expect", plan["plan"].as_str().unwrap()])
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let start = std::time::Instant::now();
    while !lock.exists() && start.elapsed().as_secs() < 20 {
        assert!(child.try_wait().unwrap().is_none());
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(lock.exists());
    fs::write(&approval, roots.to_string()).unwrap();
    serde_json::to_writer(child.stdin.take().unwrap(), &selected).unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("Approved source folders changed"));
    assert!(!d.join("Exports/Selects").exists());

    fs::write(approval, saved).unwrap();
    let done = write_batch(d, &args, Some(&selected), &plan, true);
    assert_eq!(done["count"], 3);
    for (i, row) in selected.as_array().unwrap().iter().enumerate() {
        let file = format!("individual-{i}.jpg");
        invoke(d, &["export", "Linked", &file], Some(row), true);
        assert_eq!(
            fs::read(d.join(file)).unwrap(),
            fs::read(d.join(format!("Exports/Selects/photo-{:06}.jpg", i + 1))).unwrap()
        );
    }
    assert_eq!(inventory(d), before);
}

#[test]
fn offline_or_substituted_sources_cannot_export_or_impersonate_another_photo() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    setup(d);
    create(d);
    let open = || invoke(d, &["open", "Linked"], None, true);
    let mut row = open()["photos"][0].clone();
    fs::rename(d.join("photos"), d.join("away")).unwrap();
    let offline = open();
    assert_eq!(offline["offlineReferences"], 1);
    assert_eq!(offline["damaged"], 0);
    assert_eq!(offline["photos"][0]["star"], 4);
    assert!(offline["photos"][0]["stamp"].is_null());
    assert!(offline["photos"][2]["stamp"].is_array());
    let mut rating = offline["photos"][0].clone();
    rating["star"] = json!(1);
    invoke(d, &["save", "Linked"], Some(&rating), true);
    assert_eq!(open()["photos"][0]["star"], 1);
    let export = |r: &Value| {
        invoke(d, &["export", "Linked", "wrong.jpg"], Some(r), false);
    };
    export(&row);
    fs::create_dir_all(d.join("photos/Day 1")).unwrap();
    fs::copy(d.join("second/Day 1/a.JPG"), d.join("photos/Day 1/a.JPG")).unwrap();
    row["stamp"] = open()["photos"][0]["stamp"].clone();
    export(&row);
    invoke(d, &["deliver", "Linked", "Wrong"], None, false);
    row["source"] = Value::Null;
    export(&row);
    row["source"] = open()["photos"][2]["source"].clone();
    export(&row);
    row["path"] = json!("Root-10/../second/Day 1/a.JPG");
    export(&row);
    assert!(!d.join("wrong.jpg").exists());
    fs::rename(d.join("Linked"), d.join("Moved")).unwrap();
    let moved = invoke(d, &["open", "Moved"], None, true);
    assert!(moved["photos"][2]["stamp"].is_null());
    invoke(
        d,
        &["export", "Moved", "wrong.jpg"],
        Some(&offline["photos"][2]),
        false,
    );
}

#[test]
fn no_nested_project_and_no_silent_switch_on_resume() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    setup(d);
    let mut bad = PLAN.to_vec();
    bad[2] = "photos/nested";
    invoke(d, &bad, None, false);
    create(d);
    let file = d.join("Linked/.kehpt/project.json");
    let mut meta: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    meta["complete"] = json!(false);
    fs::write(file, meta.to_string()).unwrap();
    fs::remove_file(d.join("Linked/Root-11/Day 1/a.JPG.kehpt.json")).unwrap();
    invoke(
        d,
        &["migrate", "work.lrcat", "Linked", "--resume"],
        None,
        false,
    );
    let resume = ["migrate", "work.lrcat", "Linked", "--reference", "--resume"];
    let plan = invoke(d, &resume, None, true);
    assert_eq!(plan["alreadyVerified"], 1);
    write(d, &resume, &plan, true);
    assert_eq!(
        invoke(d, &["open", "Linked"], None, true)["photos"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    let file = fs::read_dir(d.join("Linked/.kehpt/references"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::write(file, b"{}").unwrap();
    invoke(d, &["open", "Linked"], None, false);
}

#[cfg(unix)]
#[test]
fn symlink_redirect_after_approval_is_offline() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    setup(d);
    create(d);
    let row = invoke(d, &["open", "Linked"], None, true)["photos"][0].clone();
    fs::rename(d.join("photos"), d.join("saved")).unwrap();
    std::os::unix::fs::symlink(d.join("saved"), d.join("photos")).unwrap();
    assert!(invoke(d, &["open", "Linked"], None, true)["photos"][0]["stamp"].is_null());
    invoke(d, &["export", "Linked", "wrong.jpg"], Some(&row), false);
    invoke(d, &["save", "Linked"], Some(&row), false);
}

#[test]
fn reviewed_refresh_remaps_a_drive_adds_a_photo_and_keeps_local_versions() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    setup(d);
    create(d);
    let open = || invoke(d, &["open", "Linked"], None, true);
    let mut local = open()["photos"][0].clone();
    local["star"] = json!(5);
    invoke(d, &["save", "Linked"], Some(&local), true);
    fs::rename(d.join("photos"), d.join("travel")).unwrap();
    let refresh = [
        "migrate",
        "work.lrcat",
        "Linked",
        "--reference",
        "--refresh",
    ];
    let blocked = invoke(d, &refresh, None, true);
    assert!(!blocked["resumeIssues"].as_array().unwrap().is_empty());
    write(d, &refresh, &blocked, false);
    let new = d.join("travel/Day 1/b.JPG");
    image::RgbImage::from_pixel(42, 36, image::Rgb([72, 40, 90]))
        .save(&new)
        .unwrap();
    Connection::open(d.join("work.lrcat"))
        .unwrap()
        .execute_batch(
            "
        UPDATE Adobe_images SET rating=2 WHERE id_local=5;
        INSERT INTO AgLibraryFile VALUES (10,3,'b','JPG');
        INSERT INTO Adobe_images VALUES (10,10,1,1,NULL,NULL);
    ",
        )
        .unwrap();
    let mapped = [&refresh[..], &["--root", "10=travel"]].concat();
    let plan = invoke(d, &mapped, None, true);
    assert_eq!(plan["conflicts"], 1);
    write(d, &mapped, &plan, true);
    let after = open();
    let items = after["photos"].as_array().unwrap();
    assert_eq!(items.len(), 5);
    assert_eq!(items[0]["star"], 5);
    assert_eq!(items[2]["star"], 2);
    assert!(items.iter().all(|row| row["stamp"].is_array()));
    assert!(!d.join("Linked/Root-10/Day 1/b.JPG").exists());
    assert!(!d.join("travel/Day 1/b.JPG.kehpt.json").exists());
    let plan = invoke(d, &mapped, None, true);
    write(d, &mapped, &plan, true);
    assert_eq!(open()["photos"], after["photos"]);
}

#[test]
fn cull_and_camera_tools_use_only_linked_photos_and_return_project_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    setup(d);
    // Unlisted neighbours on either drive do not belong to this shoot.
    fs::write(d.join("photos/Day 1/unrelated.jpg"), b"not a photograph").unwrap();
    let before = inventory(d);
    create(d);
    let suggestions = invoke(d, &["suggest", "Linked"], None, true);
    let mut names = suggestions["analysis"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["path"].as_str().unwrap())
        .collect::<Vec<_>>();
    names.sort();
    assert_eq!(names, ["Root-10/Day 1/a.JPG", "Root-11/Day 1/a.JPG"]);
    let photos = invoke(d, &["open", "Linked"], None, true);
    let row = &photos["photos"][0];
    let times = json!([
        [row["path"], row["stamp"], null],
        [photos["photos"][2]["path"], null, null]
    ]);
    let captures = invoke(
        d,
        &["capture-times", "Linked", "--cameras"],
        Some(&times),
        true,
    );
    assert_eq!(captures["cameras"].as_array().unwrap().len(), 2);
    let corrections = json!([[
        row["path"],
        row["id"],
        row["stamp"],
        "2026-03-01 01:02:03",
        1000000000
    ]]);
    invoke(
        d,
        &["clock-alignment", "Linked", "--save", "--expect", "absent"],
        Some(&corrections),
        true,
    );
    assert_eq!(inventory(d), before);
}

#[test]
fn missing_index_directory_never_switches_a_linked_project_to_local_files() {
    use super::preview_worker::{request, spawn_for};
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    setup(d);
    create(d);
    let before = inventory(d);
    let mut row = invoke(d, &["open", "Linked"], None, true)["photos"][0].clone();
    let sidecar = d.join("Linked/Root-10/Day 1/a.JPG.kehpt.json");
    let original_edits = fs::read(&sidecar).unwrap();
    let index = d.join("Linked/.kehpt/references");
    let moved = d.join("saved-index");
    fs::rename(&index, &moved).unwrap();

    // Even a byte-identical file with the same stamp at the virtual path
    // cannot turn a linked project into a copied one.
    let shadow = d.join("Linked/Root-10/Day 1/a.JPG");
    fs::hard_link(d.join("photos/Day 1/a.JPG"), &shadow).unwrap();
    invoke(d, &["open", "Linked"], None, false);
    invoke(
        d,
        &["export", "Linked", "photos/unsafe.jpg"],
        Some(&row),
        false,
    );
    assert!(!d.join("photos/unsafe.jpg").exists());
    invoke(d, &["reconnect", "Linked"], None, false);
    row["star"] = json!(2);
    invoke(d, &["save", "Linked"], Some(&row), false);
    assert_eq!(fs::read(&sidecar).unwrap(), original_edits);

    let mut child = spawn_for(d, "Linked");
    request(&mut child, 1, &row, 96, 0);
    fs::remove_file(&shadow).unwrap();
    fs::rename(moved, index).unwrap();
    request(&mut child, 2, &row, 96, 1);
    assert!(child.wait().unwrap().success());
    assert_eq!(inventory(d), before);
    assert_eq!(
        invoke(d, &["open", "Linked"], None, true)["photos"][0]["star"],
        4
    );
}

#[test]
fn warm_worker_revalidates_linked_index_drive_and_local_approval() {
    use super::preview_worker::{request, spawn_for};
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    setup(d);
    create(d);
    let before = inventory(d);
    let project = invoke(d, &["open", "Linked"], None, true);
    let mut row = project["photos"][0].clone();
    let mut child = spawn_for(d, "Linked");
    let first = request(&mut child, 1, &row, 96, 1);
    row["settings"]["exposure"] = json!(-1.0);
    let changed = request(&mut child, 2, &row, 96, 2);
    assert_ne!(first, changed);
    assert_eq!(
        changed,
        project_pixels(d, "Linked", &row, "detail", &["--edge", "96"])
    );

    // Losing authority over a root must also invalidate a resident preview.
    let approval = d.join(".kehpt/reference-roots");
    fs::rename(&approval, d.join("unapproved")).unwrap();
    request(&mut child, 3, &row, 96, 0);
    fs::rename(d.join("unapproved"), &approval).unwrap();
    fs::rename(d.join("photos"), d.join("offline")).unwrap();
    request(&mut child, 4, &row, 96, 0);
    fs::rename(d.join("offline"), d.join("photos")).unwrap();

    let key = project["project"]["references"].as_str().unwrap();
    let index = d.join(format!("Linked/.kehpt/references/{key}.json"));
    let bytes = fs::read(&index).unwrap();
    let mut bad = bytes.clone();
    bad[0] ^= 1;
    fs::write(&index, bad).unwrap();
    request(&mut child, 5, &row, 96, 0);
    fs::write(index, bytes).unwrap();
    assert_eq!(request(&mut child, 6, &row, 96, 2), changed);
    let other = &project["photos"][2];
    assert_ne!(request(&mut child, 7, other, 96, 1), changed);
    assert_eq!(request(&mut child, 8, &row, 96, 1), changed);
    assert!(child.wait().unwrap().success());
    assert_eq!(inventory(d), before);
}

#[test]
fn switching_linked_photos_rechecks_every_index_chunk_and_eof() {
    use super::preview_worker::{request, spawn_for};
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    setup(d);
    // Extend the first root past one 64 KiB comparison buffer. The two
    // same-named photos on different drives are still at opposite ends.
    let db = Connection::open(d.join("work.lrcat")).unwrap();
    db.execute_batch("BEGIN").unwrap();
    let jpg = fs::read(d.join("photos/Day 1/a.JPG")).unwrap();
    for id in 100..440 {
        let name = format!("frame-{id}");
        fs::write(d.join(format!("photos/Day 1/{name}.JPG")), &jpg).unwrap();
        db.execute(
            "INSERT INTO AgLibraryFile VALUES (?,3,?,'JPG')",
            rusqlite::params![id, name],
        )
        .unwrap();
        db.execute(
            "INSERT INTO Adobe_images VALUES (?1,?1,4,1,NULL,NULL)",
            [id],
        )
        .unwrap();
    }
    db.execute_batch("COMMIT").unwrap();
    drop(db);
    let plan = invoke(d, PLAN, None, true);
    write(d, PLAN, &plan, true);
    let project = invoke(d, &["open", "Linked"], None, true);
    let rows = project["photos"].as_array().unwrap();
    let first = &rows[0];
    let other = rows.last().unwrap();
    let key = project["project"]["references"].as_str().unwrap();
    let index = d.join(format!("Linked/.kehpt/references/{key}.json"));
    let bytes = fs::read(&index).unwrap();
    assert!(bytes.len() > 65536);
    let modified = index.metadata().unwrap().modified().unwrap();
    let mut child = spawn_for(d, "Linked");
    let frame = request(&mut child, 1, first, 96, 1);
    let mut damaged = bytes.clone();
    damaged[65536] ^= 1;
    fs::write(&index, &damaged).unwrap();
    fs::File::options()
        .write(true)
        .open(&index)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    request(&mut child, 2, other, 96, 0);
    fs::write(&index, &bytes[..bytes.len() - 1]).unwrap();
    request(&mut child, 3, other, 96, 0);
    let mut appended = bytes.clone();
    appended.push(b' ');
    fs::write(&index, appended).unwrap();
    request(&mut child, 4, other, 96, 0);
    fs::write(index, bytes).unwrap();
    let mut wrong = other.clone();
    wrong["source"] = first["source"].clone();
    request(&mut child, 5, &wrong, 96, 0);
    assert_ne!(request(&mut child, 6, other, 96, 1), frame);
    assert_eq!(request(&mut child, 7, first, 96, 1), frame);
    assert!(child.wait().unwrap().success());
}

#[test]
fn warm_worker_follows_a_reviewed_drive_move_with_an_unchanged_index() {
    use super::preview_worker::{request, spawn_for};
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    setup(d);
    create(d);
    let before = invoke(d, &["open", "Linked"], None, true);
    let row = &before["photos"][0];
    let mut child = spawn_for(d, "Linked");
    let frame = request(&mut child, 1, row, 96, 1);
    fs::rename(d.join("photos"), d.join("travel")).unwrap();
    request(&mut child, 2, row, 96, 0);
    let args = [
        "migrate",
        "work.lrcat",
        "Linked",
        "--reference",
        "--refresh",
        "--root",
        "10=travel",
    ];
    let plan = invoke(d, &args, None, true);
    write(d, &args, &plan, true);
    let after = invoke(d, &["open", "Linked"], None, true);
    assert_eq!(
        before["project"]["references"],
        after["project"]["references"]
    );
    assert_eq!(request(&mut child, 3, &after["photos"][0], 96, 1), frame);
    assert!(child.wait().unwrap().success());
}

#[test]
fn offline_counts_originals_separately_from_missing_or_damaged_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    setup(d);
    create(d);
    fs::rename(d.join("photos"), d.join("offline")).unwrap();
    let edit = d.join("Linked/Root-11/Day 1/a.JPG.kehpt.json");
    for missing in [false, true] {
        if missing {
            fs::remove_file(&edit).unwrap();
        } else {
            fs::write(&edit, b"invalid").unwrap();
        }
        let report = invoke(d, &["open", "Linked"], None, true);
        assert_eq!(report["offlineReferences"], 1);
        assert_eq!(report["damaged"], 1);
        assert_eq!(report["photos"].as_array().unwrap().len(), 2);
        assert!(report["photos"][1]["stamp"].is_null());
    }
}
