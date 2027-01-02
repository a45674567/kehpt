//! Portable projects must work without an Adobe installation, a cull, or a database.
#[path = "portable/alignment.rs"]
mod alignment;
#[path = "portable/archive.rs"]
mod archive;
#[path = "portable/capture.rs"]
mod capture;
#[path = "portable/colour_range.rs"]
mod colour_range;
#[path = "portable/crop.rs"]
mod crop;
#[path = "portable/delivery_history.rs"]
mod delivery_history;
#[path = "portable/endpoints.rs"]
mod endpoints;
#[path = "portable/export_queue.rs"]
mod export_queue;
#[path = "portable/grading.rs"]
mod grading;
#[path = "portable/inspection.rs"]
mod inspection;
#[path = "portable/locate_catalog.rs"]
mod locate_catalog;
#[path = "portable/missing.rs"]
mod missing;
#[path = "portable/monochrome.rs"]
mod monochrome;
#[path = "portable/negative.rs"]
mod negative;
#[path = "portable/partial.rs"]
mod partial;
#[path = "portable/pick_check.rs"]
mod pick_check;
#[path = "portable/presence.rs"]
mod presence;
#[path = "portable/preset_review.rs"]
mod preset_review;
#[path = "portable/preview_cache.rs"]
mod preview_cache;
#[path = "portable/preview_worker.rs"]
mod preview_worker;
#[path = "portable/proof_moves.rs"]
mod proof_moves;
#[path = "portable/references.rs"]
mod references;
#[path = "portable/refresh.rs"]
mod refresh;
#[path = "portable/retouched.rs"]
mod retouched;
#[path = "portable/working_tiff.rs"]
mod working_tiff;
#[path = "portable/xmp.rs"]
mod xmp;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{
    fs,
    io::{Seek, Write},
    path::Path,
    process::{Command, Stdio},
};
fn invoke(dir: &Path, args: &[&str], data: Option<&Value>, ok: bool) -> Value {
    // Some invalid requests are rejected before the engine reads stdin.
    // Stage input before spawning, as the desktop does for batch delivery.
    let input = match data {
        Some(row) => {
            let mut file = tempfile::tempfile().unwrap();
            serde_json::to_writer(&mut file, row).unwrap();
            file.rewind().unwrap();
            Stdio::from(file)
        }
        None => Stdio::null(),
    };
    let out = Command::new(env!("CARGO_BIN_EXE_kehpt"))
        .current_dir(dir)
        .env("HOME", dir)
        .env("USERPROFILE", dir)
        .env("KEHPT_FACE_BACKEND", "haar")
        .arg("project")
        .args(args)
        .stdin(input)
        .output()
        .unwrap();
    assert_eq!(
        out.status.success(),
        ok,
        "{:?}: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    if ok {
        serde_json::from_slice(&out.stdout).unwrap()
    } else {
        Value::Null
    }
}
fn seed(dir: &Path) {
    fs::create_dir_all(dir.join("photos/Day 1")).unwrap();
    image::RgbImage::from_pixel(64, 40, image::Rgb([76, 87, 94]))
        .save(dir.join("photos/Day 1/a.JPG"))
        .unwrap();
    fs::write(dir.join("photos/Day 1/a.xmp"), "foreign").unwrap();
    fs::create_dir_all(dir.join("Lightroom Settings/Develop Presets/Weddings")).unwrap();
    fs::write(dir.join("Lightroom Settings/Develop Presets/Weddings/Sun.lrtemplate"),"s = { title = 'Sun', value = { settings = { Exposure2012 = 0.75, Shadows2012 = 40, }, }, }").unwrap();
    Connection::open(dir.join("work.lrcat")).unwrap().execute_batch("
      CREATE TABLE AgLibraryRootFolder(id_local INTEGER,absolutePath TEXT);
      INSERT INTO AgLibraryRootFolder VALUES(10,'Z:/Pictures/');
      CREATE TABLE AgLibraryFolder(id_local INTEGER,rootFolder INTEGER,pathFromRoot TEXT);
      INSERT INTO AgLibraryFolder VALUES(3,10,'Day 1/');
      CREATE TABLE AgLibraryFile(id_local INTEGER,folder INTEGER,baseName TEXT,extension TEXT);
      INSERT INTO AgLibraryFile VALUES(1,3,'a','JPG'),(2,3,'absent','CR3');
      CREATE TABLE Adobe_images(id_local INTEGER,rootFile INTEGER,rating REAL,pick INTEGER,copyName TEXT,masterImage INTEGER);
      INSERT INTO Adobe_images VALUES(5,1,4,1,NULL,NULL),(6,1,3,0,'Film',5),(7,2,2,0,NULL,NULL);
      CREATE TABLE Adobe_imageDevelopSettings(id_local INTEGER,image INTEGER,text TEXT);
      INSERT INTO Adobe_imageDevelopSettings VALUES(20,5,'s = { Exposure2012 = 1.25, Contrast2012 = 15, UnknownBrush = { x = 1 } }');
      CREATE TABLE AgLibraryCollection(id_local INTEGER,name TEXT,parent INTEGER);
      INSERT INTO AgLibraryCollection VALUES(1,'Clients',NULL),(2,'Final',1);
      CREATE TABLE AgLibraryCollectionImage(image INTEGER,collection INTEGER);
      INSERT INTO AgLibraryCollectionImage VALUES(5,2);
      CREATE TABLE AgLibraryKeyword(id_local INTEGER,name TEXT,parent INTEGER);
      INSERT INTO AgLibraryKeyword VALUES(4,'Travel',NULL),(5,'Coast',4);
      CREATE TABLE AgLibraryKeywordImage(image INTEGER,tag INTEGER);
      INSERT INTO AgLibraryKeywordImage VALUES(5,5);
      CREATE TABLE AgLibraryFolderStackImage(image INTEGER,stack INTEGER,position INTEGER);
      INSERT INTO AgLibraryFolderStackImage VALUES(5,20,1);
    ").unwrap();
}
#[test]
fn closed_catalog_copy_relocate_and_refresh() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let old = fs::read(d.join("work.lrcat")).unwrap();
    let args = ["migrate", "work.lrcat", "New", "--root", "10=photos"];
    let run = |args: &[&str]| invoke(d, args, None, true);
    let report = run(&args);
    assert_eq!(report["files"], 1);
    assert_eq!(report["missing"].as_array().unwrap().len(), 1);
    assert_eq!(report["virtualCopies"], 1);
    assert_eq!(report["review"][0]["skipped"], json!(["UnknownBrush"]));
    assert!(!d.join("New").exists());
    let mut write = args.to_vec();
    write.extend(["--write", "--expect", report["plan"].as_str().unwrap()]);
    run(&write);
    assert_eq!(fs::read(d.join("work.lrcat")).unwrap(), old);
    fs::rename(d.join("work.lrcat"), d.join("off")).unwrap();
    fs::rename(d.join("photos"), d.join("offline")).unwrap();
    fs::rename(d.join("Lightroom Settings"), d.join("old settings")).unwrap();
    fs::rename(d.join("New"), d.join("Moved")).unwrap();
    let read = || run(&["open", "Moved"]);
    let project = read();
    assert!(!d.join("Moved/.kehpt.db").exists());
    assert_eq!(project["photos"].as_array().unwrap().len(), 2);
    let analysis = run(&["suggest", "Moved"]);
    assert_eq!(analysis["analysis"].as_array().unwrap().len(), 1);
    assert_eq!(analysis["analysis"][0]["protected"], true);
    assert_eq!(analysis["analysis"][0]["suggested"], false);
    assert_eq!(project["presets"][0]["settings"]["exposure"], 0.75);
    let mut v = project["photos"][0].clone();
    assert_eq!(v["flag"], 1);
    assert_eq!(v["star"], 4);
    assert_eq!(v["settings"]["exposure"], 1.25);
    assert_eq!(v["collections"], json!(["Clients / Final"]));
    assert_eq!(v["keywords"], json!(["Travel / Coast"]));
    assert_eq!(v["stack"], 20);
    assert_eq!(project["photos"][1]["name"], "Film");
    v["star"] = json!(5);
    invoke(d, &["save", "Moved"], Some(&v), true);
    invoke(d, &["save", "Moved"], Some(&v), false);
    assert_eq!(read()["photos"][0]["star"], 5);
    invoke(d, &["export", "Moved", "out.jpg"], Some(&v), true);
    assert!(image::open(d.join("out.jpg")).is_ok());
    assert_eq!(
        fs::read_to_string(d.join("Moved/Root-10/Day 1/a.xmp")).unwrap(),
        "foreign"
    );
    fs::rename(d.join("off"), d.join("work.lrcat")).unwrap();
    fs::rename(d.join("offline"), d.join("photos")).unwrap();
    Connection::open(d.join("work.lrcat"))
        .unwrap()
        .execute_batch("UPDATE Adobe_images SET rating=2 WHERE id_local=5;")
        .unwrap();
    let refresh = || run(&["migrate", "work.lrcat", "Moved", "--refresh", "--write"]);
    assert_eq!(refresh()["conflicts"], 1);
    assert_eq!(refresh()["conflicts"], 0);
    let refreshed = read();
    assert_eq!(refreshed["photos"][0]["star"], 5);
    assert_eq!(refreshed["photos"][2]["star"], 2);
    assert_eq!(refreshed["photos"].as_array().unwrap().len(), 3);
}
#[test]
fn rejects_locked_catalog_unsafe_paths_and_unreviewed_destination() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let args = [
        "migrate",
        "work.lrcat",
        "New",
        "--root",
        "10=photos",
        "--write",
    ];
    fs::write(d.join("work.lrcat.lock"), b"").unwrap();
    invoke(d, &args, None, false);
    fs::rename(d.join("work.lrcat.lock"), d.join("closed")).unwrap();
    invoke(
        d,
        &[&args[..], &["--expect", "stale"]].concat(),
        None,
        false,
    );
    Connection::open(d.join("work.lrcat"))
        .unwrap()
        .execute_batch("UPDATE AgLibraryFolder SET pathFromRoot='../';")
        .unwrap();
    invoke(d, &args, None, false);
    assert!(!d.join("New").exists());
}
#[test]
fn new_folder_saves_without_cull_and_rejects_replaced_original() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let read = || invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    let mut row = read();
    row["flag"] = json!(-1);
    invoke(d, &["save", "photos"], Some(&row), true);
    let old = read();
    assert_eq!(old["flag"], -1);
    fs::write(d.join("photos/Day 1/a.JPG"), b"changed").unwrap();
    let check = invoke(d, &["reconnect", "photos"], None, true);
    assert_eq!(check["matches"], json!([]));
    assert!(check["skipped"][0]["reason"]
        .as_str()
        .unwrap()
        .contains("Original changed"));
    invoke(d, &["save", "photos"], Some(&old), false);
    invoke(d, &["export", "photos", "replaced.jpg"], Some(&old), false);
    assert!(!d.join("replaced.jpg").exists());
}
fn pause_migration(d: &Path) {
    pause_with_options(d, &[]);
}

fn pause_with_options(d: &Path, options: &[&str]) {
    fs::write(d.join("stop"), b"stop").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_kehpt"))
        .current_dir(d)
        .env("HOME", d)
        .env("USERPROFILE", d)
        .env("KEHPT_IMPORT_CANCEL", d.join("stop"))
        .args([
            "project",
            "migrate",
            "work.lrcat",
            "New",
            "--root",
            "10=photos",
            "--write",
        ])
        .args(options)
        .output()
        .unwrap();
    assert!(!output.status.success());
    let record = fs::read(d.join("New/.kehpt/project.json")).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&record).unwrap()["complete"],
        false
    );
}

fn replace_same_stamp(path: &Path) -> Vec<u8> {
    let saved = fs::read(path).unwrap();
    let modified = fs::metadata(path).unwrap().modified().unwrap();
    let mut new = saved.clone();
    new[0] ^= 1;
    fs::write(path, new).unwrap();
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    assert_eq!(fs::metadata(path).unwrap().modified().unwrap(), modified);
    saved
}

