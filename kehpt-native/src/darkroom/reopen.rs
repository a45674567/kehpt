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
