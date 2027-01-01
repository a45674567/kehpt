//! Run the same Rust harness after each real installer transition. The
//! workstation folder persists outside the installation directory.
mod common;
#[path = "../../../../test_data/image/dng.rs"]
mod dng;
#[path = "common/session.rs"]
mod session;

use serde_json::{json, Value};
use session::Installation;
use std::{env, fs, path::PathBuf};

fn create_project(app: &Installation) {
    let root = app.path();
    assert!(
        root.read_dir().unwrap().next().is_none(),
        "Use an empty trial folder"
    );
    fs::create_dir(root.join("shoot")).unwrap();
    fs::write(root.join("shoot/photo.dng"), dng::test_negative()).unwrap();
    assert_eq!(app.run(&["cull", "shoot", "--no-export"])["kept"], 1);
    {
        let server = app.start(&["review", "shoot"]);
        server.post("/api/rate/1", &json!({"star":5}));
        let mut state = server.state();
        state["settings"]["shadows"] = json!(32);
        state["settings"]["vignette"] = json!(-27);
        server.post("/edit/1/save", &state);
    }
    app.run(&["gallery", "shoot", "proofs", "--saved-edits"]);
    let proof: Value =
        serde_json::from_slice(&fs::read(root.join("proofs/manifest.json")).unwrap()).unwrap();
    fs::write(
        root.join("return.json"),
        json!({"gallery_id":proof["gallery_id"],"favourites":["photo-000001.jpg"]}).to_string(),
    )
    .unwrap();
    app.run(&[
        "library", "scan", "shoot", "--name", "Archive", "--depth", "deep",
    ]);
    app.run(&["library", "label", "album", "Client", "1"]);
    app.run(&["library", "label", "tag", "Portrait", "1"]);
}

#[test]
#[ignore = "run by the desktop installer lifecycle scripts with a persistent test workspace"]
fn project_survives_installer_change() {
    assert!(common::package().is_some(), "Missing installed application");
    let project = PathBuf::from(env::var_os("KEHPT_UPGRADE_PROJECT").unwrap());
    assert!(project.is_absolute() && project.is_dir() && !project.is_symlink());
    let app = Installation::new(&project);
    let phase = env::var("KEHPT_UPGRADE_PHASE").unwrap();
    let expected_version = match phase.as_str() {
        "initial" | "rollback" => match env::var("KEHPT_UPGRADE_BASELINE").as_deref() {
            Ok("rc3") => "0.5.0-rc.3",
            Ok("rc4") => "0.5.0-rc.4",
            Ok("rc5") => "0.5.0-rc.5",
            Ok("rc7") => "0.5.0-rc.7",
            Ok("rc8") => "0.5.0-rc.8",
            Ok("rc9") => "0.5.0-rc.9",
            Ok("rc10") => "0.5.0-rc.10",
            Ok("rc6") => "0.5.0-rc.6",
            Ok("rc1") | Err(env::VarError::NotPresent) => "0.5.0-rc.1",
            _ => panic!("Unknown upgrade baseline"),
        },
        "upgrade" | "reinstall" => env!("CARGO_PKG_VERSION"),
        _ => panic!("Unknown installer phase"),
    };
    let output = app.command().arg("--version").output().unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim(),
        format!("kehpt {expected_version}")
    );
    if phase == "initial" {
        create_project(&app);
    } else {
        let previous = match phase.as_str() {
            "upgrade" => "initial",
            "rollback" => "upgrade",
            _ => "rollback",
        };
        assert!(project.join(previous).join("photo-000001.jpg").is_file());
    }
    if phase == "upgrade" || phase == "reinstall" {
        app.run(&["verify", "shoot"]);
        // The outgoing version need not understand films. It must leave the
        // new project intact when the user rolls back, then reinstalls.
        if phase == "upgrade" {
            app.run(&[
                "film",
                "create",
                "shoot",
                "film",
                "--size",
                "128x72",
                "--seconds",
                "1",
            ]);
        }
        let info = app.run(&["film", "check", "film/film.json"]);
        assert_eq!(info["checksums"], true);
        assert_eq!(info["frames"], 24);
        let frame = format!("{phase}.png");
        app.run(&["film", "still", "film/film.json", &frame, "--at", "12"]);
        if phase == "reinstall" {
            assert!(
                fs::read(project.join("upgrade.png")).unwrap()
                    == fs::read(project.join(frame)).unwrap()
            );
        }
        let server = app.start(&["proof", "proofs"]);
        assert!(image::load_from_memory(&server.get("/photo-000001.jpg")).is_ok());
    }
    let jpeg = {
        let server = app.start(&["review", "shoot"]);
        let items: Value = serde_json::from_slice(&server.get("/api/selections")).unwrap();
        assert_eq!(items[0]["star"], 5);
        assert_eq!(items[0]["selected"], true);
        assert_eq!(items[0]["human_override"], true);
        let state = server.state();
        assert_eq!(state["settings"]["shadows"], 32);
        assert_eq!(state["settings"]["vignette"], -27);
        server.post("/edit/1/download", &state)
    };
    // Re-exporting the other version's XMP must recognize it as our own.
    let export = app.run(&["export", "shoot"]);
    assert_eq!(export["written"], 1);
    assert_eq!(export["protected"], 0);
    let xmp = fs::read_to_string(project.join("shoot/photo.xmp")).unwrap();
    assert!(xmp.contains("xmp:Rating=\"5\""));
    assert!(xmp.contains(&format!("Kehpt {}", expected_version.replace("-rc.", "rc"))));
    let album = app.run(&["library", "find", "portrait", "--album", "Client"]);
    assert_eq!(album[0]["id"], 1);
    let mut delivery = vec![
        "develop",
        "shoot",
        &phase,
        "--saved-edits",
        "--favourites",
        "return.json",
    ];
    // Since RC 9, proofs have fingerprints. An unchanged proof must render
    // directly, while earlier proofs require explicit acknowledgement.
    let notice;
    if matches!(phase.as_str(), "upgrade" | "reinstall")
        && !matches!(
            env::var("KEHPT_UPGRADE_BASELINE").as_deref(),
            Ok("rc9" | "rc10")
        )
    {
        let attempt = app.command().args(&delivery).output().unwrap();
        assert!(!attempt.status.success() && !project.join(&phase).exists());
        notice = String::from_utf8(attempt.stderr).unwrap();
        assert!(notice.contains("older proof"), "{notice}");
        let token = notice.split_once("--accept-changes ").unwrap().1.trim();
        delivery.extend(["--accept-changes", token]);
    }
    let result = app.run(&delivery);
    assert_eq!(result["rendered"], 1);
    let delivered = |folder: &str| fs::read(project.join(folder).join("photo-000001.jpg")).unwrap();
    assert!(
        jpeg == delivered(&phase),
        "Editor and proof return disagree"
    );
    match phase.as_str() {
        "rollback" => assert!(jpeg == delivered("initial"), "Baseline render changed"),
        "reinstall" => assert!(jpeg == delivered("upgrade"), "Candidate render changed"),
        _ => (),
    }
    assert!(fs::read(project.join("shoot/photo.dng")).unwrap() == dng::test_negative());
    compare_chart(&app, &phase);
    println!("Verified {phase} with Kehpt {expected_version}");
}

