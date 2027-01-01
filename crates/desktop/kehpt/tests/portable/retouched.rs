use super::*;

fn setup(d: &Path) -> Value {
    fs::create_dir(d.join("photos")).unwrap();
    image::RgbImage::from_fn(160, 100, |x, y| image::Rgb([x as u8, y as u8, 210]))
        .save(d.join("photos/Portrait 7.tif"))
        .unwrap();
    image::RgbImage::from_fn(140, 90, |x, y| image::Rgb([x as u8, 110, y as u8]))
        .save(d.join("new look.jpg"))
        .unwrap();
    invoke(d, &["open", "photos"], None, true)["photos"][0].clone()
}

#[test]
fn verified_copy_survives_moves_and_never_reapplies_source_edits_or_overwrites_a_pick() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut row = setup(d);
    let raw = fs::read(d.join("photos/Portrait 7.tif")).unwrap();
    let bytes = fs::read(d.join("new look.jpg")).unwrap();
    row["flag"] = json!(1);
    row["star"] = json!(4);
    row["label"] = json!("Blue");
    row["keywords"] = json!(["Travel / Lake"]);
    row["collections"] = json!(["Finals"]);
    row["settings"] = json!({"exposure":1.0,"look":"mono","crop":[0.15,0.2,0.9,0.9]});
    invoke(d, &["save", "photos"], Some(&row), true);
    let args = ["retouched", "photos", "new look.jpg"];
    invoke(d, &args, Some(&row), false);
    let row = invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    let original_sc = fs::read(d.join("photos/Portrait 7.tif.kehpt.json")).unwrap();
    let result = invoke(d, &args, Some(&row), true);
    assert_eq!(result["added"], true);
    let mut local = result["local"].clone();
    assert_eq!(local["flag"], 0);
    for key in ["star", "label", "keywords", "collections"] {
        assert_eq!(local[key], row[key]);
    }
    assert_eq!(local["settings"], json!({}));
    assert_eq!(local["retouched_from"]["path"], row["path"]);
    assert!(local["path"].as_str().unwrap().starts_with("Retouched/"));
    assert_eq!(
        fs::read(d.join("photos").join(local["path"].as_str().unwrap())).unwrap(),
        bytes
    );
    local["flag"] = json!(1);
    local["settings"] = json!({"exposure":0.25});
    invoke(d, &["save", "photos"], Some(&local), true);
    let again = invoke(d, &args, Some(&row), true);
    assert_eq!(again["added"], false);
    assert_eq!(again["local"]["flag"], 1);
    assert_eq!(again["local"]["settings"], local["settings"]);
    assert_eq!(fs::read(d.join("photos/Portrait 7.tif")).unwrap(), raw);
    assert_eq!(
        fs::read(d.join("photos/Portrait 7.tif.kehpt.json")).unwrap(),
        original_sc
    );
    assert_eq!(fs::read(d.join("new look.jpg")).unwrap(), bytes);
    fs::rename(d.join("photos"), d.join("Moved")).unwrap();
    fs::rename(d.join("new look.jpg"), d.join("away")).unwrap();
    let project = invoke(d, &["open", "Moved"], None, true);
    assert_eq!(project["folders"], json!(["Retouched"]));
    assert_eq!(project["photos"].as_array().unwrap().len(), 2);
    assert_eq!(project["photos"][1], again["local"]);
    invoke(
        d,
        &["export", "Moved", "final.jpg"],
        Some(&again["local"]),
        true,
    );
    assert_eq!(
        image::image_dimensions(d.join("final.jpg")).unwrap(),
        (140, 90)
    );
}

