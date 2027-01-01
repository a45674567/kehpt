use super::*;
use tiff::{decoder::Decoder, tags::Tag};

fn prepare(d: &Path) -> Value {
    fs::create_dir(d.join("photos")).unwrap();
    image::ImageBuffer::from_fn(1024, 32, |x, y| {
        image::Rgb([x as u16 * 64, y as u16 * 2048, u16::MAX])
    })
    .save(d.join("photos/private-name.tif"))
    .unwrap();
    invoke(d, &["open", "photos"], None, true)["photos"][0].clone()
}

fn profile(path: &Path, bits: u32) -> Vec<u8> {
    let mut decoder = Decoder::new(fs::File::open(path).unwrap()).unwrap();
    assert_eq!(decoder.get_tag_u32(Tag::Compression).unwrap(), 8);
    let description = decoder.get_tag_ascii_string(Tag::ImageDescription).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&description).unwrap(),
        json!({"format":"kehpt.working-tiff/1","bits":bits})
    );
    let profile = decoder.get_tag_u8_vec(Tag::IccProfile).unwrap();
    moxcms::ColorProfile::new_from_slice(&profile).unwrap();
    profile
}

#[test]
fn working_tiff_preserves_sub_byte_samples_and_highlights_across_reopen() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut row = prepare(d);
    let original = d.join("photos/private-name.tif");
    let before = fs::read(&original).unwrap();
    row["settings"] = json!({"linear":{}});
    let report = invoke(
        d,
        &["working-tiff", "photos", "edit.TIFF"],
        Some(&row),
        true,
    );
    assert_eq!(report["bits"], 16);
    assert_eq!(report["finishing_excluded"], false);
    let standard = profile(&d.join("edit.TIFF"), 16);
    let image = image::open(d.join("edit.TIFF")).unwrap();
    let rgb = image.as_rgb16().unwrap();
    for x in 0..1024 {
        assert!(rgb[(x, 3)][0].abs_diff(x as u16 * 64) <= 1);
    }
    row["settings"]["exposure"] = json!(1.0);
    fs::create_dir(d.join("masters")).unwrap();
    let report = invoke(
        d,
        &["working-tiff", "photos", "masters/hdr.tif", "--float"],
        Some(&row),
        true,
    );
    assert_eq!(report["bits"], 32);
    let hdr = d.join("masters/hdr.tif");
    assert_ne!(profile(&hdr, 32), standard);
    let image = image::open(&hdr).unwrap();
    let hdr_rgb = image.as_rgb32f().unwrap();
    assert_eq!(hdr_rgb[(0, 0)][2], 2.0);
    assert!((hdr_rgb[(512, 0)][0] - 0.4280964).abs() < 0.00002);
    let mut recovered = invoke(d, &["open", "masters"], None, true)["photos"][0].clone();
    recovered["settings"] = json!({"linear":{},"exposure":-1.0});
    invoke(
        d,
        &["working-tiff", "masters", "recovered.tif"],
        Some(&recovered),
        true,
    );
    assert_eq!(
        image::open(d.join("recovered.tif"))
            .unwrap()
            .as_rgb16()
            .unwrap(),
        rgb
    );
    assert_eq!(fs::read(original).unwrap(), before);
    assert!(!d.join("photos/private-name.tif.kehpt.json").exists());
    assert!(!d.join("photos/.kehpt/deliveries").exists());
}

#[test]
fn working_tiff_uses_linear_controls_and_same_framing_as_native_detail() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut row = prepare(d);
    for (name, angle, lens) in [
        ("turned.tif", 0, 0),
        ("tilted.tif", 88, 0),
        ("corrected.tif", 88, 63),
    ] {
        row["settings"] = json!({"linear":{"warmth":-20,"tint":5,"rolloff":75,"gains":[1.2,1.0,0.9]},
            "exposure":0.5,"distortion":lens,"rotation":[1,angle,true],"crop":[0.25,0.25,0.75,0.75]});
        let report = invoke(d, &["working-tiff", "photos", name], Some(&row), true);
        let detail = pixels(d, &row, "detail", &[]);
        let image = image::open(d.join(name)).unwrap().into_rgb16();
        let w = u32::from_le_bytes(detail[4..8].try_into().unwrap());
        let h = u32::from_le_bytes(detail[8..12].try_into().unwrap());
        assert_eq!(image.dimensions(), (w, h));
        assert_eq!(report["width"], w);
        assert_eq!(report["height"], h);
        if angle == 0 {
            assert_eq!((w, h), (16, 512));
        }
        for (v, expected) in image.as_raw().iter().zip(&detail[12..]) {
            assert!(((u32::from(*v) + 128) / 257).abs_diff(u32::from(*expected)) <= 1);
        }
    }
}

#[test]
fn working_tiff_never_silently_drops_edits_or_overwrites_a_file() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut row = prepare(d);
    let args = ["working-tiff", "photos", "work.tif"];
    invoke(d, &args, Some(&row), false);
    row["settings"] = json!({"linear":{},"calibration_tint":15});
    invoke(d, &args, Some(&row), false);
    assert!(!d.join("work.tif").exists());
    let confirmed = ["working-tiff", "photos", "work.tif", "--before-finishing"];
    let report = invoke(d, &confirmed, Some(&row), true);
    assert_eq!(report["finishing_excluded"], true);
    let before = fs::read(d.join("work.tif")).unwrap();
    row["settings"]["exposure"] = json!(1.0);
    invoke(d, &confirmed, Some(&row), false);
    assert_eq!(before, fs::read(d.join("work.tif")).unwrap());
    row["settings"] = json!({"linear":{},"calibration_tint":15,"enable_calibration":false});
    let report = invoke(
        d,
        &["working-tiff", "photos", "neutral.tif"],
        Some(&row),
        true,
    );
    assert_eq!(report["finishing_excluded"], false);
    assert_eq!(
        image::open(d.join("work.tif")).unwrap(),
        image::open(d.join("neutral.tif")).unwrap()
    );
    for invalid in ["photos/other.tif", "wrong.jpg"] {
        invoke(d, &["working-tiff", "photos", invalid], Some(&row), false);
        assert!(!d.join(invalid).exists());
    }
    for key in ["source", "stamp", "legacy"] {
        let mut stale = row.clone();
        stale[key] = json!(true);
        invoke(
            d,
            &["working-tiff", "photos", "stale.tif"],
            Some(&stale),
            false,
        );
        assert!(!d.join("stale.tif").exists());
    }
}