fn catalog_with_offline_files(count: usize) {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let db = Connection::open(d.join("work.lrcat")).unwrap();
    db.execute(
        "INSERT INTO AgLibraryFolder VALUES (4,10,?)",
        ["Travel and portrait archive/".repeat(6)],
    )
    .unwrap();
    // seed() already has one offline file and one original with two versions.
    db.execute(
        "WITH RECURSIVE ids(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM ids WHERE i+1 < ?)
        INSERT INTO AgLibraryFile SELECT i+2,4,printf('Frame-%07d', i),'NEF' FROM ids",
        [count],
    )
    .unwrap();
    db.execute("INSERT INTO Adobe_images SELECT id_local+10,id_local,0,0,NULL,NULL FROM AgLibraryFile WHERE folder=4",[]).unwrap();
    drop(db);
    let start = std::time::Instant::now();
    let report = invoke(
        d,
        &[
            "migrate",
            "work.lrcat",
            "New",
            "--root",
            "10=photos",
            "--no-installed",
            "--write",
        ],
        None,
        true,
    );
    let elapsed = start.elapsed();
    let offline = report["missing"].as_array().unwrap();
    assert_eq!(offline.len(), count);
    let info = d.join("New/.kehpt/project.json");
    let len = fs::metadata(&info).unwrap().len();
    assert!(len < 16_384);
    let start = std::time::Instant::now();
    let project = invoke(d, &["open", "New"], None, true);
    eprintln!(
        "{count} offline originals | migration {elapsed:?} | metadata {len} bytes | open {:?}",
        start.elapsed()
    );
    assert_eq!(project["photos"].as_array().unwrap().len(), 2);
    assert_eq!(project["project"]["complete"], true);
    assert_eq!(project["project"]["missingCount"], count);
    assert!(project["project"].get("missing").is_none());
    let signature = project["project"]["signature"].as_str().unwrap();
    let full = d
        .join("New/.kehpt/migration")
        .join(signature)
        .join("report.json");
    let saved: Value = serde_json::from_slice(&fs::read(full).unwrap()).unwrap();
    assert_eq!(&saved["missing"], &report["missing"]);
    fs::rename(d.join("work.lrcat"), d.join("disconnected")).unwrap();
    let start = std::time::Instant::now();
    let list = invoke(d, &["missing", "New"], None, true);
    eprintln!("Offline review {:?}", start.elapsed());
    assert_eq!(list["missing"], report["missing"]);
    assert_eq!(list["missingRootIds"].as_array().unwrap().len(), count);
    assert_eq!(list["verified"], true);
}

#[test]
fn migration_keeps_the_full_offline_list_in_the_report() {
    catalog_with_offline_files(300);
}

#[test]
#[ignore = "large synthetic catalog with one online photo"]
fn large_offline_lightroom_catalog() {
    catalog_with_offline_files(99_999);
}

#[test]
fn oversized_legacy_project_opens_without_modifying_it_and_refresh_compacts_it() {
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
    let info = d.join("New/.kehpt/project.json");
    let mut legacy: Value = serde_json::from_slice(&fs::read(&info).unwrap()).unwrap();
    legacy.as_object_mut().unwrap().remove("missingCount");
    legacy.as_object_mut().unwrap().remove("reportSha256");
    legacy.as_object_mut().unwrap().remove("inventory");
    legacy.as_object_mut().unwrap().remove("noInstalled");
    let prefix = "Photos/Family and friends/".repeat(7);
    let list: Vec<String> = (0..90_000)
        .map(|i| format!("{prefix}IMG-{i:05}.dng"))
        .collect();
    legacy["missing"] = Value::from(list);
    let data = serde_json::to_vec(&legacy).unwrap();
    drop(legacy);
    assert!(data.len() > 16 << 20);
    fs::write(&info, &data).unwrap();
    let project = invoke(d, &["open", "New"], None, true);
    assert_eq!(project["project"]["missingCount"], 90_000);
    assert_eq!(project["photos"].as_array().unwrap().len(), 2);
    assert!(project["project"].get("missing").is_none());
    assert_eq!(fs::read(&info).unwrap(), data);
    // This fixture has no matching full report. Relinking must not compact
    // the only remaining copy of the inline missing paths.
    fs::copy(d.join("work.lrcat"), d.join("moved.lrcat")).unwrap();
    invoke(d, &["locate-catalog", "New", "moved.lrcat"], None, false);
    assert_eq!(fs::read(&info).unwrap(), data);
    drop(data);
    invoke(
        d,
        &["migrate", "work.lrcat", "New", "--refresh", "--write"],
        None,
        true,
    );
    assert!(info.metadata().unwrap().len() < 16_384);
    let updated = invoke(d, &["open", "New"], None, true);
    assert_eq!(updated["project"]["missingCount"], 1);
    assert_eq!(updated["project"]["missing"].as_array().unwrap().len(), 1);
    assert_eq!(updated["photos"], project["photos"]);
}

#[test]
fn migration_plan_rejects_same_size_and_time_replacement_before_creating_a_project() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let args = ["migrate", "work.lrcat", "New", "--root", "10=photos"];
    let preview = invoke(d, &args, None, true);
    replace_same_stamp(&d.join("photos/Day 1/a.JPG"));
    invoke(
        d,
        &[
            &args[..],
            &["--write", "--expect", preview["plan"].as_str().unwrap()],
        ]
        .concat(),
        None,
        false,
    );
    assert!(!d.join("New").exists());
}

#[test]
fn migration_resume_rejects_missing_and_changed_inputs_without_touching_the_project() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let source = d.join("photos/Day 1/a.JPG");
    let companion = d.join("photos/Day 1/a.xmp");
    let preset = d.join("Lightroom Settings/Develop Presets/Weddings/Sun.lrtemplate");
    let other = d.join("photos/Day 1/absent.CR3");
    fs::write(&other, b"second photo").unwrap();
    pause_migration(d);
    let info = d.join("New/.kehpt/project.json");
    let before = fs::read(&info).unwrap();
    let args = ["migrate", "work.lrcat", "New", "--resume"];
    let refused = |kind: &str| {
        let plan = invoke(d, &args, None, true);
        assert!(
            plan["resumeIssues"]
                .as_array()
                .unwrap()
                .iter()
                .any(|msg| msg.as_str().unwrap().contains(kind)),
            "{plan}"
        );
        invoke(d, &[&args[..], &["--write"]].concat(), None, false);
        assert_eq!(fs::read(&info).unwrap(), before);
        assert!(!d.join("New/Root-10").exists());
        assert!(!d.join("New/.kehpt/presets").exists());
    };
    fs::rename(&other, d.join("unplugged")).unwrap();
    refused("original");
    fs::rename(d.join("unplugged"), &other).unwrap();
    for (file, kind) in [
        (&source, "original"),
        (&companion, "companion"),
        (&preset, "preset"),
    ] {
        let saved = replace_same_stamp(file);
        refused(kind);
        fs::write(file, saved).unwrap();
    }
    fs::rename(d.join("photos"), d.join("reconnected")).unwrap();
    refused("original");
    let mapped = [&args[..], &["--root", "10=reconnected"]].concat();
    let plan = invoke(d, &mapped, None, true);
    assert_eq!(plan["resumeIssues"], json!([]));
    let written = invoke(
        d,
        &[
            &mapped[..],
            &["--write", "--expect", plan["plan"].as_str().unwrap()],
        ]
        .concat(),
        None,
        true,
    );
    assert_eq!(written["files"], 2);
    assert_eq!(
        fs::read(d.join("New/Root-10/Day 1/absent.CR3")).unwrap(),
        b"second photo"
    );
}

#[test]
fn interrupted_custom_preset_sets_can_move_and_require_a_matching_review() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    for name in ["Print", "Web", "Empty"] {
        fs::create_dir(d.join(name)).unwrap();
    }
    fs::write(d.join("Print/Paper.icc"), b"example profile").unwrap();
    fs::copy(
        d.join("Lightroom Settings/Develop Presets/Weddings/Sun.lrtemplate"),
        d.join("Web/Sun.lrtemplate"),
    )
    .unwrap();
    pause_with_options(
        d,
        &[
            "--no-installed",
            "--presets",
            "Print",
            "--presets",
            "Web",
            "--presets",
            "./Web",
        ],
    );
    let info = d.join("New/.kehpt/project.json");
    let before = fs::read(&info).unwrap();
    let project: Value = serde_json::from_slice(&before).unwrap();
    let folders = project["customPresetFolders"].as_array().unwrap();
    assert_eq!(folders.len(), 2);
    assert!(folders
        .iter()
        .all(|v| Path::new(v.as_str().unwrap()).is_absolute()));
    fs::rename(d.join("Print"), d.join("Moved")).unwrap();
    let args = [
        "migrate",
        "work.lrcat",
        "New",
        "--resume",
        "--no-installed",
        "--presets",
        "Web",
    ];
    let missing = invoke(d, &args, None, true);
    assert!(!missing["resumeIssues"].as_array().unwrap().is_empty());
    let both = [&args[..], &["--presets", "Moved"]].concat();
    let reviewed = invoke(d, &both, None, true);
    assert_eq!(reviewed["presets"], 2);
    assert_eq!(reviewed["resumeIssues"], json!([]));
    let write = [
        &both[..],
        &["--write", "--expect", reviewed["plan"].as_str().unwrap()],
    ]
    .concat();
    // Even an empty directory changes the list of approved sources.
    invoke(
        d,
        &[&write[..], &["--presets", "Empty"]].concat(),
        None,
        false,
    );
    assert_eq!(fs::read(&info).unwrap(), before);
    invoke(d, &write, None, true);
    let opened = invoke(d, &["open", "New"], None, true);
    assert_eq!(
        opened["project"]["customPresetFolders"],
        reviewed["presetFolders"]
    );
    assert!(d.join("New/.kehpt/profiles").is_dir());
    assert!(d.join("New/.kehpt/presets").is_dir());
}

#[test]
fn migration_resume_checks_partial_copies_and_keeps_refresh_a_separate_decision() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    pause_migration(d);
    let folder = d.join("New/Root-10/Day 1");
    fs::create_dir_all(&folder).unwrap();
    // Simulate a crash after publishing the original but before writing its sidecar.
    let source = d.join("photos/Day 1/a.JPG");
    let target = folder.join("a.JPG");
    fs::copy(&source, &target).unwrap();
    let args = ["migrate", "work.lrcat", "New", "--resume"];
    let plan = invoke(d, &args, None, true);
    assert_eq!(plan["alreadyVerified"], 1);
    let token = plan["plan"].as_str().unwrap();
    let info = d.join("New/.kehpt/project.json");
    let before = fs::read(&info).unwrap();
    invoke(
        d,
        &[
            "migrate",
            "work.lrcat",
            "New",
            "--refresh",
            "--write",
            "--expect",
            token,
        ],
        None,
        false,
    );
    let saved = replace_same_stamp(&target);
    invoke(
        d,
        &[&args[..], &["--write", "--expect", token]].concat(),
        None,
        false,
    );
    assert_eq!(fs::read(&info).unwrap(), before);
    assert_ne!(fs::read(&target).unwrap(), saved);
    assert!(!folder.join("a.JPG.kehpt.json").exists());
    fs::write(&target, saved).unwrap();
    let mut legacy: Value = serde_json::from_slice(&before).unwrap();
    legacy.as_object_mut().unwrap().remove("inventory");
    fs::write(&info, legacy.to_string()).unwrap();
    let preview = invoke(d, &args, None, true);
    assert!(!preview["resumeIssues"].as_array().unwrap().is_empty());
    invoke(d, &[&args[..], &["--write"]].concat(), None, false);
    assert!(!folder.join("a.JPG.kehpt.json").exists());
    let refresh = ["migrate", "work.lrcat", "New", "--refresh"];
    let plan = invoke(d, &refresh, None, true);
    invoke(
        d,
        &[
            &refresh[..],
            &["--write", "--expect", plan["plan"].as_str().unwrap()],
        ]
        .concat(),
        None,
        true,
    );
    assert!(folder.join("a.JPG.kehpt.json").is_file());
    assert_eq!(fs::read(&source).unwrap(), fs::read(&target).unwrap());
}

#[test]
fn migration_check_emits_progress_without_paths_and_stops_before_writing() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let stop = d.join("stop");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_kehpt"));
    cmd.current_dir(d)
        .env("HOME", d)
        .env("USERPROFILE", d)
        .env("KEHPT_IMPORT_CANCEL", &stop)
        .env("KEHPT_IMPORT_PROGRESS", "1")
        .args([
            "project",
            "migrate",
            "work.lrcat",
            "New",
            "--root",
            "10=photos",
        ]);
    let output = cmd.output().unwrap();
    assert!(output.status.success());
    let summary = String::from_utf8(output.stderr).unwrap();
    assert!(summary.contains("Checking originals") && summary.contains("\"done\":2"));
    assert!(summary.contains("Reading photo versions") && summary.contains("Locating originals"));
    assert!(!summary.contains("Day 1") && !summary.contains("a.JPG"));
    fs::write(stop, b"stop").unwrap();
    let preview = cmd.output().unwrap();
    assert!(!preview.status.success());
    assert!(String::from_utf8(preview.stderr)
        .unwrap()
        .contains("\"stopped\":true"));
    let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
    let stopped = cmd
        .args(["--write", "--expect", plan["plan"].as_str().unwrap()])
        .output()
        .unwrap();
    assert!(!stopped.status.success());
    assert!(!d.join("New").exists());
}

