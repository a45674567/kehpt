//! Include the engine process, progress pipe, JSON, search index and Library
//! selection in the timing. No live user preferences or project data.
use super::*;
use std::{fs, process::Command};

#[test]
#[ignore = "set KEHPT_TEST_PREVIEW_ENGINE to the built engine, generates a 10k project"]
fn reopen_ten_thousand_with_saved_edits() {
    let engine = std::env::var_os("KEHPT_TEST_PREVIEW_ENGINE").unwrap();
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let root = home.join("project");
    fs::create_dir(&root).unwrap();
    let command = |action: &str| {
        let mut cmd = Command::new(&engine);
        cmd.env("HOME", home)
            .env("USERPROFILE", home)
            .args(["project", action])
            .arg(&root);
        cmd
    };
    // Make one valid portable document with the engine's own source digest.
    let first = root.join("frame-0000.jpg");
    image::RgbImage::from_pixel(32, 24, image::Rgb([84, 95, 106]))
        .save(&first)
        .unwrap();
    let bytes = fs::read(first).unwrap();
    let output = command("open").output().unwrap();
    let mut row = serde_json::from_slice::<Value>(&output.stdout).unwrap()["photos"][0].take();
    row["settings"] = json!({"exposure":0.25, "linear":{}});
    let mut input = tempfile::tempfile().unwrap();
    serde_json::to_writer(&mut input, &row).unwrap();
    input.rewind().unwrap();
    assert!(command("save")
        .stdin(input)
        .output()
        .unwrap()
        .status
        .success());
    let side = root.join("frame-0000.jpg.kehpt.json");
    let mut doc: Value = serde_json::from_slice(&fs::read(side).unwrap()).unwrap();
    for i in 0..10_000 {
        let name = format!("frame-{i:04}.jpg");
        if i > 0 {
            fs::write(root.join(&name), &bytes).unwrap();
        }
        let master = &mut doc["versions"][0];
        master["star"] = json!(i % 6);
        master["keywords"] = json!([format!("subject-{i:04}")]);
        master["settings"]["exposure"] = json!(((i % 21) as f64 - 10.) / 10.);
        let mut versions = vec![master.clone()];
        if i % 10 == 0 {
            let mut copy = master.clone();
            copy["id"] = json!("alt");
            copy["name"] = json!("Alternate");
            copy["settings"] = json!({"look":"mono"});
            versions.push(copy);
        }
        doc["versions"] = Value::Array(versions);
        fs::write(
            root.join(format!("{name}.kehpt.json")),
            serde_json::to_vec(&doc).unwrap(),
        )
        .unwrap();
    }

    let mut room = Room::default();
    let mut warm = vec![];
    for trial in 0..=5 {
        let start = Instant::now();
        let out = progress::Progress::new(&["project".into(), "open".into()])
            .run(&mut command("open"))
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let read = start.elapsed();
        let info: Value = serde_json::from_slice(&out.stdout).unwrap();
        let parsed = start.elapsed();
        let index = library_index::Index::new(info["photos"].as_array().unwrap());
        room.install_project(info, index, Some(home.join("recent-projects.json")));
        let elapsed = start.elapsed();
        println!("Library trial {trial} engine={read:?} parse={:?} index_and_load={:?} total={elapsed:?}", parsed-read,elapsed-parsed);
        if trial > 0 {
            warm.push(elapsed);
        }
        assert_eq!(room.info["warnings"], json!([]));
        assert_eq!(room.visible.len(), 11_000);
        assert_eq!(room.photos[1]["id"], "alt");
        assert_eq!(room.photos[1]["settings"]["look"], "mono");
        room.query = "subject-9999".into();
        room.filter();
        assert_eq!(room.visible, [10_999]);
        assert_eq!(room.index.stars(10_999), 3);
        assert_eq!(room.photos[10_999]["path"], "frame-9999.jpg");
    }
    warm.sort_unstable();
    println!(
        "Warm Library reopen 10000 photos 11000 versions median={:?} max={:?}",
        warm[2], warm[4]
    );
}

