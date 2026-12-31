//! Portable projects must work without an Adobe installation, a cull, or a database.
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};
fn invoke(dir: &Path, args: &[&str], data: Option<&Value>, ok: bool) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_kehpt"))
        .current_dir(dir)
        .env("HOME", dir)
        .env("USERPROFILE", dir)
        .arg("project")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Some(v) = data {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(v.to_string().as_bytes())
            .unwrap()
    }
    let out = child.wait_with_output().unwrap();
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
    invoke(d, &["save", "photos"], Some(&old), false);
    invoke(d, &["export", "photos", "replaced.jpg"], Some(&old), false);
    assert!(!d.join("replaced.jpg").exists());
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
    fs::write(d.join("stop"), b"stop").unwrap();
    let status = Command::new(env!("CARGO_BIN_EXE_kehpt"))
        .current_dir(d)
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
        .output()
        .unwrap();
    assert!(!status.status.success());
    assert!(d.join("New/.kehpt/project.json").is_file());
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
        1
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