#[test]
fn paused_copy_preserves_every_companion_and_keeps_local_xmp() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let photo = d.join("photos/Day 1");
    fs::create_dir(photo.join(".greycard")).unwrap();
    for name in [
        "a.JPG.xmp",
        "a.JPG.gcd",
        ".greycard/a.JPG.gcd",
        ".greycard/a.JPG.gcd.other",
    ] {
        fs::write(photo.join(name), name).unwrap();
    }
    pause_migration(d);
    let report = invoke(
        d,
        &["migrate", "work.lrcat", "New", "--resume", "--write"],
        None,
        true,
    );
    assert_eq!(report["companions"], 5);
    let dest = d.join("New/Root-10/Day 1");
    for name in [
        "a.JPG.xmp",
        "a.JPG.gcd",
        ".greycard/a.JPG.gcd",
        ".greycard/a.JPG.gcd.other",
    ] {
        assert_eq!(fs::read_to_string(dest.join(name)).unwrap(), name);
    }
    fs::write(dest.join("a.xmp"), "local").unwrap();
    fs::write(photo.join("a.xmp"), "lightroom").unwrap();
    invoke(
        d,
        &["migrate", "work.lrcat", "New", "--refresh", "--write"],
        None,
        true,
    );
    assert_eq!(fs::read_to_string(dest.join("a.xmp")).unwrap(), "local");
    assert!(walkdir::WalkDir::new(d.join("New/.kehpt/migration"))
        .into_iter()
        .flatten()
        .any(|f| f.file_name() == "a.xmp" && fs::read_to_string(f.path()).unwrap() == "lightroom"));
}
#[test]
fn versions_history_and_snapshots_survive_reopening() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let read = || invoke(d, &["open", "photos"], None, true)["photos"].clone();
    let mut row = read()[0].clone();
    row["settings"] = json!({"exposure":1.25});
    row["snapshots"] = json!({"Evening":{"exposure":1.25}});
    let result = invoke(d, &["save", "photos"], Some(&row), true);
    assert_eq!(result["history"][0]["settings"], json!({}));
    row = read()[0].clone();
    assert_eq!(row["revision"], result["revision"]);
    row["new"] = json!(true);
    row["id"] = json!("local-test");
    row["name"] = json!("Copy");
    row["settings"] = json!({"look":"mono"});
    invoke(d, &["save", "photos"], Some(&row), true);
    let versions = read();
    assert_eq!(versions[0]["settings"]["exposure"], 1.25);
    assert_eq!(versions[1]["settings"]["look"], "mono");
    assert_eq!(versions[1]["snapshots"]["Evening"]["exposure"], 1.25);
    assert_eq!(versions[1]["history"][0]["settings"], json!({}));
    assert_eq!(
        fs::read_dir(d.join("photos/.kehpt/recovery"))
            .unwrap()
            .count(),
        2
    );
}
#[test]
fn installed_presets_and_xmp_load_without_a_catalog() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let folder = d.join("Library/Application Support/Adobe/CameraRaw/Settings/Films");
    fs::create_dir_all(&folder).unwrap();
    let xml = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" xmlns:xmp="http://ns.adobe.com/xap/1.0/"><rdf:Description crs:Exposure2012="+0.50" xmp:Rating="4"/></rdf:RDF>"#;
    fs::write(folder.join("Amber.xmp"), xml).unwrap();
    fs::write(d.join("photos/Day 1/a.xmp"), xml).unwrap();
    let view = invoke(d, &["open", "photos"], None, true);
    assert_eq!(view["photos"][0]["star"], 4);
    assert_eq!(view["photos"][0]["settings"]["exposure"], 0.5);
    assert_eq!(view["presets"][0]["name"], "Amber");
    assert_eq!(view["presets"][0]["group"], "Films");
    assert_eq!(view["presets"][0]["settings"]["exposure"], 0.5);
    assert!(!d.join("photos/.kehpt").exists());
}

#[test]
fn selected_preset_is_portable_and_bad_templates_are_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    fs::write(
        d.join("Film.lrtemplate"),
        "s = { settings = {Exposure2012 = 0.33, ConvertToGrayscale = true} }",
    )
    .unwrap();
    fs::write(d.join("Bad.lrtemplate"), "os.execute('never run')").unwrap();
    invoke(d, &["presets", "photos", "Bad.lrtemplate"], None, false);
    assert!(!d.join("photos/.kehpt").exists());
    invoke(d, &["presets", "photos", "Film.lrtemplate"], None, true);
    fs::rename(d.join("Film.lrtemplate"), d.join("off")).unwrap();
    let library = invoke(d, &["open", "photos"], None, true);
    assert_eq!(
        library["presets"][0]["settings"],
        json!({"look":"mono","exposure":0.33})
    );
}

fn write_batch(d: &Path, args: &[&str], selected: Option<&Value>, plan: &Value, ok: bool) -> Value {
    let mut command = args.to_vec();
    command.extend(["--write", "--expect", plan["plan"].as_str().unwrap()]);
    invoke(d, &command, selected, ok)
}
#[test]
fn portable_delivery_binds_the_review_to_visible_versions_and_destination() {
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
    let rows = invoke(d, &["open", "New"], None, true)["photos"].clone();
    let selected = json!([rows[1], rows[0]]);
    let args = ["deliver", "New", "Selects", "--selection"];
    let check = invoke(d, &args, Some(&selected), true);
    assert_eq!(check["count"], 2);
    assert!(!d.join("Selects").exists());
    write_batch(d, &args, Some(&rows), &check, false);
    write_batch(
        d,
        &["deliver", "New", "Other", "--selection"],
        Some(&selected),
        &check,
        false,
    );
    invoke(d, &args, Some(&json!([rows[0], rows[0]])), false);
    invoke(d, &["deliver", "New", "New/Inside", "--all"], None, false);
    assert!(!d.join("Selects").exists());
    let result = write_batch(d, &args, Some(&selected), &check, true);
    assert_eq!(result["written"], true);
    invoke(d, &["export", "New", "film.jpg"], Some(&rows[1]), true);
    assert_eq!(
        fs::read(d.join("film.jpg")).unwrap(),
        fs::read(d.join("Selects/photo-000001.jpg")).unwrap()
    );
    assert_ne!(
        fs::read(d.join("film.jpg")).unwrap(),
        fs::read(d.join("Selects/photo-000002.jpg")).unwrap()
    );
    write_batch(d, &args, Some(&selected), &check, false);
    assert_eq!(
        invoke(d, &["deliver", "New", "Picks"], None, true)["count"],
        1
    );
    assert_eq!(
        invoke(
            d,
            &["deliver", "New", "Stars", "--all", "--min-stars", "4"],
            None,
            true
        )["count"],
        1
    );
    let mut reject = rows[1].clone();
    reject["flag"] = json!(-1);
    invoke(d, &["save", "New"], Some(&reject), true);
    assert_eq!(
        invoke(d, &["deliver", "New", "Others", "--all"], None, true)["count"],
        1
    );
    invoke(
        d,
        &["deliver", "New", "Stale", "--selection"],
        Some(&selected),
        false,
    );
}
#[test]
fn portable_proofs_keep_versions_private_and_review_changed_edits_after_a_move() {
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
    let args = [
        "deliver",
        "New",
        "Proofs",
        "--all",
        "--proof",
        "<script>unsafe</script>",
    ];
    let check = invoke(d, &args, None, true);
    let proof = write_batch(d, &args, None, &check, true);
    let manifest = fs::read_to_string(d.join("Proofs/manifest.json")).unwrap();
    let page = fs::read_to_string(d.join("Proofs/index.html")).unwrap();
    for content in [&manifest, &page] {
        for private in ["Root-10", "a.JPG", "Travel", "Weddings", "lr-5", "Day 1"] {
            assert!(!content.contains(private));
        }
    }
    assert!(!page.contains("<script>unsafe</script>"));
    assert!(page.contains(proof["gallery"].as_str().unwrap()));
    assert_eq!(proof["edge"], 2048);
    fs::rename(d.join("New"), d.join("Moved")).unwrap();
    let reply = d.join("client.json");
    let select = |files: Value| {
        fs::write(
            &reply,
            json!({"gallery_id":proof["gallery"],"favourites":files}).to_string(),
        )
        .unwrap()
    };
    let back = ["deliver", "Moved", "Final", "--favourites", "client.json"];
    for invalid in [
        json!([]),
        json!(["photo-000002.jpg", "photo-000002.jpg"]),
        json!(["../a.JPG"]),
        json!(["photo-000003.jpg"]),
    ] {
        select(invalid);
        invoke(d, &back, None, false);
    }
    select(json!(["photo-000002.jpg"]));
    let clean = invoke(d, &back, None, true);
    assert_eq!(clean["count"], 1);
    assert_eq!(clean["returned"][0]["id"], "lr-6");
    assert_eq!(clean["changed"], json!([]));
    let mut row = invoke(d, &["open", "Moved"], None, true)["photos"][1].clone();
    row["settings"] = json!({"exposure":-0.75});
    invoke(d, &["save", "Moved"], Some(&row), true);
    write_batch(d, &back, None, &clean, false);
    assert!(!d.join("Final").exists());
    let revised = invoke(d, &back, None, true);
    assert_eq!(revised["changed"][0]["version"], "Film");
    select(json!(["photo-000001.jpg"]));
    write_batch(d, &back, None, &revised, false);
    select(json!(["photo-000002.jpg"]));
    write_batch(d, &back, None, &revised, true);
    invoke(d, &["export", "Moved", "expected.jpg"], Some(&row), true);
    assert_eq!(
        fs::read(d.join("Final/photo-000001.jpg")).unwrap(),
        fs::read(d.join("expected.jpg")).unwrap()
    );
    assert!(!d.join("Final/photo-000002.jpg").exists());
    assert!(!d.join("Moved/.kehpt.db").exists());
}
#[test]
fn changed_returns_mix_verified_proofs_and_current_edits_without_rewriting_versions() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let folder = d.join("photos");
    fs::create_dir(&folder).unwrap();
    for file in ["A.jpg", "B.jpg", "C.jpg"] {
        image::RgbImage::from_pixel(64, 48, image::Rgb([73, 92, 118]))
            .save(folder.join(file))
            .unwrap();
    }
    let open = || {
        invoke(d, &["open", "photos"], None, true)["photos"]
            .as_array()
            .unwrap()
            .clone()
    };
    assert_eq!(open().len(), 3);
    for mut row in open() {
        row["settings"] = json!({"exposure":0.5});
        if row["path"] == "A.jpg" {
            row["snapshots"] = json!({"Proof":{"exposure":0.5}});
        }
        invoke(d, &["save", "photos"], Some(&row), true);
    }
    let proof = ["deliver", "photos", "Gallery", "--all", "--proof", "Test"];
    let first = invoke(d, &proof, None, true);
    let issued = write_batch(d, &proof, None, &first, true);
    let reply = |files: Value| {
        fs::write(
            d.join("list.json"),
            json!({
                "gallery_id":issued["gallery"],"favourites":files,
                "settings":{"exposure":4},"proofed":[0,1]
            })
            .to_string(),
        )
        .unwrap()
    };
    reply(json!([
        "photo-000002.jpg",
        "photo-000003.jpg",
        "photo-000001.jpg"
    ]));
    for mut row in open() {
        if row["path"] == "C.jpg" {
            continue;
        }
        row["settings"] = json!({"exposure":-0.75});
        invoke(d, &["save", "photos"], Some(&row), true);
    }
    // Simulate history rolling off one version while its snapshot survives.
    let a = folder.join("A.jpg.kehpt.json");
    let mut doc: Value = serde_json::from_slice(&fs::read(&a).unwrap()).unwrap();
    doc["versions"][0]["history"] = json!([]);
    fs::write(&a, doc.to_string()).unwrap();
    let before = open();
    let args = ["deliver", "photos", "Final", "--favourites", "list.json"];
    let check = invoke(d, &args, None, true);
    assert_eq!(check["proofed"], 0);
    assert_eq!(check["changed"][0]["index"], 0);
    assert!(check["changed"][0]["previous"]["history"].is_number());
    assert_eq!(check["changed"][1]["index"], 2);
    assert_eq!(check["changed"][1]["previous"]["snapshot"], "Proof");
    let mut selected = args.to_vec();
    selected.push("--proof-choices");
    let choose = |indices: Value| json!({"review":check["review"],"proofed":indices});
    for bad in [json!([1]), json!([2, 2]), json!([3])] {
        invoke(d, &selected, Some(&choose(bad)), false);
    }
    let data = choose(json!([2]));
    let mixed = invoke(d, &selected, Some(&data), true);
    assert_ne!(mixed["plan"], check["plan"]);
    assert_eq!(mixed["proofed"], 1);
    write_batch(d, &selected, Some(&choose(json!([0]))), &mixed, false);
    write_batch(d, &args, None, &mixed, false);
    reply(json!([
        "photo-000001.jpg",
        "photo-000003.jpg",
        "photo-000002.jpg"
    ]));
    invoke(d, &selected, Some(&data), false);
    reply(json!([
        "photo-000002.jpg",
        "photo-000003.jpg",
        "photo-000001.jpg"
    ]));
    assert!(!d.join("Final").exists());
    write_batch(d, &selected, Some(&data), &mixed, true);
    let bytes = |dir: &str, i| fs::read(d.join(format!("{dir}/photo-{i:06}.jpg"))).unwrap();
    assert_eq!(bytes("Final", 3), bytes("Gallery", 1));
    assert_eq!(bytes("Final", 2), bytes("Gallery", 3));
    assert_ne!(bytes("Final", 1), bytes("Gallery", 2));
    let all = [
        "deliver",
        "photos",
        "Proofed",
        "--favourites",
        "list.json",
        "--as-proofed",
    ];
    let verified = invoke(d, &all, None, true);
    assert_eq!(verified["proofed"], 2);
    write_batch(d, &all, None, &verified, true);
    assert_eq!(bytes("Proofed", 1), bytes("Gallery", 2));
    assert_eq!(open(), before);
    doc["versions"][0]["snapshots"] = json!({});
    fs::write(&a, doc.to_string()).unwrap();
    let fallback = invoke(
        d,
        &["deliver", "photos", "New", "--favourites", "list.json"],
        None,
        true,
    );
    assert!(fallback["changed"][1]["previous"].is_null());
    invoke(
        d,
        &[
            "deliver",
            "photos",
            "New",
            "--favourites",
            "list.json",
            "--as-proofed",
        ],
        None,
        false,
    );
    assert!(!d.join("New").exists());
}
#[test]
#[ignore = "Builds a gallery of 1,000 JPEGs and reviews 10,000 historical adjustments"]
fn large_proof_return_review() {
    const N: usize = 1000;
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let folder = d.join("photos");
    fs::create_dir(&folder).unwrap();
    let first = folder.join("0000.jpg");
    image::RgbImage::from_pixel(32, 24, image::Rgb([105, 112, 123]))
        .save(&first)
        .unwrap();
    let mut row = invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    row["settings"] = json!({"exposure":-0.5});
    invoke(d, &["save", "photos"], Some(&row), true);
    let side = folder.join("0000.jpg.kehpt.json");
    for i in 1..N {
        fs::copy(&first, folder.join(format!("{i:04}.jpg"))).unwrap();
        fs::copy(&side, folder.join(format!("{i:04}.jpg.kehpt.json"))).unwrap();
    }
    let args = [
        "deliver", "photos", "Gallery", "--all", "--proof", "Thousand",
    ];
    let plan = invoke(d, &args, None, true);
    let proof = write_batch(d, &args, None, &plan, true);
    let mut doc: Value = serde_json::from_slice(&fs::read(side).unwrap()).unwrap();
    let v = &mut doc["versions"][0];
    v["history"] = Value::Array(
        (0..10)
            .map(|i| {
                json!({
                    "name":format!("Step {i}"), "settings":{"exposure":i as f64/10.0 - 0.5}
                })
            })
            .collect(),
    );
    v["settings"] = json!({"exposure":0.5});
    let data = serde_json::to_vec(&doc).unwrap();
    for i in 0..N {
        fs::write(folder.join(format!("{i:04}.jpg.kehpt.json")), &data).unwrap();
    }
    let favourites: Vec<_> = (1..=N).rev().map(|i| format!("photo-{i:06}.jpg")).collect();
    fs::write(
        d.join("list.json"),
        json!({"gallery_id":proof["gallery"],"favourites":favourites}).to_string(),
    )
    .unwrap();
    let started = std::time::Instant::now();
    let review = invoke(
        d,
        &[
            "deliver",
            "photos",
            "Final",
            "--favourites",
            "list.json",
            "--as-proofed",
        ],
        None,
        true,
    );
    let elapsed = started.elapsed();
    assert_eq!(review["proofed"], N);
    assert_eq!(review["returned"][0]["path"], "0999.jpg");
    assert_eq!(review["returned"][N - 1]["path"], "0000.jpg");
    assert_eq!(review["changed"].as_array().unwrap().len(), N);
    for row in review["changed"].as_array().unwrap() {
        assert_eq!(row["previous"], json!({"history":0}));
    }
    assert!(!d.join("Final").exists());
    eprintln!("Verified {N} changed favourites, 10 history entries each, {elapsed:?}, {} bytes of review data",
        serde_json::to_vec(&review).unwrap().len());
}

