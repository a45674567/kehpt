//! Run the same Rust harness after each real installer transition. The
//! workstation folder persists outside the installation directory.
mod common;
#[path = "common/dng.rs"]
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
        "initial" | "rollback" => "0.5.0-rc.1",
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
    let result = app.run(&[
        "develop",
        "shoot",
        &phase,
        "--saved-edits",
        "--favourites",
        "return.json",
    ]);
    assert_eq!(result["rendered"], 1);
    let delivered = |folder: &str| fs::read(project.join(folder).join("photo-000001.jpg")).unwrap();
    assert!(
        jpeg == delivered(&phase),
        "Editor and proof return disagree"
    );
    match phase.as_str() {
        "rollback" => assert!(jpeg == delivered("initial"), "RC 1 render changed"),
        "reinstall" => assert!(jpeg == delivered("upgrade"), "Candidate render changed"),
        _ => (),
    }
    assert!(fs::read(project.join("shoot/photo.dng")).unwrap() == dng::test_negative());
    println!("Verified {phase} with Kehpt {expected_version}");
}
