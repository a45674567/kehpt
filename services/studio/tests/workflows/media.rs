use super::{REV, call, path, reference, setup, string};
use anyhow::{Context, Result, ensure};
use rusqlite::Connection;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command};

const FILE: &str = "urn:uuid:16c27a45-bb89-48f0-8e4c-3efb8b2bb55b";
const SHARE: &[&str] = &[
    "share-fields",
    REV,
    FILE,
    "--fields",
    "meta.title",
    "custom.price",
    "custom.ready",
];
fn notes(file: &Path, title: &str, price: &Value) -> Result<()> {
    fs::write(
        file,
        json!({
            "custom":{"secret":"staffOnly","price":price,"ready":false},
            "metadata":{"creator":"privateAuthor","title":title},
            "segments":[{"start":0.1,"end":1.2,"text":"hiddenWords. Check sound and colour."}]
        })
        .to_string(),
    )?;
    Ok(())
}

#[test]
fn share_only_approved_values_and_revoke_on_change() -> Result<()> {
    let (tmp, v) = setup()?;
    let input = tmp.path().join("info.json");
    let csv = tmp.path().join("results.csv");
    notes(&input, "  =1+1", &json!(4))?;
    let annotate = ["annotate", REV, FILE, path(&input)];
    call(&v, &annotate, 0)?;
    call(
        &v,
        &["share-fields", REV, FILE, "--fields", "meta.creator"],
        1,
    )?;
    let plan = call(&v, SHARE, 0)?;
    assert_eq!(call(&v, &["search", REV, "--shared"], 0)?, json!([]));
    let approve = [SHARE, &["--expect", string(&plan, "planToken")]].concat();
    call(&v, &approve, 0)?;
    let results = call(
        &v,
        &[
            "search",
            REV,
            "--shared",
            "--save",
            "client",
            "--csv",
            path(&csv),
        ],
        0,
    )?;
    assert_eq!(
        results,
        json!([{"fid":FILE,"meta.title":"  =1+1","custom.price":4,"custom.ready":false}])
    );
    let text = fs::read_to_string(&csv)?;
    assert!(text.contains("'  =1+1"));
    for word in ["staffOnly", "privateAuthor", "hiddenWords", "Sequence.mp4"] {
        assert!(!text.contains(word));
        assert_eq!(
            call(&v, &["search", REV, "--shared", "--query", word], 0)?,
            json!([])
        );
    }
    call(&v, &["search", REV, "--save", "client"], 1)?;
    call(&v, &["search", REV, "--csv", path(&csv)], 1)?;
    fs::write(&input, r#"{"segments":[{"start":2,"end":1,"text":"bad"}]}"#)?;
    call(&v, &annotate, 1)?;
    let saved = ["search", REV, "--view", "client"];
    assert_eq!(call(&v, &saved, 0)?, results);
    notes(&input, "  =1+1", &json!("4"))?;
    call(&v, &annotate, 0)?;
    assert_eq!(call(&v, &saved, 0)?, json!([]));
    call(&v, &approve, 1)?;
    Ok(())
}

fn simulated_index(v: &Path) -> Result<()> {
    let db = Connection::open(v.join("workspace.sqlite3"))?;
    let render = "a".repeat(64);
    let dest = v.join("renders").join(&render);
    fs::create_dir(&dest)?;
    let map: Vec<u8> = [2000_i64, 0, 2040, 40, 2160, 160]
        .into_iter()
        .flat_map(i64::to_be_bytes)
        .collect();
    let proxy = b"test proxy";
    fs::write(dest.join("frames.bin"), &map)?;
    fs::write(dest.join("proxy.mp4"), proxy)?;
    let info = json!({"render":render,"artifacts":{"proxy.mp4":format!("{:x}",Sha256::digest(proxy)),
        "frames.bin":format!("{:x}",Sha256::digest(&map))},
        "timeline":{"frames":3,"firstProxyPts":0,"proxyEnd":"1/5","sourceTimeBase":"1/1000","proxyTimeBase":"1/1000"}});
    db.execute(
        "UPDATE assets SET info=? WHERE fid=?",
        [&info.to_string(), FILE],
    )?;
    Ok(())
}

#[test]
fn frame_boundaries_and_tag_evidence() -> Result<()> {
    let (tmp, v) = setup()?;
    simulated_index(&v)?;
    for (ms, frame) in [(0, 0), (39, 0), (40, 1), (159, 1), (160, 2), (199, 2)] {
        assert_eq!(
            call(&v, &["locate", REV, FILE, &ms.to_string()], 0)?["frame"],
            frame
        );
    }
    call(&v, &["locate", REV, FILE, "200"], 1)?;
    let file = tmp.path().join("captions.json");
    let caption = |value: &str| -> Result<()> {
        fs::write(&file,json!({"segments":[{"start":0,"end":0.2,"text":value},{"start":0.3,"end":1,"text":"sync"}]}).to_string())?;
        call(&v, &["annotate", REV, FILE, path(&file)], 0)?;
        Ok(())
    };
    caption("check sound")?;
    let suggest = ["tags", "suggest", REV, FILE];
    assert_eq!(call(&v, &suggest, 0)?, json!({"added":1,"outsideVideo":1}));
    let list = ["tags", "list", REV];
    let queue = call(&v, &list, 0)?;
    let id = string(&queue[0], "id");
    let search = ["search", REV, "--query", "audio-check"];
    assert_eq!(call(&v, &search, 0)?, json!([]));
    call(&v, &["tags", "decide", id, "approve"], 0)?;
    assert_eq!(call(&v, &search, 0)?[0]["kind"], "reviewed-tag");
    caption("review sound")?;
    call(&v, &["tags", "decide", id, "approve"], 1)?;
    assert_eq!(call(&v, &search, 0)?, json!([]));
    call(&v, &suggest, 0)?;
    let pending = call(&v, &list, 0)?;
    let new = string(&pending[0], "id");
    assert_ne!(new, id);
    fs::write(
        v.join("renders").join("a".repeat(64)).join("proxy.mp4"),
        b"changed",
    )?;
    call(&v, &["tags", "decide", new, "approve"], 1)?;
    call(&v, &["locate", REV, FILE, "0"], 1)?;
    call(&v, &["tags", "decide", new, "reject"], 0)?;
    call(&v, &["tags", "decide", new, "remove"], 0)?;
    Ok(())
}

#[test]
fn consent_is_required_and_does_not_survive_expiry_or_backup() -> Result<()> {
    let (tmp, v) = setup()?;
    simulated_index(&v)?;
    let alias = "private-role";
    let grant = [
        "people",
        "grant",
        REV,
        FILE,
        alias,
        "--hours",
        "1",
        "--confirmed",
    ];
    let find = ["people", "find", REV, "PRIVATE-role"];
    call(&v, &grant[..7], 1)?;
    let permission = call(&v, &grant, 0)?;
    let id = string(&permission, "consent");
    let mark = ["people", "mark", id, "40", "200", "--reviewed"];
    call(&v, &mark[..5], 1)?;
    let item = call(&v, &mark, 0)?;
    assert_eq!(call(&v, &find, 0)?[0]["id"], item["id"]);
    let backup = tmp.path().join("backup");
    call(&v, &["backup", path(&backup)], 0)?;
    assert_eq!(call(&backup, &find, 0)?, json!([]));
    assert!(!call(&v, &["audit"], 0)?.to_string().contains(alias));
    call(&v, &["people", "unmark", string(&item, "id")], 0)?;
    call(&v, &mark, 0)?;
    let db = Connection::open(v.join("workspace.sqlite3"))?;
    db.execute("UPDATE video_consent SET expires=0", [])?;
    call(&v, &mark, 1)?;
    assert_eq!(
        db.query_row("SELECT count(*) FROM appearances", [], |r| r
            .get::<_, i64>(0))?,
        0
    );
    let next = call(&v, &grant, 0)?;
    call(&v, &["people", "withdraw", string(&next, "consent")], 0)?;
    call(&v, &grant, 0)?;
    assert_eq!(
        call(&v, &["people", "forget", alias], 0)?["permissionsRemoved"],
        1
    );
    assert_eq!(call(&v, &["people", "list", REV], 0)?, json!([]));
    Ok(())
}

#[test]
#[ignore = "requires Studio reference environment"]
fn international_metadata_and_shared_views() -> Result<()> {
    let (tmp, v) = setup()?;
    let input = tmp.path().join("notes.json");
    for price in [json!(4), json!(0.000_001), json!(0.00001), json!(1.25e20)] {
        notes(&input, "Straße 🧭\n東京", &price)?;
        call(&v, &["annotate", REV, FILE, path(&input)], 0)?;
        let plan = call(&v, SHARE, 0)?;
        assert_eq!(plan, reference(&v, SHARE, true)?);
        reference(
            &v,
            &[SHARE, &["--expect", string(&plan, "planToken")]].concat(),
            true,
        )?;
        assert_eq!(
            call(&v, &["search", REV, "--shared", "--query", "STRASSE"], 0)?[0]["fid"],
            FILE
        );
        call(&v, &["share-fields", REV, FILE, "--clear"], 0)?;
    }
    Ok(())
}

fn native(v: &Path, args: &[&str], status: i32) -> Result<Value> {
    let output = Command::new(env!("CARGO_BIN_EXE_kehpt-studio"))
        .arg("--vault")
        .arg(v)
        .args(args)
        .output()?;
    ensure!(
        output.status.code() == Some(status),
        "Command {args:?} failed: {} {}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    Ok(serde_json::from_slice(&output.stdout)?)
}

#[test]
fn missing_decoder_reports_partial_status() -> Result<()> {
    let (_tmp, v) = setup()?;
    let result = call(&v, &["index", REV], 2)?;
    assert_eq!(result["indexed"], 0);
    assert_eq!(result["failed"][0]["file"], FILE);
    assert_eq!(call(&v, &["verify", REV], 0)?["verified"], 2);
    Ok(())
}

fn info(v: &Path, file: &str) -> Result<Value> {
    let db = Connection::open(v.join("workspace.sqlite3"))?;
    let raw: String = db.query_row("SELECT info FROM assets WHERE fid=?", [file], |r| r.get(0))?;
    Ok(serde_json::from_str(&raw)?)
}

#[test]
#[ignore = "requires Studio reference environment, FFmpeg and FFprobe"]
fn render_receipts_and_review_across_implementations() -> Result<()> {
    let (tmp, v) = setup()?;
    let index = ["index", REV];
    assert_eq!(native(&v, &index, 0)?["indexed"], 1);
    let first = info(&v, FILE)?;
    assert_eq!(reference(&v, &index, true)?["reused"], 1);
    assert_eq!(first, info(&v, FILE)?);
    let original = super::sample().join("data/Sequence.mp4");
    let similar = ["similar", REV, path(&original), "--at", "1"];
    assert_eq!(native(&v, &similar, 0)?, reference(&v, &similar, true)?);
    let notes = tmp.path().join("captions.json");
    fs::write(&notes,json!({"custom":{"private":"crew"},"segments":[{"start":0.2,"end":2.8,"kind":"caption","text":"🎧 Sound and colour à Paris."}]}).to_string())?;
    call(&v, &["annotate", REV, FILE, path(&notes)], 0)?;
    let suggest = ["tags", "suggest", REV, FILE];
    assert_eq!(call(&v, &suggest, 0)?["added"], 2);
    assert_eq!(reference(&v, &suggest, true)?["added"], 0);
    let list = ["tags", "list", REV];
    let queue = reference(&v, &list, true)?;
    assert_eq!(call(&v, &list, 0)?, queue);
    call(
        &v,
        &["tags", "decide", string(&queue[0], "id"), "approve"],
        0,
    )?;
    let search = ["search", REV, "--query", "audio-check", "--save", "sound"];
    assert_eq!(call(&v, &search, 0)?[0]["kind"], "reviewed-tag");
    let permission = reference(
        &v,
        &[
            "people",
            "grant",
            REV,
            FILE,
            "clip-A",
            "--hours",
            "1",
            "--confirmed",
        ],
        true,
    )?;
    call(
        &v,
        &[
            "people",
            "mark",
            string(&permission, "consent"),
            "100",
            "200",
            "--reviewed",
        ],
        0,
    )?;
    for args in [
        &["people", "find", REV, "CLIP-a"][..],
        &["search", REV, "--view", "sound"],
        &["metadata", REV, FILE],
        &["locate", REV, FILE, "1333"],
    ] {
        assert_eq!(call(&v, args, 0)?, reference(&v, args, true)?);
    }
    let render = v.join("renders").join(string(&first, "render"));
    fs::write(render.join("frames.bin"), b"damaged")?;
    call(&v, &["locate", REV, FILE, "0"], 1)?;
    assert_eq!(reference(&v, &index, true)?["reused"], 0);
    assert_eq!(native(&v, &index, 0)?["reused"], 1);
    fs::write(render.join("proxy.mp4"), b"changed")?;
    assert_eq!(native(&v, &index, 0)?["reused"], 0);
    assert_eq!(call(&v, &["locate", REV, FILE, "0"], 0)?["frame"], 0);
    assert_eq!(info(&v, FILE)?["custom"]["private"], "crew");
    Ok(())
}

fn external(program: &str, args: &[&str], cwd: &Path) -> Result<Vec<u8>> {
    let out = Command::new(program).args(args).current_dir(cwd).output()?;
    ensure!(
        out.status.success(),
        "{program}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(out.stdout)
}

fn create_vfr_fixture(root: &Path) -> Result<()> {
    external(
        "ffmpeg",
        &[
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=duration=3:size=192x128:rate=25",
            "-itsoffset",
            "0.35",
            "-f",
            "lavfi",
            "-i",
            "sine=duration=2:sample_rate=48000",
            "-vf",
            "select='if(lt(t,1),1,not(mod(n,3)))'",
            "-fps_mode",
            "vfr",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-output_ts_offset",
            "2",
            "-timecode",
            "01:02:03:04",
            "-metadata",
            "title=PrivateTitle",
            "scene.mov",
        ],
        root,
    )?;
    fs::write(root.join("zbroken.mp4"), b"unreadable media")?;
    fs::write(
        root.join("job.json"),
        json!({"purpose":"archive","files":[{"path":"scene.mov","role":"original"},
        {"path":"zbroken.mp4","role":"original"}]})
        .to_string(),
    )?;
    let bin = std::env::var_os("KEHPT_BIN").map_or_else(
        || Path::new(env!("CARGO_BIN_EXE_kehpt-studio")).with_file_name("kehpt"),
        std::path::PathBuf::from,
    );
    external(
        path(&bin.canonicalize()?),
        &["oml", "export", "job.json", "one"],
        root,
    )?;
    Ok(())
}

#[test]
#[ignore = "requires the kehpt CLI, FFmpeg and FFprobe"]
fn variable_frame_rate_delayed_audio_and_partial_failure() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let v = root.join("vault");
    create_vfr_fixture(root)?;
    let published = call(&v, &["publish", path(&root.join("one/Project.ml"))], 0)?;
    let rev = string(&published, "revision");
    let entries = call(&v, &["search", rev, "--query", "scene.mov"], 0)?;
    let file = string(&entries[0], "fid");
    let index = native(&v, &["index", rev], 2)?;
    assert_eq!(index["indexed"], 1);
    assert_eq!(
        index["failed"].as_array().context("missing errors")?.len(),
        1
    );
    let data = info(&v, file)?;
    assert_eq!(data["timeline"]["frames"], 41);
    assert_eq!(data["timeline"]["maxDrift"], "0");
    assert!(data["timeline"]["audio"]["sourceOffset"].is_string());
    assert_eq!(data["timecode"], "01:02:03:04");
    let proxy = v
        .join("renders")
        .join(string(&data, "render"))
        .join("proxy.mp4");
    let tags = external(
        "ffprobe",
        &["-v", "error", "-show_format", "-show_streams", path(&proxy)],
        root,
    )?;
    let tags = String::from_utf8(tags)?;
    assert!(!tags.contains("PrivateTitle") && !tags.contains("01:02:03:04"));
    let starts: Vec<_> = (0..75)
        .filter(|n| *n < 25 || n % 3 == 0)
        .map(|n| n * 40)
        .collect();
    for (n, start) in starts.iter().enumerate() {
        for ms in [*start, starts.get(n + 1).copied().unwrap_or(2920) - 1] {
            let hit = call(&v, &["locate", rev, file, &ms.to_string()], 0)?;
            assert_eq!(hit["frame"], n);
            assert_eq!(
                hit["sourceSeconds"],
                num_rational::BigRational::new((2000 + start).into(), 1000.into()).to_string()
            );
        }
    }
    call(&v, &["locate", rev, file, "2920"], 1)?;
    let png = root.join("answer.png");
    let args = ["locate", rev, file, "1110", "--png", path(&png)];
    let hit = native(&v, &args, 0)?;
    assert_eq!(hit["sourceSeconds"], "77/25");
    let expected = external(
        "ffmpeg",
        &[
            "-nostdin",
            "-v",
            "error",
            "-ss",
            "1.08",
            "-i",
            "scene.mov",
            "-map",
            "0:v:0",
            "-frames:v",
            "1",
            "-f",
            "image2pipe",
            "-c:v",
            "png",
            "-",
        ],
        root,
    )?;
    assert_eq!(fs::read(&png)?, expected);
    call(&v, &args, 1)?;
    assert_eq!(native(&v, &["index", rev], 2)?["reused"], 1);
    Ok(())
}

fn create_photo_fixture(work: &Path) -> Result<()> {
    external(
        "ffmpeg",
        &[
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=blue:size=192x128",
            "-frames:v",
            "1",
            "private.jpg",
        ],
        work,
    )?;
    external(
        "exiftool",
        &[
            "-overwrite_original",
            "-IFD0:Artist=CameraName",
            "-IPTC:By-line=WireName",
            "-XMP-dc:Creator=XmpName",
            "-XMP-dc:Title=OurTitle",
            "-EXIF:GPSLatitude=12",
            "-EXIF:GPSLatitudeRef=N",
            "private.jpg",
        ],
        work,
    )?;
    fs::write(
        work.join("photo.json"),
        json!({"purpose":"inventory","files":[{"path":"private.jpg","role":"original"}]})
            .to_string(),
    )?;
    let bin = std::env::var_os("KEHPT_BIN").map_or_else(
        || Path::new(env!("CARGO_BIN_EXE_kehpt-studio")).with_file_name("kehpt"),
        std::path::PathBuf::from,
    );
    external(
        path(&bin.canonicalize()?),
        &["oml", "export", "photo.json", "album"],
        work,
    )?;
    Ok(())
}

#[test]
#[ignore = "requires kehpt CLI, FFmpeg, FFprobe and ExifTool"]
fn photo_precedence_private_poster_and_lost_approval() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let work = tmp.path();
    create_photo_fixture(work)?;
    let v = work.join("vault");
    let published = call(&v, &["publish", path(&work.join("album/Project.ml"))], 0)?;
    let rev = string(&published, "revision");
    let index = ["index", rev];
    native(&v, &index, 0)?;
    let entries = call(&v, &["search", rev], 0)?;
    let fid = string(&entries[0], "fid");
    let asset = info(&v, fid)?;
    let poster = v
        .join("renders")
        .join(string(&asset, "render"))
        .join("poster.jpg");
    let read = external(
        "exiftool",
        &[
            "-json",
            "-G1",
            "-EXIF:All",
            "-IPTC:All",
            "-XMP:All",
            path(&poster),
        ],
        work,
    )?;
    assert_eq!(
        serde_json::from_slice::<Value>(&read)?,
        json!([{"SourceFile":path(&poster)}])
    );
    let details = call(&v, &["metadata", rev, fid], 0)?;
    assert_eq!(details["resolved"]["creator"]["value"], "XmpName");
    assert_eq!(details["resolved"]["creator"]["conflict"], true);
    let fields = ["share-fields", rev, fid, "--fields", "meta.title"];
    let preview = call(&v, &fields, 0)?;
    call(
        &v,
        &[&fields[..], &["--expect", string(&preview, "planToken")]].concat(),
        0,
    )?;
    let search = ["search", rev, "--shared"];
    assert_eq!(
        call(&v, &search, 0)?,
        json!([{"fid":fid,"meta.title":"OurTitle"}])
    );
    let tools = work.join("tools");
    fs::create_dir(&tools)?;
    for program in ["ffmpeg", "ffprobe"] {
        let binary = std::env::split_paths(&std::env::var_os("PATH").context("Missing PATH")?)
            .map(|p| p.join(program))
            .find(|p| p.is_file())
            .context("Missing decoder")?;
        std::os::unix::fs::symlink(binary.canonicalize()?, tools.join(program))?;
    }
    let status = Command::new(env!("CARGO_BIN_EXE_kehpt-studio"))
        .env("PATH", tools)
        .arg("--vault")
        .arg(&v)
        .args(index)
        .output()?;
    ensure!(
        status.status.success(),
        "Reindex failed: {}",
        String::from_utf8_lossy(&status.stderr)
    );
    assert_eq!(call(&v, &search, 0)?, json!([]));
    Ok(())
}