// Use a fresh project per phase so this comparison cannot pass by using a
// previous engine's cached scores or previews. The existing project above
// separately exercises migration and persistence.
fn compare_chart(app: &Installation, phase: &str) {
    let shoot = format!("chart-{phase}");
    let folder = app.path().join(&shoot);
    fs::create_dir(&folder).unwrap();
    let sharp = image::RgbImage::from_fn(256, 192, |x, y| {
        let red = if (x / 8 + y / 8) % 2 == 0 { 200 } else { 90 };
        image::Rgb([red, (80 + y / 2) as u8, (80 + x / 2) as u8])
    });
    sharp.save(folder.join("focus.jpg")).unwrap();
    image::imageops::blur(&sharp, 5.)
        .save(folder.join("soft.jpg"))
        .unwrap();
    for (name, value) in [("dark", 0), ("clipped", 255)] {
        image::RgbImage::from_pixel(256, 192, image::Rgb([value; 3]))
            .save(folder.join(format!("{name}.jpg")))
            .unwrap();
    }
    let truth = format!("{shoot}.txt");
    fs::write(app.path().join(&truth), "focus.jpg\n").unwrap();
    let count = app.run(&[
        "cull",
        &shoot,
        "--genre",
        "landscape",
        "--count",
        "1",
        "--no-export",
    ]);
    assert_eq!(count["total_images"], 4);
    let metrics = app.run(&["eval", &shoot, &truth]);
    assert_eq!(metrics["matched"], 1);
    assert_eq!(metrics["recall"], 1.0, "{metrics}");
    assert_eq!(metrics["precision"], 1.0, "{metrics}");
    let out = format!("render-{phase}");
    let result = app.run(&[
        "develop",
        &shoot,
        &out,
        "--exposure",
        "0.25",
        "--shadows",
        "20",
        "--vignette",
        "-27",
    ]);
    assert_eq!(result["rendered"], 1);
    let render = |dir: &str| {
        let files = fs::read_dir(app.path().join(dir)).unwrap();
        let jpg = files
            .flatten()
            .map(|f| f.path())
            .find(|p| p.extension().is_some_and(|ext| ext == "jpg"))
            .unwrap();
        image::open(jpg).unwrap().into_rgb8()
    };
    let candidate = render(&out);
    assert_eq!(candidate.dimensions(), (256, 192));
    if phase != "initial" {
        let reference = render("render-initial");
        assert_eq!(candidate.dimensions(), reference.dimensions());
        let delta: u64 = candidate
            .iter()
            .zip(reference.iter())
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum();
        let mean = delta as f64 / candidate.len() as f64;
        println!("{phase} chart mean absolute RGB difference {mean:.4}");
        assert!(
            mean <= 1.,
            "Chart changed by more than one 8-bit level on average"
        );
    }
}