// Use the public migration interface to create the benchmark. No forged
// index, hand-written approval file, personal settings or installed presets.
#[test]
#[ignore = "set KEHPT_TEST_PREVIEW_ENGINE to the built engine, generates a two-root Lightroom catalog"]
fn reopen_referenced_lightroom_project() {
    let engine = std::env::var_os("KEHPT_TEST_PREVIEW_ENGINE").unwrap();
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let n = if cfg!(debug_assertions) { 100 } else { 10_000 };
    let db = rusqlite::Connection::open(home.join("Generated.lrcat")).unwrap();
    db.execute_batch("
        CREATE TABLE AgLibraryRootFolder(id_local INTEGER, absolutePath TEXT);
        INSERT INTO AgLibraryRootFolder VALUES (1,'X:/first/'),(2,'X:/second/');
        CREATE TABLE AgLibraryFolder(id_local INTEGER, rootFolder INTEGER, pathFromRoot TEXT);
        INSERT INTO AgLibraryFolder VALUES (1,1,''),(2,2,'');
        CREATE TABLE AgLibraryFile(id_local INTEGER,folder INTEGER,baseName TEXT,extension TEXT);
        CREATE TABLE Adobe_images(id_local INTEGER,rootFile INTEGER,rating REAL,copyName TEXT,masterImage INTEGER);
        CREATE TABLE AgLibraryKeyword(id_local INTEGER,name TEXT);
        CREATE TABLE AgLibraryKeywordImage(image INTEGER,tag INTEGER);
        CREATE TABLE Adobe_imageDevelopSettings(id_local INTEGER,image INTEGER,text TEXT);
        BEGIN;
    ").unwrap();
    // Distinct colours expose an incorrect lookup of the same basename.
    let jpegs = [[82, 53, 118], [150, 90, 31]].map(|colour| {
        let mut jpeg = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(32, 24, image::Rgb(colour))
            .write_to(&mut jpeg, image::ImageFormat::Jpeg)
            .unwrap();
        jpeg.into_inner()
    });
    for source in ["first", "second"] {
        fs::create_dir(home.join(source)).unwrap();
    }
    for i in 0..n {
        let name = format!("frame-{:04}", i % (n / 2));
        let drive = if i < n / 2 { "first" } else { "second" };
        fs::write(
            home.join(drive).join(format!("{name}.jpg")),
            &jpegs[i / (n / 2)],
        )
        .unwrap();
        let id = i + 1;
        let exec = |sql: &str, params: &[&dyn rusqlite::ToSql]| {
            db.prepare_cached(sql).unwrap().execute(params).unwrap();
        };
        exec(
            "INSERT INTO AgLibraryFile VALUES (?1,?2,?3,'jpg')",
            &[&id, &(1 + i / (n / 2)), &name],
        );
        exec(
            "INSERT INTO Adobe_images VALUES (?1,?1,?2,NULL,NULL)",
            &[&id, &(i % 6)],
        );
        exec(
            "INSERT INTO Adobe_imageDevelopSettings VALUES (?1,?1,'s = { Exposure2012 = 0.25 }')",
            &[&id],
        );
        exec(
            "INSERT INTO AgLibraryKeyword VALUES (?1,?2)",
            &[&id, &format!("subject-{i:04}")],
        );
        exec("INSERT INTO AgLibraryKeywordImage VALUES (?1,?1)", &[&id]);
        if i % 10 == 0 {
            exec(
                "INSERT INTO Adobe_images VALUES (?1,?2,3,'Alternate',?2)",
                &[&(n + id), &id],
            );
        }
    }
    db.execute_batch("COMMIT").unwrap();
    drop(db);
    let command = |args: &[&str]| {
        let mut cmd = Command::new(&engine);
        cmd.current_dir(home)
            .env("HOME", home)
            .env("USERPROFILE", home)
            .arg("project")
            .args(args);
        cmd
    };
    let plan = [
        "migrate",
        "Generated.lrcat",
        "Project",
        "--root",
        "1=first",
        "--root",
        "2=second",
        "--no-installed",
        "--reference",
    ];
    let run = |cmd: &mut Command| {
        let output = cmd.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let checked = run(&mut command(&plan));
    assert_eq!(checked["files"], n);
    let report =
        run(command(&plan).args(["--write", "--expect", checked["plan"].as_str().unwrap()]));
    assert_eq!(report["storage"], "referenced");
    assert_eq!(report["virtualCopies"], n / 10);
    let mut room = Room::default();
    let mut warm = Vec::new();
    for pass in 0..6 {
        let start = Instant::now();
        let mut cmd = command(&["open", "Project"]);
        let output = progress::Progress::new(&["project".into(), "open".into()])
            .run(&mut cmd)
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let info: Value = serde_json::from_slice(&output.stdout).unwrap();
        let index = library_index::Index::new(info["photos"].as_array().unwrap());
        room.install_project(info, index, Some(home.join("recent.json")));
        let elapsed = start.elapsed();
        println!("Linked Library trial {pass} total={elapsed:?}");
        if pass > 0 {
            warm.push(elapsed);
        }
        assert_eq!(room.info["offlineReferences"], 0);
        assert_eq!(room.info["warnings"], json!([]));
        assert_eq!(room.visible.len(), n + n / 10);
        assert_eq!(room.photos[0]["settings"]["exposure"], 0.25);
        assert_eq!(room.photos[1]["name"], "Alternate");
        assert_eq!(room.photos[0]["path"], "Root-1/frame-0000.jpg");
        assert_eq!(
            room.photos[(n + n / 10) / 2]["path"],
            "Root-2/frame-0000.jpg"
        );
        room.query = format!("subject-{:04}", n - 1);
        room.filter();
        assert_eq!(room.visible, [n + n / 10 - 1]);
        assert_eq!(room.index.stars(n + n / 10 - 1), 3);
    }
    warm.sort_unstable();
    println!(
        "Linked Library {n} originals median={:?} max={:?}",
        warm[2], warm[4]
    );

    // Keep preview requests separate from the Library reopen timings.
    let mut cmd = Command::new(&engine);
    cmd.env("HOME", home).env("USERPROFILE", home);
    let root = home.join("Project");
    let mut render = pictures::linked_trial(root.to_str().unwrap(), cmd);
    let mut row = room.photos[0].clone();
    let start = Instant::now();
    let first = render(&row);
    println!("Linked first worker request {:?}", start.elapsed());

    let mut updates = Vec::new();
    let mut switches = Vec::new();
    for step in 1..=30 {
        row["settings"]["exposure"] = json!(0.25 + f64::from(step) / 30.);
        let start = Instant::now();
        let result = render(&row);
        updates.push(start.elapsed());
        assert_ne!(result, first);
    }
    let mut second = None;
    let half = room.photos.len() / 2;
    // Each tenth photo has an extra version. The first 15 *pairs* of
    // matching basenames are sufficient even in the 100-original smoke test.
    for pair in 0usize..15 {
        let i = pair + pair.div_ceil(10);
        for index in [i + half, i] {
            let start = Instant::now();
            let frame = render(&room.photos[index]);
            switches.push(start.elapsed());
            if index < half {
                assert_eq!(frame, first);
            } else {
                assert_ne!(frame, first);
                assert_eq!(&frame, second.get_or_insert_with(|| frame.clone()));
            }
        }
    }
    for (label, mut times) in [("warm adjustments", updates), ("photo switches", switches)] {
        times.sort_unstable();
        println!(
            "Linked {label} n=30 median={:?} p95={:?}",
            (times[14] + times[15]) / 2,
            times[28]
        );
    }
}