#[test]
fn failed_or_cancelled_delivery_never_publishes_a_partial_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    fs::write(d.join("photos/z.jpg"), b"not an image").unwrap();
    let args = ["deliver", "photos", "Output", "--all", "--proof", "Gallery"];
    let check = invoke(d, &args, None, true);
    write_batch(d, &args, None, &check, false);
    assert!(!d.join("Output").exists());
    assert!(!d.join("photos/.kehpt/proofs").exists());
    assert!(!fs::read_dir(d).unwrap().flatten().any(|f| f
        .file_name()
        .to_string_lossy()
        .starts_with(".kehpt-delivery-")));
    fs::write(d.join("stop"), b"stop").unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_kehpt"))
        .current_dir(d)
        .env("KEHPT_IMPORT_CANCEL", d.join("stop"))
        .arg("project")
        .args(args)
        .args(["--write", "--expect", check["plan"].as_str().unwrap()])
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("Stopped before publishing"));
    assert!(!d.join("Output").exists());
}

#[test]
fn suggestions_protect_decisions_and_never_write_a_cull() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let folder = d.join("photos/Day 1");
    for (name, color) in [
        ("frame1000.jpg", [240, 110, 10]),
        ("frame9000.jpg", [0, 40, 180]),
    ] {
        image::RgbImage::from_pixel(80, 50, image::Rgb(color))
            .save(folder.join(name))
            .unwrap();
    }
    let open = || invoke(d, &["open", "photos"], None, true);
    let entries = open();
    for (suffix, key, value) in [("a.JPG", "flag", -1), ("frame1000.jpg", "star", 2)] {
        let mut photo = entries["photos"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["path"].as_str().unwrap().ends_with(suffix))
            .unwrap()
            .clone();
        photo[key] = json!(value);
        invoke(d, &["save", "photos"], Some(&photo), true);
    }
    let before = open();
    let bytes = fs::read(folder.join("a.JPG.kehpt.json")).unwrap();
    let result = invoke(
        d,
        &[
            "suggest", "photos", "--target", "100", "--genre", "portrait",
        ],
        None,
        true,
    );
    let rows = result["analysis"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    for row in rows {
        let free = row["path"] == "Day 1/frame9000.jpg";
        assert_eq!(row["suggested"], free, "{row}");
        assert_eq!(row["protected"], !free);
        assert!(row["sharpness"].is_number() && row["score"].is_number());
    }
    let rerun = invoke(
        d,
        &[
            "suggest", "photos", "--target", "100", "--genre", "portrait",
        ],
        None,
        true,
    );
    assert_eq!(rerun["analysis"], result["analysis"]);
    assert_eq!(rerun["reused_scores"], 3);
    let cache = fs::read_dir(d.join(".kehpt/darkroom"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|p| p.extension().is_some_and(|v| v == "json"))
        .unwrap();
    fs::write(cache, b"partial").unwrap();
    let retry = invoke(
        d,
        &[
            "suggest", "photos", "--target", "100", "--genre", "portrait",
        ],
        None,
        true,
    );
    assert_eq!(retry["analysis"], result["analysis"]);
    assert_eq!(retry["reused_scores"], 2);
    let cancel = d.join("stop");
    fs::write(&cancel, b"").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_kehpt"))
        .current_dir(d)
        .env("HOME", d)
        .env("USERPROFILE", d)
        .env("KEHPT_IMPORT_CANCEL", cancel)
        .args(["project", "suggest", "photos"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("Analysis stopped"));
    assert_eq!(open(), before);
    assert_eq!(fs::read(folder.join("a.JPG.kehpt.json")).unwrap(), bytes);
    assert_eq!(fs::read(folder.join("a.xmp")).unwrap(), b"foreign");
    assert!(!folder.join("frame9000.jpg.kehpt.json").exists());
    assert!(!d.join("photos/.kehpt.db").exists());
    assert!(!d.join("photos/.kehpt_previews").exists());
}

#[test]
fn imported_mixer_and_point_curves_survive_portable_edits_and_export() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    fs::write(d.join("Coast.lrtemplate"),"s = { settings = { HueAdjustmentAqua = -22, SaturationAdjustmentBlue = 14, LuminanceAdjustmentRed = 23, ToneCurvePV2012Red = {0,40,125,145,255,240}, ToneCurvePV2012 = {0,5,160,155,255,246} } }").unwrap();
    invoke(d, &["presets", "photos", "Coast.lrtemplate"], None, true);
    let v = invoke(d, &["open", "photos"], None, true);
    let mut row = v["photos"][0].clone();
    invoke(d, &["export", "photos", "before.jpg"], Some(&row), true);
    row["settings"] = v["presets"][0]["settings"].clone();
    assert_eq!(row["settings"]["hue_aqua"], -22);
    assert_eq!(row["settings"]["saturation_blue"], 14);
    assert_eq!(row["settings"]["luminance_red"], 23);
    assert_eq!(row["settings"]["point_curves"]["red"][1], json!([125, 145]));
    row["settings"]["point_curves"]["rgb"][1] = json!([128, 180]);
    invoke(d, &["save", "photos"], Some(&row), true);
    let after = invoke(d, &["open", "photos"], None, true);
    assert_eq!(after["photos"][0]["settings"], row["settings"]);
    invoke(
        d,
        &["export", "photos", "after.jpg"],
        Some(&after["photos"][0]),
        true,
    );
    assert_ne!(
        fs::read(d.join("before.jpg")).unwrap(),
        fs::read(d.join("after.jpg")).unwrap()
    );
    let mut next = after["photos"][0].clone();
    next["settings"]["hue_aqua"] = json!(5);
    let result = invoke(d, &["save", "photos"], Some(&next), true);
    assert_eq!(result["history"][1]["name"], "Before aqua hue");
    let mut reset = invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    reset["settings"]
        .as_object_mut()
        .unwrap()
        .remove("point_curves");
    let result = invoke(d, &["save", "photos"], Some(&reset), true);
    assert_eq!(result["history"][2]["name"], "Before point curves");
}

fn preview(d: &Path, row: &Value, args: &[&str]) -> image::RgbImage {
    let mut flags = vec!["--edge", "128"];
    flags.extend_from_slice(args);
    image::load_from_memory(&pixels(d, row, "preview", &flags))
        .unwrap()
        .into_rgb8()
}
fn pixels(d: &Path, row: &Value, sub: &str, args: &[&str]) -> Vec<u8> {
    project_pixels(d, "photos", row, sub, args)
}
fn project_pixels(d: &Path, folder: &str, row: &Value, sub: &str, args: &[&str]) -> Vec<u8> {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_kehpt"))
        .current_dir(d)
        .env("HOME", d)
        .env("USERPROFILE", d)
        .args(["project", sub, folder])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    cmd.stdin
        .take()
        .unwrap()
        .write_all(row.to_string().as_bytes())
        .unwrap();
    let out = cmd.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}
#[test]
fn linear_ramps_and_channel_limits_agree_in_fit_and_native_detail() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    fs::create_dir(d.join("photos")).unwrap();
    // Unprofiled sRGB TIFF. Each patch is 2x2 so reducing by two averages
    // identical samples and tests colour without any spatial differences.
    let patches = image::ImageBuffer::from_fn(512, 8, |x, y| {
        let v = (x / 2 * 257) as u16;
        let mut rgb = [v; 3];
        if y >= 2 {
            rgb = [32768; 3];
            rgb[(y / 2 - 1) as usize] = v;
        }
        image::Rgb(rgb)
    });
    patches.save(d.join("photos/ramp.tif")).unwrap();
    let mut row = invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    for ev in [-2, 0, 2] {
        row["settings"] = json!({"linear":{},"exposure":ev});
        let full = pixels(d, &row, "detail", &[]);
        let fit = pixels(d, &row, "detail", &["--edge", "256"]);
        assert_eq!(&fit[..4], b"KHP1");
        assert_eq!(fit.len(), 12 + 256 * 4 * 3);
        for (i, pixel) in fit[12..].as_chunks::<3>().0.iter().enumerate() {
            let (x, y) = (i % 256 * 2, i / 256 * 2);
            let offset = 12 + (y * 512 + x) * 3;
            assert_eq!(pixel, &full[offset..offset + 3]);
            for (v, actual) in patches[(x as u32, y as u32)].0.iter().zip(pixel) {
                let code = f64::from(*v) / 65535.;
                let light = if code <= 0.04045 {
                    code / 12.92
                } else {
                    ((code + 0.055) / 1.055).powf(2.4)
                };
                let scaled = light * 2f64.powi(ev);
                let expected = if scaled <= 0.0031308 {
                    12.92 * scaled
                } else {
                    1.055 * scaled.powf(1. / 2.4) - 0.055
                };
                let reference = (expected * 255.).round() as u8;
                assert!(
                    actual.abs_diff(reference) <= 1,
                    "EV {ev} input {v}: {actual} vs {reference}"
                );
            }
        }
    }
    for invalid in ["0", "63", "1601"] {
        invoke(
            d,
            &["detail", "photos", "--edge", invalid],
            Some(&row),
            false,
        );
    }
}

