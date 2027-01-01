//! Inspector state must never leak into the edit, exported pixels or sidecars.
use super::*;

#[test]
fn inspect_edges_in_fit_and_detail_without_changing_the_export() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::create_dir(d.join("photos")).unwrap();
    let path = d.join("photos/edge.tif");
    image::RgbImage::from_pixel(321, 128, image::Rgb([96, 122, 165]))
        .save(&path)
        .unwrap();
    let before = fs::read(&path).unwrap();
    let open = || invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    let mut row = open();
    row["settings"] = json!({"exposure":0.4,"gradients":[
        {"shape":"linear","start":[0.5,0.0],"end":[0.5,1.0],"invert":false,"feather":100,"exposure":-0.25,"saturation":0},
        {"shape":"linear","start":[0.25,0.5],"end":[0.75,0.5],"invert":false,"feather":100,"exposure":1.0,"saturation":0,"opacity":0}
    ]});
    invoke(d, &["save", "photos"], Some(&row), true);
    let mut row = open();
    let sidecar = d.join("photos/edge.tif.kehpt.json");
    let saved = fs::read(&sidecar).unwrap();
    invoke(d, &["export", "photos", "before.jpg"], Some(&row), true);
    for base in [vec![], vec!["--edge", "160"]] {
        let detail = |mode: &str| {
            let mut args = base.clone();
            if !mode.is_empty() {
                args.extend(["--overlay", "1", "--mask-view", mode]);
            }
            pixels(d, &row, "detail", &args)
        };
        let plain = detail("");
        let mask = detail("mask");
        let black = detail("black");
        let white = detail("white");
        let mut args = base.clone();
        args.extend(["--overlay", "1"]);
        assert_eq!(detail("tint"), pixels(d, &row, "detail", &args));
        let w = u32::from_le_bytes(plain[4..8].try_into().unwrap()) as usize;
        let h = u32::from_le_bytes(plain[8..12].try_into().unwrap()) as usize;
        let pixel = |bytes: &[u8], x: usize| {
            let index: usize = 12 + 3 * (w * (h / 2) + x);
            <[u8; 3]>::try_from(&bytes[index..index + 3]).unwrap()
        };
        assert_eq!(pixel(&mask, 0), [255; 3]);
        assert_eq!(pixel(&mask, w - 1), [0; 3]);
        let x = w / 2;
        let centre = pixel(&mask, x);
        assert!((124..=131).contains(&centre[0]) && centre == [centre[0]; 3]);
        for view in [&black, &white] {
            assert_eq!(pixel(view, 0), pixel(&plain, 0));
        }
        assert_eq!(pixel(&black, w - 1), [0; 3]);
        assert_eq!(pixel(&white, w - 1), [255; 3]);
        for c in 0..3 {
            assert!(pixel(&black, x)[c] < pixel(&plain, x)[c]);
            assert!(pixel(&white, x)[c] > pixel(&plain, x)[c]);
        }
    }
    invoke(
        d,
        &["detail", "photos", "--mask-view", "white"],
        Some(&row),
        false,
    );
    invoke(
        d,
        &[
            "detail",
            "photos",
            "--overlay",
            "1",
            "--mask-view",
            "invalid",
        ],
        Some(&row),
        false,
    );
    for opts in [
        vec!["--scope-mask", "1"],
        vec!["--scope-mask", "2", "--edge", "160"],
        vec!["--scope-mask", "1", "--edge", "160", "--overlay", "0"],
    ] {
        let mut args = vec!["detail", "photos"];
        args.extend(opts);
        invoke(d, &args, Some(&row), false);
    }
    for turn in [json!([0, 0]), json!([1, 250, true])] {
        let mut test = row.clone();
        test["settings"]["rotation"] = turn;
        test["settings"]["crop"] = json!([0.08, 0.05, 0.91, 0.95]);
        for layer in ["0", "1"] {
            let combined = pixels(
                d,
                &test,
                "detail",
                &["--edge", "160", "--scope-mask", layer],
            );
            let plain = pixels(d, &test, "detail", &["--edge", "160"]);
            let mask = pixels(
                d,
                &test,
                "detail",
                &["--edge", "160", "--overlay", layer, "--mask-view", "mask"],
            );
            assert_eq!(&combined[..4], b"KHS1");
            assert_eq!(&combined[4..plain.len()], &plain[4..]);
            assert_eq!(&combined[4..12], &mask[4..12]);
            assert!(combined[plain.len()..]
                .iter()
                .copied()
                .eq(mask[12..].iter().step_by(3).copied()));
        }
    }
    invoke(d, &["export", "photos", "after.jpg"], Some(&row), true);
    assert_eq!(
        fs::read(d.join("before.jpg")).unwrap(),
        fs::read(d.join("after.jpg")).unwrap()
    );
    assert_eq!(before, fs::read(path).unwrap());
    assert_eq!(saved, fs::read(sidecar).unwrap());
    row["settings"]["gradients"][1]["invert"] = json!(true);
    row["settings"]["crop"] = json!([0.1, 0., 0.9, 1.]);
    let inverted = pixels(
        d,
        &row,
        "detail",
        &["--overlay", "1", "--mask-view", "mask"],
    );
    assert!(u32::from_le_bytes(inverted[4..8].try_into().unwrap()) < 321);
    assert_eq!(inverted[12], 0);
    assert_eq!(inverted.last(), Some(&255));
}
