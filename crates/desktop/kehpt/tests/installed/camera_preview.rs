//! Exercise the packaged C ABI with a synthetic DNG. A blue camera JPEG
//! makes it easy to detect accidental reuse as a developed RAW or cache.
use super::*;
use std::io::{Cursor, Read};

fn negative() -> Vec<u8> {
    let mut data = dng::bayer::<480, 360>(6, false, |x, y| (64 + x * 6 + y * 2) as u16);
    let mut jpeg = Cursor::new(Vec::new());
    image::RgbImage::from_pixel(320, 240, image::Rgb([40, 120, 220]))
        .write_to(&mut jpeg, image::ImageFormat::Jpeg)
        .unwrap();
    let jpeg = jpeg.into_inner();
    // Chain a reduced-image TIFF directory after the Bayer IFD.
    let offset = data.len() as u32;
    let next = 10 + 12 * u16::from_le_bytes(data[8..10].try_into().unwrap()) as usize;
    data[next..next + 4].copy_from_slice(&offset.to_le_bytes());
    let tags: [(u16, u16, u32, u32); 12] = [
        (254, 4, 1, 1),
        (256, 4, 1, 320),
        (257, 4, 1, 240),
        (258, 3, 3, offset + 220),
        (259, 3, 1, 7),
        (262, 3, 1, 6),
        (273, 4, 1, offset + 256),
        (274, 3, 1, 6),
        (277, 3, 1, 3),
        (278, 4, 1, 240),
        (279, 4, 1, jpeg.len() as u32),
        (284, 3, 1, 1),
    ];
    data.extend((tags.len() as u16).to_le_bytes());
    for (tag, ty, n, value) in tags {
        data.extend(tag.to_le_bytes());
        data.extend(ty.to_le_bytes());
        data.extend(n.to_le_bytes());
        data.extend(value.to_le_bytes());
    }
    data.resize(offset as usize + 220, 0);
    data.extend([8, 0, 8, 0, 8, 0]);
    data.resize(offset as usize + 256, 0);
    data.extend(jpeg);
    data
}

#[test]
#[ignore = "requires the current packaged LibRaw extension"]
fn camera_jpeg_is_provisional_oriented_and_never_replaces_the_developed_raw() {
    // An existing JPEG must still win with the alternative decoder enabled.
    check(negative(), true, Some((240, 320)), 480 * 360);
}

#[test]
#[ignore = "requires the current packaged LibRaw extension"]
fn flashraw_only_fills_the_missing_jpeg_and_preserves_full_quality() {
    let data = dng::bayer::<768, 576>(6, false, |x, y| (64 + x * 3 + y * 2) as u16);
    let reference = check(data.clone(), false, None, 768 * 576);
    let accelerated = check(data, true, Some((288, 384)), 768 * 576);
    assert!(reference == accelerated);
}

fn check(bytes: Vec<u8>, flash: bool, draft: Option<(u32, u32)>, area: usize) -> Vec<u8> {
    let tmp = tempfile::tempdir().unwrap();
    let pkg = Installation::new(tmp.path());
    let folder = tmp.path().join("raw");
    fs::create_dir(&folder).unwrap();
    let source = folder.join("été.dng");
    fs::write(&source, &bytes).unwrap();
    let mut row = pkg.run(&["project", "open", "raw"])["photos"][0].clone();
    let run = |id: u64, row: &Value, expected: &[u8]| {
        let data =
            serde_json::to_vec(&json!({"row":row,"edge":1600,"camera_preview":true})).unwrap();
        let mut child = pkg
            .command()
            .env("KEHPT_FLASHRAW_PREVIEW", if flash { "1" } else { "0" })
            .args(["project", "preview-worker", "raw"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        for n in [id, id + 1] {
            input.write_all(&n.to_le_bytes()).unwrap();
            input.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
            input.write_all(&data).unwrap();
        }
        drop(input);
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let mut out = output.stdout.as_slice();
        let mut final_rgb = Vec::new();
        for &status in expected {
            let mut header = [0; 9];
            out.read_exact(&mut header).unwrap();
            assert_eq!(header[8], status, "request {id}");
            assert_eq!(header[..8], (id + u64::from(status == 2)).to_le_bytes());
            let mut frame = [0; 12];
            out.read_exact(&mut frame).unwrap();
            assert_eq!(&frame[..4], b"KHP1");
            let w = u32::from_le_bytes(frame[4..8].try_into().unwrap());
            let h = u32::from_le_bytes(frame[8..].try_into().unwrap());
            let mut pixels = vec![0; (w * h * 3) as usize];
            out.read_exact(&mut pixels).unwrap();
            if status == 3 {
                assert_eq!(Some((w, h)), draft);
                if (w, h) == (240, 320) {
                    assert!(pixels[2] > 200 && pixels[0] < 55);
                } else {
                    // The input gets brighter from left to right. The sensor
                    // preview must rotate clockwise exactly once.
                    let stride = (w * 3) as usize;
                    assert!(pixels[1] < pixels[pixels.len() - stride + 1]);
                }
            } else if status == 1 {
                assert_ne!(Some((w, h)), draft);
                final_rgb = pixels;
            } else {
                assert!(final_rgb == pixels);
            }
        }
        assert!(out.is_empty());
        final_rgb
    };
    // Even a cold source with a crop must go straight to the final recipe.
    row["settings"] = json!({"crop":[0.1,0.2,0.9,0.8]});
    run(1, &row, &[1, 2]);
    row["settings"] = json!({"linear":{},"exposure":0.6});
    let first = run(3, &row, if draft.is_some() { &[3, 1, 2] } else { &[1, 2] });
    assert_eq!(first.len(), area * 3);
    // New worker, warm disk cache. No transient JPEG or second decode.
    assert!(run(5, &row, &[1, 2]) == first);
    assert!(fs::read(source).unwrap() == bytes);
    first
}