#[test]
fn detail_pixels_match_the_entire_delivery_before_jpeg_encoding() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    fs::create_dir(d.join("photos")).unwrap();
    let path = d.join("photos/texture.tif");
    let source = image::RgbImage::from_fn(1801, 253, |x, y| {
        image::Rgb([
            (x % 255) as u8,
            (y % 255) as u8,
            if x % 2 == 0 { 10 } else { 240 },
        ])
    });
    source.save(&path).unwrap();
    let mut row = invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    let before = pixels(d, &row, "detail", &[]);
    assert_eq!(&before[..4], b"KHP1");
    assert_eq!(&before[4..8], &1801_u32.to_le_bytes());
    assert_eq!(&before[8..12], &253_u32.to_le_bytes());
    assert_eq!(&before[12..], source.as_raw());
    row["settings"] = json!({"linear":{"tint":-4,"rolloff":71},"contrast":1.2,"grain":38,"gradients":[{"shape":"linear","start":[0.2,0.5],"end":[0.5,0.5],"invert":false,"feather":100,"exposure":1.0,"saturation":0}],
        "spots":[{"mode":"clone","x":0.58,"y":0.5,"source_x":0.78,"source_y":0.5,"radius":0.08,"opacity":1.0}]});
    let rgb = pixels(d, &row, "detail", &[]);
    let overlay = pixels(d, &row, "detail", &["--overlay", "0"]);
    assert_ne!(rgb, overlay);
    assert_ne!(rgb, before);
    invoke(d, &["export", "photos", "export.jpg"], Some(&row), true);
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 93)
        .encode(&rgb[12..], 1801, 253, image::ExtendedColorType::Rgb8)
        .unwrap();
    assert_eq!(jpeg, fs::read(d.join("export.jpg")).unwrap());
    assert!(!d.join("photos/texture.tif.kehpt.json").exists());
    invoke(
        d,
        &["detail", "photos", "--overlay", "1"],
        Some(&row),
        false,
    );
    row["source"] = json!("outdated");
    invoke(d, &["detail", "photos"], Some(&row), false);
}
#[test]
fn luminance_mask_reopens_and_matches_detail_export_and_client_proof() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::create_dir(d.join("photos")).unwrap();
    let path = d.join("photos/zones.tif");
    image::RgbImage::from_fn(192, 64, |x, _| {
        image::Rgb([[32u8, 128, 224][(x / 64) as usize]; 3])
    })
    .save(&path)
    .unwrap();
    let before = fs::read(&path).unwrap();
    let open = || invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    let mut row = open();
    let mask = json!({"shape":"luminance","luminance":{"low":35,"high":65,"fade":10},
        "invert":false,"feather":55,"exposure":1.,"saturation":0});
    row["settings"] = json!({"gradients":[mask]});
    row["snapshots"] = json!({"Middle":row["settings"]});
    invoke(d, &["save", "photos"], Some(&row), true);
    let mut saved = open();
    assert_eq!(saved["settings"], row["settings"]);
    assert_eq!(saved["snapshots"], row["snapshots"]);
    let check = |im: &image::RgbImage| {
        for (n, expected) in [32, 176, 224].into_iter().enumerate() {
            let sample = im[((1 + 2 * n as u32) * im.width() / 6, im.height() / 2)];
            assert!(
                sample.0.iter().all(|v| v.abs_diff(expected) <= 3),
                "{sample:?}"
            );
        }
    };
    check(&preview(d, &saved, &[]));
    let detail = pixels(d, &saved, "detail", &[]);
    let overlay = pixels(d, &saved, "detail", &["--overlay", "0"]);
    assert_eq!(detail.len(), 12 + 192 * 64 * 3);
    assert_eq!(overlay.len(), detail.len());
    for (x, (pixel, tinted)) in detail[12..]
        .as_chunks::<3>()
        .0
        .iter()
        .zip(overlay[12..].as_chunks::<3>().0)
        .enumerate()
    {
        if (64..128).contains(&(x % 192)) {
            assert!(tinted[0] > pixel[0] && tinted[1] < pixel[1]);
        } else {
            assert_eq!(pixel, tinted);
        }
    }
    invoke(d, &["export", "photos", "zones.jpg"], Some(&saved), true);
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 93)
        .encode(&detail[12..], 192, 64, image::ExtendedColorType::Rgb8)
        .unwrap();
    assert!(jpeg == fs::read(d.join("zones.jpg")).unwrap());
    let args = ["deliver", "photos", "Gallery", "--all", "--proof", "Zones"];
    let plan = invoke(d, &args, None, true);
    let gallery = write_batch(d, &args, None, &plan, true);
    check(
        &image::open(d.join("Gallery/photo-000001.jpg"))
            .unwrap()
            .into_rgb8(),
    );
    fs::write(
        d.join("client.json"),
        json!({"gallery_id":gallery["gallery"],"favourites":["photo-000001.jpg"]}).to_string(),
    )
    .unwrap();
    let review = ["deliver", "photos", "Final", "--favourites", "client.json"];
    assert_eq!(invoke(d, &review, None, true)["changed"], json!([]));
    let range = &mut saved["settings"]["gradients"][0]["luminance"];
    range["low"] = json!(90);
    invoke(d, &["save", "photos"], Some(&saved), false);
    assert_eq!(open()["settings"], row["settings"]);
    saved["settings"]["gradients"][0]["luminance"]["low"] = json!(0);
    invoke(d, &["save", "photos"], Some(&saved), true);
    assert_eq!(
        invoke(d, &review, None, true)["changed"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn portable_masks_and_repairs_render_in_previews_exports_and_proof_returns() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    seed(d);
    let path = d.join("photos/Day 1/a.JPG");
    let mut sky = image::RgbImage::from_pixel(256, 128, image::Rgb([80, 80, 80]));
    for y in 48..80 {
        for x in 185..215 {
            sky.put_pixel(x, y, image::Rgb([220, 220, 220]));
        }
    }
    sky.save(&path).unwrap();
    let source = fs::read(&path).unwrap();
    let open = || invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    let mut row = open();
    let mask = json!({"shape":"linear","start":[0.2,0.5],"end":[0.5,0.5],"invert":false,
                    "feather":100,"exposure":1.0,"saturation":0});
    let spot = json!({"mode":"clone","x":0.58,"y":0.5,"source_x":0.78,"source_y":0.5,"radius":0.08,"opacity":1.0});
    row["settings"] = json!({"gradients":[mask],"spots":[spot]});
    row["snapshots"] = json!({"Dawn":row["settings"]});
    for bad in [
        json!({"gradients":vec![mask.clone();9]}),
        json!({"spots":[{"mode":"invalid"}]}),
        json!({"gradients":[{"shape":"matte"}]}),
    ] {
        let mut copy = row.clone();
        copy["settings"] = bad;
        invoke(d, &["save", "photos"], Some(&copy), false);
    }
    assert!(!d.join("photos/Day 1/a.JPG.kehpt.json").exists());
    invoke(d, &["save", "photos"], Some(&row), true);
    let mut saved = open();
    assert_eq!(saved["settings"], row["settings"]);
    assert_eq!(saved["snapshots"], row["snapshots"]);
    let check_pixels = |im: &image::RgbImage| {
        let px = |x: f32| im[((x * im.width() as f32) as u32, im.height() / 2)][0];
        assert!(px(0.1) > 100 && px(0.58) > 180 && px(0.94) < 90);
    };
    check_pixels(&preview(d, &saved, &[]));
    let overlay = preview(d, &saved, &["--overlay", "0"]);
    let c = overlay[(10, 32)];
    assert!(c[0] > c[1] + 70);
    invoke(d, &["export", "photos", "full.jpg"], Some(&saved), true);
    let im = image::open(d.join("full.jpg")).unwrap().into_rgb8();
    check_pixels(&im);
    assert!(im[(20, 64)][0].abs_diff(im[(20, 64)][1]) < 4);
    let args = ["deliver", "photos", "Gallery", "--all", "--proof", "Dawn"];
    let check = invoke(d, &args, None, true);
    let gallery = write_batch(d, &args, None, &check, true);
    check_pixels(
        &image::open(d.join("Gallery/photo-000001.jpg"))
            .unwrap()
            .into_rgb8(),
    );
    fs::write(
        d.join("client.json"),
        json!({"gallery_id":gallery["gallery"],"favourites":["photo-000001.jpg"]}).to_string(),
    )
    .unwrap();
    let review = ["deliver", "photos", "Final", "--favourites", "client.json"];
    assert_eq!(invoke(d, &review, None, true)["changed"], json!([]));
    saved["settings"]["gradients"][0]["invert"] = json!(true);
    invoke(d, &["save", "photos"], Some(&saved), true);
    assert_eq!(
        invoke(d, &review, None, true)["changed"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let mut saved = open();
    saved["settings"]["gradients"][0]["invert"] = json!(false);
    saved["settings"]["spots"][0]["mode"] = json!("heal");
    invoke(d, &["save", "photos"], Some(&saved), true);
    assert_eq!(
        invoke(d, &review, None, true)["changed"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(fs::read(&path).unwrap(), source);
    assert!(!d.join("photos/.kehpt.db").exists());
}

#[test]
fn stored_subject_assets_are_portable_verified_and_model_independent() {
    use sha2::{Digest, Sha256};
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let mut row = invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    // The absent model must leave both the version and asset store untouched.
    invoke(d, &["mask", "photos"], Some(&row), false);
    assert!(!d.join("photos/.kehpt").exists());
    let alpha: Vec<u8> = (0..512 * 320)
        .map(|i| if i % 512 < 256 { 255 } else { 0 })
        .collect();
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(&alpha).unwrap();
    let data = serde_json::to_vec(
        &json!({"width":512,"height":320,"zlib":base64::encode(encoder.finish().unwrap())}),
    )
    .unwrap();
    let id = format!("{:x}", Sha256::digest(&data));
    let rel = format!(".kehpt/masks/{id}.json");
    let mask = json!({"shape":"matte","asset":id,"exposure":1.0,"invert":false,"saturation":0,"feather":60});
    row["settings"] = json!({"gradients":[mask]});
    invoke(d, &["save", "photos"], Some(&row), false);
    fs::create_dir_all(d.join("photos/.kehpt/masks")).unwrap();
    fs::write(d.join("photos").join(&rel), &data).unwrap();
    let mut unsafe_input = row.clone();
    unsafe_input["settings"]["gradients"][0]["asset"] = json!("../../untrusted");
    invoke(d, &["save", "photos"], Some(&unsafe_input), false);
    invoke(d, &["save", "photos"], Some(&row), true);
    invoke(d, &["export", "photos", "original.jpg"], Some(&row), true);
    fs::rename(d.join("photos"), d.join("Relocated")).unwrap();
    let moved = invoke(d, &["open", "Relocated"], None, true)["photos"][0].clone();
    invoke(
        d,
        &["export", "Relocated", "reopened.jpg"],
        Some(&moved),
        true,
    );
    assert_eq!(
        fs::read(d.join("original.jpg")).unwrap(),
        fs::read(d.join("reopened.jpg")).unwrap()
    );
    let jpg = image::open(d.join("reopened.jpg")).unwrap().into_rgb8();
    assert!(jpg[(10, 22)][0] > jpg[(52, 22)][0] + 20);
    let args = ["deliver", "Relocated", "Client", "--all"];
    let plan = invoke(d, &args, None, true);
    fs::write(d.join("Relocated").join(&rel), b"changed").unwrap();
    write_batch(d, &args, None, &plan, false);
    assert!(!d.join("Client").exists());
    invoke(
        d,
        &["export", "Relocated", "damaged.jpg"],
        Some(&moved),
        false,
    );
    assert!(!d.join("damaged.jpg").exists());
    fs::remove_file(d.join("Relocated/Day 1/a.JPG.kehpt.json")).unwrap();
    let check = || invoke(d, &["restore", "Relocated"], None, true);
    assert_eq!(check()["choices"], json!([]));
    assert_eq!(check()["invalid"], 1);
    fs::write(d.join("Relocated").join(&rel), &data).unwrap();
    let usable = check();
    let token = usable["choices"][0]["plan"].as_str().unwrap();
    fs::remove_file(d.join("Relocated").join(&rel)).unwrap();
    invoke(
        d,
        &["restore", "Relocated", "--write", "--expect", token],
        None,
        false,
    );
    assert!(!d.join("Relocated/Day 1/a.JPG.kehpt.json").exists());
}

#[test]
fn linear_colour_samples_full_precision_and_survives_delivery() {
    let temp = tempfile::tempdir().unwrap();
    let d = temp.path();
    fs::create_dir(d.join("photos")).unwrap();
    let path = d.join("photos/grey.tiff");
    // The grey patch is just nine pixels across in the original. Sampling
    // a 128px proof instead would include the surrounding black.
    let image = image::ImageBuffer::from_fn(512, 256, |x, y| {
        image::Rgb(
            if (252..=260).contains(&x) && (124..=132).contains(&y) || x < 128 {
                [42000u16, 30000, 26000]
            } else if x >= 384 {
                [65535; 3]
            } else {
                [0; 3]
            },
        )
    });
    image.save(&path).unwrap();
    let bytes = fs::read(&path).unwrap();
    let open = || invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    let mut row = open();
    for x in ["0.4", "1", "1.1", "NaN"] {
        invoke(d, &["neutral", "photos", x, "0.5"], Some(&row), false);
    }
    let sampled = invoke(d, &["neutral", "photos", "0.5", "0.5"], Some(&row), true);
    let gains = &sampled["gains"];
    assert!(gains[0].as_f64().unwrap() < 0.7 && gains[2].as_f64().unwrap() > 1.4);
    for invalid in [
        json!(null),
        json!({"gains":[1.,0.,1.]}),
        json!({"tint":105}),
        json!({"warmth":1.2}),
        json!({"rolloff":101}),
        json!({"file":"other.tif"}),
    ] {
        row["settings"] = json!({"linear":invalid});
        invoke(d, &["save", "photos"], Some(&row), false);
    }
    assert!(!d.join("photos/grey.tiff.kehpt.json").exists());
    row["settings"] = json!({"linear":sampled,"exposure":1.0});
    invoke(d, &["save", "photos"], Some(&row), true);
    let mut saved = open();
    assert_eq!(saved["settings"], row["settings"]);
    let check = |rgb: image::RgbImage| {
        let [r, g, b] = rgb[(rgb.width() / 8, rgb.height() / 2)].0;
        // Original linear Y is about 0.22. One stop gives sRGB ~176.
        assert!(
            (168..=183).contains(&r) && r.abs_diff(g) < 4 && r.abs_diff(b) < 4,
            "{r} {g} {b}"
        );
    };
    check(preview(d, &saved, &[]));
    let cache = fs::read_dir(d.join(".kehpt/linear-previews"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let mut data = fs::read(&cache).unwrap();
    data[72..].fill(0);
    fs::write(&cache, &data).unwrap();
    check(preview(d, &saved, &[]));
    assert_ne!(fs::read(cache).unwrap(), data);
    invoke(d, &["export", "photos", "full.jpg"], Some(&saved), true);
    check(image::open(d.join("full.jpg")).unwrap().into_rgb8());
    let args = ["deliver", "photos", "Print", "--all", "--proof", "Grey"];
    let plan = invoke(d, &args, None, true);
    let gallery = write_batch(d, &args, None, &plan, true);
    check(
        image::open(d.join("Print/photo-000001.jpg"))
            .unwrap()
            .into_rgb8(),
    );
    fs::write(
        d.join("client.json"),
        json!({"gallery_id":gallery["gallery"],"favourites":["photo-000001.jpg"]}).to_string(),
    )
    .unwrap();
    let review = ["deliver", "photos", "Final", "--favourites", "client.json"];
    assert_eq!(invoke(d, &review, None, true)["changed"], json!([]));
    saved["settings"]["linear"]["warmth"] = json!(65);
    saved["settings"]["linear"]["tint"] = json!(30);
    saved["settings"]["linear"]["rolloff"] = json!(96);
    let im = preview(d, &saved, &[]);
    let [r, g, b] = im[(16, 32)].0;
    assert!(r > g && g > b);
    assert!(im[(112, 32)][0] < 248);
    invoke(d, &["save", "photos"], Some(&saved), true);
    assert_eq!(
        invoke(d, &review, None, true)["changed"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(open()["history"][1]["name"], "Before linear colour edit");
    assert_eq!(fs::read(&path).unwrap(), bytes);
    fs::write(path, "changed").unwrap();
    invoke(d, &["neutral", "photos", "0.5", "0.5"], Some(&saved), false);
}

#[test]
fn reconnect_recovers_all_versions_and_refresh_follows_the_photo() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let run = |args: &[&str]| invoke(d, args, None, true);
    run(&[
        "migrate",
        "work.lrcat",
        "New",
        "--root",
        "10=photos",
        "--write",
    ]);
    let project = d.join("New");
    let original = project.join("Root-10/Day 1/a.JPG");
    let old = project.join("Root-10/Day 1/a.JPG.kehpt.json");
    let before = fs::read(&old).unwrap();
    let new = project.join("Edited/Portrait.jpg");
    fs::create_dir(project.join("Edited")).unwrap();
    fs::rename(&original, &new).unwrap();
    let destination = project.join("Edited/Portrait.jpg.kehpt.json");
    let refresh = ["migrate", "work.lrcat", "New", "--refresh", "--write"];
    // Never recreate the old file while its edit file needs attention.
    invoke(d, &refresh, None, false);
    assert!(!original.exists());
    assert_eq!(run(&["open", "New"])["orphaned"], 1);
    let plan = run(&["reconnect", "New"]);
    assert_eq!(plan["matches"][0]["from"], "Root-10/Day 1/a.JPG");
    assert_eq!(plan["matches"][0]["to"], "Edited/Portrait.jpg");
    assert_eq!(plan["matches"][0]["versions"], 2);
    assert!(old.exists() && !destination.exists());
    let apply = [
        "reconnect",
        "New",
        "--write",
        "--expect",
        plan["plan"].as_str().unwrap(),
    ];
    run(&apply);
    assert_eq!(fs::read(&destination).unwrap(), before);
    assert!(!old.exists());
    assert!(walkdir::WalkDir::new(project.join(".kehpt/recovery"))
        .into_iter()
        .flatten()
        .any(|p| p.file_type().is_file() && fs::read(p.path()).unwrap() == before));
    invoke(d, &apply, None, false);
    let reopened = run(&["open", "New"]);
    assert_eq!(reopened["orphaned"], 0);
    assert_eq!(reopened["photos"][0]["star"], 4);
    assert_eq!(reopened["photos"][1]["name"], "Film");
    let mut local = reopened["photos"][0].clone();
    local["star"] = json!(5);
    invoke(d, &["save", "New"], Some(&local), true);
    Connection::open(d.join("work.lrcat"))
        .unwrap()
        .execute_batch("UPDATE Adobe_images SET rating=2 WHERE id_local=5")
        .unwrap();
    assert_eq!(run(&refresh)["conflicts"], 1);
    assert_eq!(run(&refresh)["conflicts"], 0);
    let after = run(&["open", "New"]);
    assert_eq!(after["photos"].as_array().unwrap().len(), 3);
    assert_eq!(after["photos"][0]["star"], 5);
    assert_eq!(after["photos"][2]["star"], 2);
    assert!(after["photos"]
        .as_array()
        .unwrap()
        .iter()
        .all(|v| v["path"] == "Edited/Portrait.jpg"));
    assert!(!original.exists() && !old.exists() && !project.join("Edited/a.xmp").exists());
    assert_eq!(
        fs::read(&new).unwrap(),
        fs::read(d.join("photos/Day 1/a.JPG")).unwrap()
    );
    fs::write(&new, b"replacement").unwrap();
    invoke(d, &refresh, None, false);
    assert_eq!(fs::read(&new).unwrap(), b"replacement");
    assert!(!original.exists());
}

#[test]
fn reconnect_refuses_stale_previews_ambiguous_matches_and_existing_work() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let photos = d.join("photos");
    let original = photos.join("Day 1/a.JPG");
    let orphan = photos.join("Day 1/a.JPG.kehpt.json");
    let mut v = invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    v["star"] = json!(5);
    invoke(d, &["save", "photos"], Some(&v), true);
    let before = fs::read(&orphan).unwrap();
    let renamed = photos.join("b.JPG");
    let side = photos.join("b.JPG.kehpt.json");
    fs::rename(&original, &renamed).unwrap();
    let scan = || invoke(d, &["reconnect", "photos"], None, true);
    let blocked = || {
        let report = scan();
        assert_eq!(report["matches"], json!([]));
        assert!(!report["skipped"].as_array().unwrap().is_empty());
    };
    let plan = scan();
    assert_eq!(plan["matches"].as_array().unwrap().len(), 1);
    let write = [
        "reconnect",
        "photos",
        "--write",
        "--expect",
        plan["plan"].as_str().unwrap(),
    ];
    invoke(d, &["reconnect", "photos", "--write"], None, false);
    fs::write(d.join("stop"), b"stop").unwrap();
    let paused = Command::new(env!("CARGO_BIN_EXE_kehpt"))
        .current_dir(d)
        .env("KEHPT_IMPORT_CANCEL", d.join("stop"))
        .arg("project")
        .args(write)
        .output()
        .unwrap();
    assert!(!paused.status.success());
    assert!(String::from_utf8_lossy(&paused.stderr).contains("Stopped"));
    assert!(!side.exists());
    assert_eq!(fs::read(&orphan).unwrap(), before);
    fs::copy(&renamed, photos.join("duplicate.JPG")).unwrap();
    blocked();
    invoke(d, &write, None, false);
    fs::rename(photos.join("duplicate.JPG"), d.join("outside.jpg")).unwrap();
    fs::copy(&orphan, photos.join("another.jpg.kehpt.json")).unwrap();
    blocked();
    fs::rename(photos.join("another.jpg.kehpt.json"), d.join("other.json")).unwrap();
    fs::write(photos.join("b.xmp"), "other editor").unwrap();
    blocked();
    fs::rename(photos.join("b.xmp"), d.join("backup.xmp")).unwrap();
    fs::create_dir(photos.join(".greycard")).unwrap();
    let companion = photos.join(".greycard/b.JPG.gcd");
    fs::write(&companion, "Greycard edits").unwrap();
    blocked();
    invoke(d, &write, None, false);
    assert_eq!(fs::read_to_string(&companion).unwrap(), "Greycard edits");
    fs::rename(companion, d.join("outside.gcd")).unwrap();
    fs::write(&side, "foreign edits").unwrap();
    blocked();
    invoke(d, &write, None, false);
    assert_eq!(fs::read_to_string(&side).unwrap(), "foreign edits");
    fs::rename(&side, d.join("foreign.json")).unwrap();
    fs::write(&renamed, "changed bytes").unwrap();
    blocked();
    fs::copy(d.join("outside.jpg"), &renamed).unwrap();
    fs::write(&orphan, [before.clone(), vec![b' ']].concat()).unwrap();
    invoke(d, &write, None, false);
    assert!(!side.exists());
    fs::write(&orphan, "invalid").unwrap();
    blocked();
    assert_eq!(fs::read_to_string(&orphan).unwrap(), "invalid");
    assert!(!side.exists());
}

#[cfg(unix)]
#[test]
fn reconnect_never_follows_a_destination_symlink() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let v = invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    invoke(d, &["save", "photos"], Some(&v), true);
    fs::rename(d.join("photos/Day 1/a.JPG"), d.join("photos/new.jpg")).unwrap();
    let plan = invoke(d, &["reconnect", "photos"], None, true);
    let external = d.join("outside");
    fs::write(&external, "keep").unwrap();
    std::os::unix::fs::symlink(&external, d.join("photos/new.jpg.kehpt.json")).unwrap();
    invoke(
        d,
        &[
            "reconnect",
            "photos",
            "--write",
            "--expect",
            plan["plan"].as_str().unwrap(),
        ],
        None,
        false,
    );
    assert_eq!(fs::read_to_string(external).unwrap(), "keep");
    assert!(d.join("photos/Day 1/a.JPG.kehpt.json").is_file());
}

#[test]
fn concurrent_edits_require_review_and_can_keep_both_without_losing_history() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let read = || invoke(d, &["open", "photos"], None, true)["photos"].clone();
    let mut local = read()[0].clone();
    let mut disk = local.clone();
    local["star"] = json!(5);
    local["settings"] = json!({"exposure":1.25});
    local["snapshots"] = json!({"Warm":{"exposure":0.5}});
    disk["star"] = json!(2);
    disk["settings"] = json!({"exposure":-0.5});
    invoke(d, &["save", "photos"], Some(&disk), true);
    let sc = d.join("photos/Day 1/a.JPG.kehpt.json");
    let before = fs::read(&sc).unwrap();
    let save = |args: &[&str], ok| invoke(d, args, Some(&local), ok);
    save(&["save", "photos"], false);
    let review = save(&["save", "photos", "--review-conflicts"], true);
    assert_eq!(review["disk"], read()[0]);
    assert_eq!(review["written"], false);
    assert_eq!(fs::read(&sc).unwrap(), before);

    // A newer save between preview and confirmation requires a fresh decision.
    let mut newer = read()[0].clone();
    newer["star"] = json!(1);
    invoke(d, &["save", "photos"], Some(&newer), true);
    let changed = fs::read(&sc).unwrap();
    let again = save(
        &[
            "save",
            "photos",
            "--keep-both",
            review["conflict"].as_str().unwrap(),
        ],
        true,
    );
    assert_ne!(again["conflict"], review["conflict"]);
    assert_eq!(again["disk"]["star"], 1);
    assert_eq!(fs::read(&sc).unwrap(), changed);

    let token = again["conflict"].as_str().unwrap();
    let mut unreviewed = local.clone();
    unreviewed["star"] = json!(3);
    let reconsider = invoke(
        d,
        &["save", "photos", "--use-disk", token],
        Some(&unreviewed),
        true,
    );
    assert_ne!(reconsider["conflict"], again["conflict"]);
    assert!(reconsider["resolved"].is_null());
    assert_eq!(fs::read(&sc).unwrap(), changed);
    let adopt = save(&["save", "photos", "--use-disk", token], true);
    assert_eq!(adopt["resolved"], "disk");
    assert_eq!(adopt["disk"], read()[0]);
    assert_eq!(fs::read(&sc).unwrap(), changed);
    let keep = ["save", "photos", "--keep-both", token];
    let result = save(&keep, true);
    let both = read();
    assert_eq!(both.as_array().unwrap().len(), 2);
    assert_eq!(result["disk"], both[0]);
    assert_eq!(result["local"], both[1]);
    assert_eq!(both[0]["settings"]["exposure"], -0.5);
    assert_eq!(both[0]["star"], 1);
    assert_eq!(both[1]["settings"]["exposure"], 1.25);
    assert_eq!(both[1]["star"], 5);
    assert_eq!(both[1]["snapshots"], local["snapshots"]);
    assert_ne!(both[0]["id"], both[1]["id"]);
    let repeated = save(&keep, true);
    assert_eq!(repeated["local"], both[1]);
    assert_eq!(repeated["written"], false);
    assert_eq!(read(), both);
    assert!(fs::read_dir(d.join("photos/.kehpt/recovery"))
        .unwrap()
        .flatten()
        .any(|p| fs::read(p.path()).unwrap() == changed));

    let mut follow = both[1].clone();
    follow["settings"]["exposure"] = json!(0.25);
    invoke(
        d,
        &["save", "photos", "--review-conflicts"],
        Some(&follow),
        true,
    );
    assert_eq!(read()[0], both[0]);
    assert_eq!(read()[1]["history"][0]["settings"]["exposure"], 1.25);
    save(&keep, false);
    assert_eq!(read()[1]["settings"]["exposure"], 0.25);
    fs::write(d.join("photos/Day 1/a.JPG"), b"changed").unwrap();
    save(&keep, false);
}

#[test]
fn concurrent_lightroom_copy_stays_independent_on_refresh() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    invoke(
        d,
        &[
            "migrate",
            "work.lrcat",
            "Shoot",
            "--root",
            "10=photos",
            "--write",
        ],
        None,
        true,
    );
    let read = || invoke(d, &["open", "Shoot"], None, true)["photos"].clone();
    let mut local = read()[0].clone();
    local["star"] = json!(5);
    let refresh = |rating: i64| {
        Connection::open(d.join("work.lrcat"))
            .unwrap()
            .execute(
                "UPDATE Adobe_images SET rating=? WHERE id_local=5",
                [rating],
            )
            .unwrap();
        invoke(
            d,
            &["migrate", "work.lrcat", "Shoot", "--refresh", "--write"],
            None,
            true,
        );
    };
    refresh(1);
    let review = invoke(
        d,
        &["save", "Shoot", "--review-conflicts"],
        Some(&local),
        true,
    );
    let result = invoke(
        d,
        &[
            "save",
            "Shoot",
            "--keep-both",
            review["conflict"].as_str().unwrap(),
        ],
        Some(&local),
        true,
    );
    assert_eq!(result["disk"]["star"], 1);
    assert!(result["local"].get("imported").is_none());
    assert!(result["local"].get("baseline").is_none());
    refresh(2);
    let rows = read();
    assert_eq!(rows.as_array().unwrap().len(), 3);
    assert_eq!(rows[0]["star"], 2);
    assert_eq!(rows[2], result["local"]);
}

#[test]
fn reconnect_finishes_only_a_recorded_unchanged_interrupted_archive() {
    use sha2::{Digest, Sha256};
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let photos = d.join("photos");
    let mut v = invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    v["star"] = json!(5);
    invoke(d, &["save", "photos"], Some(&v), true);
    let src = photos.join("Day 1/a.JPG.kehpt.json");
    let dst = photos.join("b.JPG.kehpt.json");
    let content = fs::read(&src).unwrap();
    fs::rename(photos.join("Day 1/a.JPG"), photos.join("b.JPG")).unwrap();
    let scan = || invoke(d, &["reconnect", "photos"], None, true);
    let apply = |plan: &Value, success| {
        invoke(
            d,
            &[
                "reconnect",
                "photos",
                "--write",
                "--expect",
                plan["plan"].as_str().unwrap(),
            ],
            None,
            success,
        )
    };
    let first = scan();
    assert_eq!(first["matches"][0]["finish_archive"], false);
    apply(&first, true);

    // Replay the actual files on disk at each boundary of an interrupted move.
    let recovery = photos.join(".kehpt/recovery");
    let record = walkdir::WalkDir::new(&recovery)
        .into_iter()
        .flatten()
        .find(|p| p.file_name() == "move.json")
        .unwrap()
        .into_path();
    let data: Value = serde_json::from_slice(&fs::read(&record).unwrap()).unwrap();
    let id = format!("{:x}", Sha256::digest(serde_json::to_vec(&data).unwrap()));
    let marker = recovery.join(format!("reconnect-{id}.pending"));
    fs::rename(record.parent().unwrap().join("a.JPG.kehpt.json"), &src).unwrap();
    // Identical copies without a valid pending record must never be collapsed.
    assert_eq!(scan()["matches"], json!([]));
    fs::write(&marker, "damaged").unwrap();
    assert_eq!(scan()["matches"], json!([]));
    fs::remove_file(&marker).unwrap();
    fs::rename(&record, &marker).unwrap();
    let resume = scan();
    assert_eq!(resume["matches"][0]["finish_archive"], true);
    assert_ne!(resume["plan"], first["plan"]);
    apply(&first, false);
    assert_eq!(fs::read(&src).unwrap(), content);
    assert_eq!(fs::read(&dst).unwrap(), content);
    let changed = [content.clone(), vec![b' ']].concat();
    fs::write(&dst, &changed).unwrap();
    assert_eq!(scan()["matches"], json!([]));
    apply(&resume, false);
    assert_eq!(fs::read(&dst).unwrap(), changed);
    assert_eq!(fs::read(&src).unwrap(), content);
    fs::write(&dst, &content).unwrap();
    fs::write(photos.join("b.xmp"), "other edits").unwrap();
    assert_eq!(scan()["matches"], json!([]));
    fs::rename(photos.join("b.xmp"), d.join("saved.xmp")).unwrap();
    let existing = fs::hard_link(&dst, d.join("published")).is_ok();
    apply(&resume, true);
    assert!(!marker.exists() && !src.exists());
    assert_eq!(fs::read(&dst).unwrap(), content);
    if existing {
        assert!(same_file::is_same_file(&dst, d.join("published")).unwrap());
    }
    assert_eq!(scan()["matches"], json!([]));
    assert_eq!(invoke(d, &["open", "photos"], None, true)["orphaned"], 0);
    apply(&resume, false);

    // If copying had not yet started, a new review can still perform the copy.
    fs::rename(&dst, &src).unwrap();
    fs::write(&marker, serde_json::to_vec(&data).unwrap()).unwrap();
    let before_copy = scan();
    assert_eq!(before_copy["matches"][0]["finish_archive"], false);
    apply(&before_copy, true);
    assert_eq!(fs::read(&dst).unwrap(), content);
    assert!(!marker.exists() && !src.exists());
}

#[test]
fn restore_latest_or_an_older_edit_without_overwriting_healthy_work() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let scan = || invoke(d, &["restore", "photos"], None, true);
    let apply = |plan: &Value, ok| {
        invoke(
            d,
            &[
                "restore",
                "photos",
                "--write",
                "--expect",
                plan.as_str().unwrap(),
            ],
            None,
            ok,
        )
    };
    let read = || invoke(d, &["open", "photos"], None, true);
    let sc = d.join("photos/Day 1/a.JPG.kehpt.json");
    let mut row = read()["photos"][0].clone();
    row["star"] = json!(3);
    row["settings"] = json!({"exposure":1.25});
    row["snapshots"] = json!({"Sky":{"exposure":0.25}});
    invoke(d, &["save", "photos"], Some(&row), true);
    let first = fs::read(&sc).unwrap();
    assert_eq!(scan()["choices"], json!([]));
    fs::remove_file(&sc).unwrap();
    let preview = scan();
    assert_eq!(preview["choices"][0]["star"], 3);
    assert_eq!(preview["choices"][0]["companions"], true);
    assert_eq!(preview["choices"][0]["settings"], row["settings"]);
    assert!(!sc.exists());
    let plan = &preview["choices"][0]["plan"];
    invoke(d, &["restore", "photos", "--write"], None, false);
    assert_eq!(apply(plan, true)["written"], true);
    assert_eq!(fs::read(&sc).unwrap(), first);
    apply(plan, false);
    let mut next = read()["photos"][0].clone();
    next["id"] = json!("second");
    next["new"] = json!(true);
    next["name"] = json!("Second");
    next["star"] = json!(5);
    invoke(d, &["save", "photos"], Some(&next), true);
    let versions = read()["photos"].clone();
    let latest = fs::read(&sc).unwrap();
    let damaged = b"{\"format\":\"kehpt.photo/1\",";
    fs::write(&sc, damaged).unwrap();
    assert_eq!(read()["damaged"], 1);
    let options = scan();
    let choices = options["choices"].as_array().unwrap();
    assert_eq!(choices.len(), 2);
    let both = choices.iter().find(|c| c["versions"] == 2).unwrap();
    assert!(both["damaged"].is_string());
    apply(plan, false);
    assert_eq!(fs::read(&sc).unwrap(), damaged);
    fs::write(&sc, b"damaged again").unwrap();
    apply(&both["plan"], false);
    assert_eq!(fs::read(&sc).unwrap(), b"damaged again");
    fs::write(&sc, damaged).unwrap();
    let restored = apply(&both["plan"], true);
    assert_eq!(
        fs::read(
            d.join("photos")
                .join(restored["preserved"].as_str().unwrap())
        )
        .unwrap(),
        damaged
    );
    assert_eq!(fs::read(&sc).unwrap(), latest);
    assert_eq!(read()["photos"], versions);
    assert_eq!(read()["damaged"], 0);
    fs::remove_file(&sc).unwrap();
    let choices = scan();
    let old = choices["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["versions"] == 1)
        .unwrap();
    apply(&old["plan"], true);
    assert_eq!(fs::read(&sc).unwrap(), first);
    assert_eq!(fs::read(d.join("photos/Day 1/a.xmp")).unwrap(), b"foreign");
}

#[test]
fn selected_restore_checks_equal_sizes_protects_orphans_and_skips_other_originals() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let photos = d.join("photos");
    let src = photos.join("Day 1/a.JPG");
    let sc = photos.join("Day 1/a.JPG.kehpt.json");
    let selection = ["restore", "photos", "--photo", "Day 1/a.JPG"];
    let scan = || invoke(d, &selection, None, true);
    assert_eq!(scan()["scan"]["hashed"], 0);
    let row = invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    invoke(d, &["save", "photos"], Some(&row), true);
    assert_eq!(scan()["scan"]["hashed"], 0);
    let saved = fs::read(&sc).unwrap();
    fs::remove_file(&sc).unwrap();
    let mut other = fs::read(&src).unwrap();
    let length = other.len() as u64;
    other[2] ^= 1;
    let equal = photos.join("equal.NEF");
    fs::write(&equal, &other).unwrap();
    fs::write(photos.join("unrelated.jpg"), b"unrelated").unwrap();
    let review = scan();
    assert_eq!(review["photo"], "Day 1/a.JPG");
    assert_eq!(
        review["scan"],
        json!({"photos":3,"hashed":2,"originalBytes":length*2,
        "backupFiles":1,"backupBytes":saved.len()})
    );
    assert_eq!(review["choices"].as_array().unwrap().len(), 1);
    let all = invoke(d, &["restore", "photos"], None, true);
    assert_eq!(all["choices"], review["choices"]);
    let token = all["choices"][0]["plan"].as_str().unwrap();
    let write = [&selection[..], &["--write", "--expect", token]].concat();
    for invalid in [
        "../Day 1/a.JPG",
        "Day 1/../Day 1/a.JPG",
        "absent.jpg",
        src.to_str().unwrap(),
    ] {
        invoke(
            d,
            &[
                "restore", "photos", "--photo", invalid, "--write", "--expect", token,
            ],
            None,
            false,
        );
    }
    fs::copy(&src, &equal).unwrap();
    // A duplicate protected by a healthy edit still makes recovery ambiguous.
    fs::write(photos.join("equal.NEF.kehpt.json"), &saved).unwrap();
    assert_eq!(scan()["choices"], json!([]));
    invoke(d, &write, None, false);
    fs::remove_file(&equal).unwrap();
    assert_eq!(scan()["choices"], json!([]));
    invoke(d, &write, None, false);
    assert!(!sc.exists());
    fs::remove_file(photos.join("equal.NEF.kehpt.json")).unwrap();
    invoke(d, &write, None, true);
    assert_eq!(fs::read(sc).unwrap(), saved);
    assert_eq!(scan()["scan"]["hashed"], 0);
}

#[test]
#[ignore = "Creates 10,000 synthetic files and measures 40 edit backups"]
fn large_selected_edit_recovery() {
    use std::time::Instant;
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let photos = d.join("photos");
    let sc = photos.join("Day 1/a.JPG.kehpt.json");
    let length = fs::metadata(photos.join("Day 1/a.JPG")).unwrap().len();
    let recovery = photos.join(".kehpt/recovery");
    let storage = || {
        fs::read_dir(&recovery)
            .unwrap()
            .map(|e| e.unwrap().metadata().unwrap().len())
            .sum::<u64>()
    };
    for i in 1..=40 {
        let mut row = invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
        row["settings"] = json!({"exposure":i as f64 / 10.0});
        invoke(d, &["save", "photos"], Some(&row), true);
        if matches!(i, 1 | 10 | 40) {
            eprintln!("{i} saves | {} backup bytes", storage());
        }
    }
    let last = fs::read(&sc).unwrap();
    fs::remove_file(&sc).unwrap();
    // Recovery compares contents without decoding. Exactly 100 other files
    // share the selected JPEG's length, none contain that JPEG.
    let equal = vec![0u8; length as usize];
    for index in 1..10_000 {
        let bytes: &[u8] = if index <= 100 { &equal } else { b"fixture" };
        fs::write(photos.join(format!("frame-{index:05}.jpg")), bytes).unwrap();
    }
    let args = ["restore", "photos", "--photo", "Day 1/a.JPG"];
    let start = Instant::now();
    let review = invoke(d, &args, None, true);
    let elapsed = start.elapsed();
    assert_eq!(
        review["scan"],
        json!({"photos":10000,"hashed":101,"originalBytes":101*length,
        "backupFiles":40,"backupBytes":storage()})
    );
    let choices = review["choices"].as_array().unwrap();
    assert_eq!(choices.len(), 40);
    let latest = choices
        .iter()
        .find(|row| row["settings"]["exposure"] == 4.0)
        .unwrap();
    let start = Instant::now();
    invoke(
        d,
        &[
            &args[..],
            &["--write", "--expect", latest["plan"].as_str().unwrap()],
        ]
        .concat(),
        None,
        true,
    );
    eprintln!(
        "{} | review {elapsed:?} | restore {:?}",
        review["scan"],
        start.elapsed()
    );
    assert_eq!(fs::read(sc).unwrap(), last);
}

#[test]
fn restore_refuses_ambiguous_changed_or_unverified_files() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let photos = d.join("photos");
    let src = photos.join("Day 1/a.JPG");
    let sc = photos.join("Day 1/a.JPG.kehpt.json");
    let row = invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    invoke(d, &["save", "photos"], Some(&row), true);
    let contents = fs::read(&sc).unwrap();
    fs::remove_file(&sc).unwrap();
    let scan = || invoke(d, &["restore", "photos"], None, true);
    let preview = scan();
    let choice = &preview["choices"][0];
    let reject = || {
        assert_eq!(scan()["choices"], json!([]));
        invoke(
            d,
            &[
                "restore",
                "photos",
                "--write",
                "--expect",
                choice["plan"].as_str().unwrap(),
            ],
            None,
            false,
        );
    };
    fs::copy(&src, photos.join("copy.jpg")).unwrap();
    reject();
    fs::rename(photos.join("copy.jpg"), d.join("copy.jpg")).unwrap();
    fs::write(&src, b"replacement").unwrap();
    reject();
    fs::copy(d.join("copy.jpg"), &src).unwrap();
    let orphan = photos.join("old.jpg.kehpt.json");
    fs::write(&orphan, &contents).unwrap();
    reject();
    fs::remove_file(orphan).unwrap();
    fs::write(&sc, br#"{"format":"kehpt.photo/2"}"#).unwrap();
    reject();
    assert_eq!(fs::read(&sc).unwrap(), br#"{"format":"kehpt.photo/2"}"#);
    fs::remove_file(&sc).unwrap();
    #[cfg(unix)]
    {
        let external = d.join("external");
        fs::write(&external, b"do not touch").unwrap();
        std::os::unix::fs::symlink(&external, &sc).unwrap();
        reject();
        assert_eq!(fs::read(&external).unwrap(), b"do not touch");
        fs::remove_file(&sc).unwrap();
    }
    let backup = photos
        .join(".kehpt/recovery")
        .join(format!("{}.json", choice["revision"].as_str().unwrap()));
    fs::write(&backup, [contents, vec![b' ']].concat()).unwrap();
    reject();
    assert_eq!(scan()["invalid"], 1);
    assert!(!sc.exists());
}

fn classic_cull(d: &Path) -> Connection {
    use sha2::{Digest, Sha256};
    let photos = d.join("photos");
    let db = Connection::open(photos.join(".kehpt.db")).unwrap();
    db.execute_batch(include_str!("../src/project.sql"))
        .unwrap();
    fs::write(photos.join("b.JPG"), b"second original").unwrap();
    for (id, rel) in [(1, "Day 1/a.JPG"), (2, "b.JPG")] {
        let path = photos.join(rel).canonicalize().unwrap();
        #[cfg(windows)]
        let path = std::path::PathBuf::from(path.to_str().unwrap().trim_start_matches(r"\\?\"));
        db.execute(
            "INSERT INTO images(id,path,filename,ext) VALUES(?,?,?,'jpg')",
            rusqlite::params![id, path.to_str().unwrap(), rel],
        )
        .unwrap();
        let sha = format!("{:x}", Sha256::digest(fs::read(&path).unwrap()));
        db.execute(
            "INSERT INTO project_meta VALUES(?,?)",
            [format!("native:sha256:{id}"), json!(sha).to_string()],
        )
        .unwrap();
    }
    db.execute_batch(
        "INSERT INTO selections(image_id,selected,star,pick_flag,colour_label,human_override)
        VALUES(1,1,5,'pick','green',1),(2,0,0,'reject','',0);",
    )
    .unwrap();
    db
}

#[test]
fn classic_decisions_transfer_only_the_reviewed_choices_and_keep_existing_versions() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let photos = d.join("photos");
    let read = || invoke(d, &["open", "photos"], None, true);
    let mut original = read()["photos"][0].clone();
    original["star"] = json!(1);
    original["flag"] = json!(-1);
    original["settings"] = json!({"exposure":0.75});
    original["snapshots"] = json!({"Warm":{"exposure":0.4}});
    original["baseline"] = json!("imported");
    original["imported"] = json!("imported");
    invoke(d, &["save", "photos"], Some(&original), true);
    let first = read()["photos"][0].clone();
    drop(classic_cull(d));
    let db = photos.join(".kehpt.db");
    let snapshot = fs::read(&db).unwrap();
    let scan = || invoke(d, &["decisions", "photos"], None, true);
    let apply = |v: &Value, ok| invoke(d, &["decisions", "photos", "--write"], Some(v), ok);
    let review = scan();
    let choices = &review["choices"];
    assert_eq!(choices.as_array().unwrap().len(), 2);
    assert_eq!(choices[0]["manual"], true);
    assert_eq!(choices[0]["current"]["flag"], -1);
    assert_eq!(
        choices[0]["decision"],
        json!({"flag":1,"star":5,"label":"Green"})
    );
    assert_eq!(choices[1]["manual"], false);
    assert!(choices[1]["current"].is_null());
    assert!(!photos.join("b.JPG.kehpt.json").exists());
    assert_eq!(read()["photos"][0], first);
    let single = json!([{"id":choices[0]["id"],"plan":choices[0]["plan"]}]);
    let result = apply(&single, true);
    assert_eq!(result["copies"], 1);
    let after = read();
    assert_eq!(after["photos"][0], first);
    let copy = &after["photos"][1];
    assert_eq!(copy["name"], "Classic decision");
    assert_eq!(copy["star"], 5);
    assert_eq!(copy["flag"], 1);
    assert_eq!(copy["settings"], first["settings"]);
    assert_eq!(copy["snapshots"], first["snapshots"]);
    assert_eq!(copy["history"], first["history"]);
    assert!(copy["baseline"].is_null() && copy["imported"].is_null());
    assert!(!photos.join("b.JPG.kehpt.json").exists());
    apply(&single, false);
    let mut changed = copy.clone();
    changed["star"] = json!(4);
    invoke(d, &["save", "photos"], Some(&changed), true);
    let remaining = scan();
    assert_eq!(remaining["matched"], 1);
    assert_eq!(remaining["choices"].as_array().unwrap().len(), 1);
    assert_eq!(apply(&remaining["choices"], true)["copies"], 0);
    assert_eq!(scan()["choices"], json!([]));
    assert_eq!(fs::read(&db).unwrap(), snapshot);
    fs::rename(&db, d.join("old.db")).unwrap();
    let portable = read();
    assert_eq!(portable["photos"][1]["star"], 4);
    assert_eq!(portable["photos"][2]["flag"], -1);
    assert_eq!(fs::read(photos.join("Day 1/a.xmp")).unwrap(), b"foreign");
}

#[test]
fn classic_decisions_recheck_the_whole_selection_before_any_write() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let db = classic_cull(d);
    let photos = d.join("photos");
    let scan = || invoke(d, &["decisions", "photos"], None, true);
    let reject = |v: &Value| {
        invoke(d, &["decisions", "photos", "--write"], Some(v), false);
        assert!(!photos.join("Day 1/a.JPG.kehpt.json").exists());
        assert!(!photos.join("b.JPG.kehpt.json").exists());
    };
    let batch = scan()["choices"].clone();
    reject(&json!([]));
    reject(&json!([batch[0], batch[0]]));
    db.execute_batch("UPDATE selections SET star=2 WHERE image_id=2;")
        .unwrap();
    reject(&batch);
    db.execute_batch("UPDATE selections SET star=0 WHERE image_id=2;")
        .unwrap();
    fs::write(photos.join("b.JPG"), b"changed content").unwrap();
    reject(&batch);
    assert_eq!(scan()["skipped"].as_array().unwrap().len(), 1);
    fs::write(photos.join("b.JPG"), b"second original").unwrap();
    db.execute_batch(
        "DELETE FROM project_meta WHERE key='native:sha256:2';
        INSERT INTO project_meta VALUES('develop:v1:1','{}');",
    )
    .unwrap();
    reject(&batch);
    let skipped = scan();
    assert_eq!(skipped["choices"], json!([]));
    assert_eq!(skipped["skipped"].as_array().unwrap().len(), 2);
}

#[test]
fn classic_source_is_checked_during_first_portable_save_and_export() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let photos = d.join("photos");
    drop(classic_cull(d));
    let first = || invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    let mut row = first();
    assert_eq!(row["from_classic"], true);
    assert_eq!(row["label"], "Green");
    assert!(row["source"].is_string());
    row["star"] = json!(4);
    invoke(d, &["save", "photos"], Some(&row), true);
    let portable = first();
    assert_eq!(portable["star"], 4);
    assert!(portable.get("from_classic").is_none());
    let sc = photos.join("Day 1/a.JPG.kehpt.json");
    fs::rename(&sc, d.join("saved.json")).unwrap();
    invoke(d, &["save", "photos"], Some(&portable), false);
    let original = photos.join("Day 1/a.JPG");
    let mut changed = fs::read(&original).unwrap();
    changed.push(0);
    fs::write(&original, changed).unwrap();
    let reopened = first();
    invoke(d, &["save", "photos"], Some(&reopened), false);
    invoke(d, &["export", "photos", "out.jpg"], Some(&reopened), false);
    assert!(!sc.exists() && !d.join("out.jpg").exists());
}