#[test]
fn returned_linear_tiff_keeps_headroom_and_a_second_render_is_independent() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut row = setup(d);
    row["settings"] = json!({"linear":{},"exposure":1.0});
    invoke(
        d,
        &["working-tiff", "photos", "light.tif", "--float"],
        Some(&row),
        true,
    );
    let original = invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    let local = invoke(
        d,
        &["retouched", "photos", "light.tif"],
        Some(&original),
        true,
    )["local"]
        .clone();
    assert_eq!(local["settings"], json!({"linear":{}}));
    invoke(
        d,
        &["working-tiff", "photos", "next.tif", "--float"],
        Some(&local),
        true,
    );
    let next = image::open(d.join("next.tif")).unwrap().into_rgb32f();
    assert!(next[(0, 0)][2] > 1.);
    assert!(image::open(d.join("light.tif")).unwrap().into_rgb32f() == next);
    let second = invoke(
        d,
        &["retouched", "photos", "new look.jpg"],
        Some(&original),
        true,
    );
    assert_ne!(second["local"]["path"], local["path"]);
    assert_eq!(
        invoke(d, &["open", "photos"], None, true)["photos"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert!(!d.join("photos/Portrait 7.tif.kehpt.json").exists());
}

#[test]
fn bad_returns_and_stale_sources_cannot_publish_anything() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let row = setup(d);
    fs::copy(d.join("photos/Portrait 7.tif"), d.join("identical.tif")).unwrap();
    fs::copy(d.join("new look.jpg"), d.join("wrong.tif")).unwrap();
    fs::write(d.join("damaged.jpg"), b"not a valid jpeg").unwrap();
    for file in [
        "wrong.tif",
        "damaged.jpg",
        "identical.tif",
        "photos/Portrait 7.tif",
    ] {
        invoke(d, &["retouched", "photos", file], Some(&row), false);
    }
    let args = ["retouched", "photos", "new look.jpg"];
    for key in ["id", "stamp", "revision", "source"] {
        let mut bad = row.clone();
        bad[key] = json!("changed");
        invoke(d, &args, Some(&bad), false);
    }
    assert!(!d.join("photos/Retouched").exists());
    #[cfg(unix)]
    {
        fs::create_dir(d.join("outside")).unwrap();
        std::os::unix::fs::symlink(d.join("outside"), d.join("photos/Retouched")).unwrap();
        invoke(d, &args, Some(&row), false);
        assert_eq!(fs::read_dir(d.join("outside")).unwrap().count(), 0);
    }
    assert!(fs::read_dir(d.join("photos")).unwrap().all(|p| !p
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".retouch-")));
}

#[cfg(unix)]
#[test]
fn editor_receives_only_the_new_copy_as_one_argument() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut row = setup(d);
    row["settings"] = json!({"linear":{}});
    let program = d.join("Test editor");
    fs::write(
        &program,
        r#"#!/bin/sh
test "$#" -eq 1 && test -f "$1" && printf '%s' "$1" > "$1.opened"
"#,
    )
    .unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    let editor = program.to_str().unwrap();
    for (cmd, name) in [("export", "A & B.jpg"), ("working-tiff", "A & B.tif")] {
        let result = invoke(
            d,
            &[cmd, "photos", name, "--editor", editor],
            Some(&row),
            true,
        );
        assert!(result["editor_warning"].is_null());
        let expected = d.join(name).canonicalize().unwrap();
        let receipt = d.join(format!("{name}.opened"));
        for _ in 0..200 {
            if fs::read_to_string(&receipt).ok().as_deref() == expected.to_str() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(
            fs::read_to_string(receipt).unwrap(),
            expected.to_str().unwrap()
        );
        invoke(
            d,
            &[cmd, "photos", name, "--editor", editor],
            Some(&row),
            false,
        );
    }
    invoke(
        d,
        &[
            "export",
            "photos",
            "photos/unwanted.jpg",
            "--editor",
            editor,
        ],
        Some(&row),
        false,
    );
    assert!(!d.join("photos/unwanted.jpg").exists());
    invoke(
        d,
        &["export", "photos", "unwanted.jpg", "--editor", "missing"],
        Some(&row),
        false,
    );
    assert!(!d.join("unwanted.jpg").exists());
}
