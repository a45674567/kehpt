//! Publish a complete drive scan in one transaction. Cached previews are reusable
//! even if the drive disconnects or the photographer stops before commit.
use super::*;
use std::io::Read;

fn probe(p: &Path, places: bool) -> Result<(Value, Option<(f64, f64)>)> {
    let data=crate::video::ffprobe()?.args(["-v","error","-protocol_whitelist","file","-show_entries","stream=codec_type,codec_name,width,height,pix_fmt,field_order,display_aspect_ratio,avg_frame_rate,sample_rate:stream_tags=timecode:format=bit_rate,duration:format_tags=timecode,location,com.apple.quicktime.location.ISO6709,com.apple.quicktime.model,creation_time","-of","json"]).arg(p).output()?;
    let v: Value = serde_json::from_slice(&data.stdout)?;
    let mut info = json!({});
    for item in v["streams"].as_array().context("No streams")? {
        if item["codec_type"] == "video" {
            info["Video"] = item["codec_name"].clone();
            info["Dimensions"] = json!(format!("{} × {}", item["width"], item["height"]));
            info["Pixel format"] = item["pix_fmt"].clone();
            if let Some(aspect) = item["display_aspect_ratio"]
                .as_str()
                .filter(|v| *v != "0:1" && *v != "N/A")
            {
                info["Display aspect ratio"] = json!(aspect);
            }
            if let Some(order) = item["field_order"].as_str() {
                info["Field order"] = json!(match order {
                    "tt" | "bt" => "Interlaced · top field first",
                    "bb" | "tb" => "Interlaced · bottom field first",
                    "progressive" => "Progressive",
                    _ => "Unknown",
                });
            }
            info["Frame rate"] = item["avg_frame_rate"].clone();
        } else if item["codec_type"] == "audio" {
            info["Audio"] = item["codec_name"].clone();
            info["Sample rate"] = item["sample_rate"].clone();
        }
        if item["tags"]["timecode"].is_string() {
            info["Timecode"] = item["tags"]["timecode"].clone();
        }
    }
    if v["format"]["tags"]["timecode"].is_string() {
        info["Timecode"] = v["format"]["tags"]["timecode"].clone();
    }
    if let Ok(s) = text(&v["format"]["duration"]).parse::<f64>() {
        info["Duration"] = json!(format!("{s:.2} s"))
    }
    if let Ok(b) = text(&v["format"]["bit_rate"]).parse::<u64>() {
        info["Bitrate"] = json!(format!("{} kbps", b / 1000))
    }
    let tags = &v["format"]["tags"];
    for (tag, key) in [
        ("com.apple.quicktime.model", "Camera"),
        ("creation_time", "Captured"),
    ] {
        if tags[tag].is_string() {
            info[key] = tags[tag].clone();
        }
    }
    let gps = if places {
        ["com.apple.quicktime.location.ISO6709", "location"]
            .iter()
            .find_map(|key| crate::places::quicktime(text(&tags[*key])))
    } else {
        None
    };
    Ok((info, gps))
}
fn store_details(
    db: &Connection,
    id: i64,
    places: bool,
    info: &Value,
    gps: Option<(f64, f64)>,
) -> Result<()> {
    let (lat, lon) = gps.unzip();
    let place = gps.map(|(lat, lon)| crate::places::key(lat, lon));
    db.execute("INSERT OR REPLACE INTO asset_details(asset,preview,details,opted_in,place,latitude,longitude)
        SELECT id,preview,?,?,?,?,? FROM assets WHERE id=?",params![info.to_string(),places,place,lat,lon,id])?;
    Ok(())
}
fn captions(p: &Path) -> Result<String> {
    for e in ["srt", "vtt", "SRT", "VTT"] {
        let path = p.with_extension(e);
        if path.is_file() && !path.is_symlink() {
            let mut bytes = vec![];
            fs::File::open(path)?
                .take(2 * 1024 * 1024)
                .read_to_end(&mut bytes)?;
            return Ok(String::from_utf8_lossy(&bytes)
                .trim_start_matches('\u{feff}')
                .lines()
                .map(str::trim)
                .filter(|s| {
                    !s.is_empty()
                        && !s.contains("-->")
                        && *s != "WEBVTT"
                        && s.parse::<u64>().is_err()
                })
                .collect::<Vec<_>>()
                .join(" "));
        }
    }
    Ok(String::new())
}
fn check_stop(stop: &impl Fn() -> bool) -> Result<()> {
    if stop() {
        return Err(transfer::stopped(
            "Scan stopped. The last saved catalogue is unchanged.",
        ));
    }
    Ok(())
}

fn check_drive(source: &transfer::Anchor<'_>) -> Result<()> {
    ensure!(source.current(), "The scan location changed or disconnected. Reconnect the original drive and scan again. The last saved catalogue is unchanged.");
    Ok(())
}

fn scan_digest(
    path: &Path,
    size: u64,
    stop: &impl Fn() -> bool,
    mut update: impl FnMut(u64) -> Result<()>,
) -> Result<String> {
    let (mut bytes, mut reported) = (0u64, 0);
    let hash = digest_with_progress(fs::File::open(path)?, |n| {
        bytes += n as u64;
        if bytes - reported >= 16 * 1024 * 1024 {
            check_stop(stop)?;
            update(bytes)?;
            reported = bytes;
        }
        Ok(())
    })?;
    ensure!(bytes == size, "File length changed during scan");
    Ok(hash)
}

// Catalogues from older versions have no directory identity. Before binding
// one, look for evidence of continuity among files from the last scan. Only
// open paths from this walk, never arbitrary paths from the database.
fn check_first_binding(
    db: &Connection,
    drive: i64,
    src: &Path,
    paths: &[PathBuf],
    stop: &impl Fn() -> bool,
) -> Result<()> {
    let mut previous =
        db.prepare("SELECT path,size,mtime,digest FROM assets WHERE drive=? AND present=1")?;
    let mut rows = previous.query([drive])?;
    let mut populated = false;
    while let Some(row) = rows.next()? {
        if !populated {
            transfer::progress("Checking previous scan", 0, 0, 0);
            populated = true;
        }
        check_stop(stop)?;
        let expected = src.join(row.get::<_, String>(0)?);
        let Ok(index) = paths.binary_search(&expected) else {
            continue;
        };
        let path = &paths[index];
        let (size, mtime) = stamp(path)?;
        if size == 0 || size != row.get::<_, u64>(1)? {
            continue;
        }
        if let Some(saved) = row.get::<_, Option<String>>(3)? {
            let hash = scan_digest(path, size, stop, |bytes| {
                transfer::progress("Checking previous scan", 0, 0, bytes);
                Ok(())
            })?;
            if saved == hash {
                return Ok(());
            }
        } else if mtime == row.get::<_, i64>(2)? {
            return Ok(());
        }
    }
    ensure!(
        !populated,
        "No files match the previous scan. Check the drive and folder. The last scan is unchanged."
    );
    Ok(())
}

pub(super) fn run(
    db: &mut Connection,
    dir: &Path,
    src: &Path,
    name: &str,
    depth: &str,
    places: bool,
    stop: &impl Fn() -> bool,
) -> Result<Value> {
    transfer::separate(src, dir)?;
    ensure!(!name.trim().is_empty(), "Set a drive name");
    check_stop(stop)?;
    let source = transfer::Anchor::open(src)?;
    // Serialize discovery too, so an older file list cannot replace a newer scan.
    let tx = db.transaction_with_behavior(Immediate)?;
    tx.execute(
        "INSERT OR IGNORE INTO drives(name,root) VALUES(?,?)",
        params![name, utf(src)?],
    )?;
    let drive: i64 = tx
        .query_row(
            "SELECT id FROM drives WHERE name=? AND root=?",
            params![name, utf(src)?],
            |r| r.get(0),
        )
        .context("Drive name or path is already in use")?;
    let identity = drive::fingerprint(&source)?;
    let known = drive::check_scan(&tx, drive, &identity)?;
    transfer::progress("Finding files", 0, 0, 0);
    let mut paths = Vec::new();
    for entry in walk_files(walkdir::WalkDir::new(src)) {
        paths.push(entry?);
        if paths.len().is_multiple_of(256) {
            check_stop(stop)?;
            check_drive(&source)?;
            transfer::progress(&format!("{} files found", paths.len()), 0, 0, 0);
        }
    }
    paths.sort();
    check_stop(stop)?;
    check_drive(&source)?;
    // An unmounted volume can leave a perfectly readable, empty mount point.
    if paths.is_empty() {
        ensure!(
            !tx.prepare("SELECT 1 FROM assets WHERE drive=? AND present=1")?.exists([drive])?,
            "No files found at a previously populated location. Check that the original drive is connected and scan again. The last saved catalogue is unchanged."
        );
    }
    if !known {
        check_first_binding(&tx, drive, src, &paths, stop)?;
    }
    // Turning Places off also removes locations for missing files on this drive.
    tx.execute("DELETE FROM asset_details WHERE asset IN (SELECT id FROM assets WHERE drive=?) AND (opted_in<>? OR ?='metadata')",params![drive,places,depth])?;
    tx.execute("UPDATE assets SET present=0 WHERE drive=?", [drive])?;
    let (mut total, mut cached, mut unavailable) = (0usize, 0, 0);
    let deep = depth == "deep";
    let mut hashed = 0u64;
    let count = paths.len();
    let stage = if deep {
        "Checking files and building previews"
    } else {
        "Indexing files"
    };
    transfer::progress(stage, 0, count, 0);
    for path in paths {
        check_stop(stop)?;
        if total.is_multiple_of(256) {
            check_drive(&source)?;
        }
        let rel = utf(path.strip_prefix(src)?)?.replace(std::path::MAIN_SEPARATOR, "/");
        let (size, t) = stamp(&path)?;
        let old = rows(
            &tx,
            "SELECT a.*,p.asset AS has_details FROM assets a LEFT JOIN asset_details p ON p.asset=a.id AND p.preview IS a.preview WHERE a.drive=? AND a.path=?",
            params![drive, rel],
        )?
        .pop()
        .unwrap_or_default();
        // A replacement may preserve both size and modification time.
        let hash = if deep {
            let hash = scan_digest(&path, size, stop, |bytes| {
                check_drive(&source)?;
                transfer::progress(stage, total, count, hashed + bytes);
                Ok(())
            })?;
            hashed += size;
            Some(hash)
        } else {
            None
        };
        let same = old["size"] == size
            && old["mtime"] == t
            && (!deep || old["digest"].as_str() == hash.as_deref());
        let av = deep && media(&ext(&path));
        let capture = depth != "metadata" && photo(&path);
        total += 1;
        let mut metadata = None;
        let id = if same
            && old["depth"] == depth
            && (!capture
                || old["preview"]
                    .as_str()
                    .is_some_and(|s| models::preview(dir, s).is_ok_and(|p| p.is_file())))
        {
            cached += 1;
            let id = int(&old["id"]);
            tx.execute("UPDATE assets SET present=1 WHERE id=?", [id])?;
            // Fill missing RAW metadata without rebuilding a valid preview.
            if capture
                && (old["camera"].is_null() || text(&old["camera"]).starts_with('"'))
                && matches!(ext(&path).as_str(), "x3f" | "raf" | "orf" | "rw2" | "cr3")
            {
                let info = read_exif(&path, places);
                if info["camera"].is_string() {
                    tx.execute(
                        "UPDATE assets SET camera=?,captured=coalesce(?,captured) WHERE id=?",
                        params![info["camera"].as_str(), info["capture_ts"].as_f64(), id],
                    )?;
                    metadata = Some(info);
                }
            }
            id
        } else {
            let mut preview = None;
            let mut ph = None;
            let mut rgb = None;
            let mut camera_data = json!({});
            if capture {
                camera_data = read_exif(&path, places);
                match thumbnail(
                    &path,
                    &dir.join("previews"),
                    if deep { 768 } else { 320 },
                    hash.as_deref(),
                ) {
                    Ok(p) => {
                        let im = decode(&p)?;
                        preview = Some(file_name(&p)?.to_owned());
                        let (fingerprint, colour) = signature(&im);
                        ph = Some(fingerprint);
                        rgb = Some(colour);
                    }
                    Err(e) => {
                        eprintln!("Cannot preview {}: {e}", path.display());
                        unavailable += 1;
                    }
                }
            }
            let id:i64=tx.query_row("INSERT INTO assets(drive,path,size,mtime,depth,preview,phash,rgb,digest,camera,captured,present) VALUES(?,?,?,?,?,?,?,?,?,?,?,1)
 ON CONFLICT(drive,path) DO UPDATE SET size=excluded.size,mtime=excluded.mtime,depth=excluded.depth,preview=excluded.preview,phash=excluded.phash,rgb=excluded.rgb,digest=excluded.digest,camera=excluded.camera,captured=excluded.captured,present=1 RETURNING id",params![drive,rel,size,t,depth,preview,ph,rgb,hash,camera_data["camera"].as_str(),camera_data["capture_ts"].as_f64()],|r|r.get(0))?;
            metadata = Some(camera_data);
            if !same {
                tx.execute("DELETE FROM speech WHERE asset=?", [id])?;
            }
            tx.execute(
                "DELETE FROM photo_vectors WHERE asset=? AND preview IS NOT ?",
                params![id, preview],
            )?;
            tx.execute("DELETE FROM media WHERE asset=?", [id])?;
            id
        };
        if capture && (metadata.is_some() || old["has_details"].is_null()) {
            let data = metadata.unwrap_or_else(|| read_exif(&path, places));
            let lat = data["latitude"].as_f64();
            let lon = data["longitude"].as_f64();
            let mut info = json!({});
            for (key, title) in [
                ("camera", "Camera"),
                ("lens", "Lens"),
                ("date", "Captured"),
                ("iso", "ISO"),
                ("aperture", "Aperture (f-number)"),
                ("shutter", "Shutter (seconds)"),
                ("focal_mm", "Focal length (mm)"),
            ] {
                if !data[key].is_null() {
                    info[title] = data[key].clone();
                }
            }
            store_details(&tx, id, places, &info, lat.zip(lon))?;
        }
        if av {
            let cached_info = if same && old["depth"] == depth && !old["has_details"].is_null() {
                rows(&tx, "SELECT info FROM media WHERE asset=?", [id])?
                    .pop()
                    .and_then(|r| r["info"].as_str().map(str::to_owned))
                    .filter(|v| v != "{}")
            } else {
                None
            };
            let details = if let Some(info) = cached_info {
                info
            } else {
                let (info, gps) = probe(&path, places).unwrap_or_else(|_| (json!({}), None));
                store_details(&tx, id, places, &json!({}), gps)?;
                info.to_string()
            };
            tx.execute(
                "INSERT OR REPLACE INTO media VALUES(?,?,?)",
                params![id, details, captions(&path)?],
            )?;
        }
        ensure!(stamp(&path)? == (size, t), "File changed during scan");
        transfer::progress(stage, total, count, hashed);
    }
    check_stop(stop)?;
    check_drive(&source)?;
    tx.execute(
        "UPDATE drives SET depth=?,scanned=unixepoch() WHERE id=?",
        params![depth, drive],
    )?;
    let missing: i64 = tx.query_row(
        "SELECT count(*) FROM assets WHERE drive=? AND present=0",
        [drive],
        |r| r.get(0),
    )?;
    let located:i64=tx.query_row("SELECT count(*) FROM asset_details p JOIN assets a ON a.id=p.asset WHERE a.drive=? AND a.present=1 AND p.place IS NOT NULL",[drive],|r|r.get(0))?;
    check_stop(stop)?;
    transfer::progress("Saving catalogue", total, count, hashed);
    if total > 0 {
        drive::remember(&tx, drive, &source, &identity)?;
    }
    check_drive(&source)?;
    tx.commit()?;
    Ok(
        json!({"located":located,"files":total,"missing":missing,"cached":cached,"unavailable_previews":unavailable}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_or_replaced_root_after_preview_keeps_previous_scan() -> Result<()> {
        for swap in [false, true] {
            let tmp = tempfile::tempdir()?;
            let base = root(tmp.path())?;
            let catalog = base.join("store");
            let source = base.join("archive");
            fs::create_dir(&catalog)?;
            fs::create_dir(&source)?;
            let photo = source.join("one.jpg");
            image::RgbImage::new(40, 30).save(&photo)?;
            let mut conn = db(&catalog, true, true)?;
            run(
                &mut conn,
                &catalog,
                &source,
                "Archive",
                "metadata",
                false,
                &|| false,
            )?;
            label(&mut conn, "tag", "Retain", &[1], false)?;
            let query = Find {
                limit: 10,
                ..Default::default()
            };
            let before = find(&conn, &query)?;
            assert_eq!(before.len(), 1);
            let attempt = run(
                &mut conn,
                &catalog,
                &source,
                "Archive",
                "deep",
                true,
                &|| {
                    // Wait until a preview exists. This triggers after the asset has
                    // been updated in the transaction, before publication.
                    if !catalog.join("previews").exists() {
                        return false;
                    }
                    if swap {
                        fs::rename(&source, base.join("unplugged")).unwrap();
                        fs::create_dir(&source).unwrap();
                        fs::write(&photo, b"different drive, same path").unwrap();
                    }
                    !swap
                },
            );
            let message = attempt.unwrap_err().to_string();
            assert!(
                message.contains(if swap { "disconnected" } else { "Scan stopped" }),
                "{message}"
            );
            assert_eq!(find(&conn, &query)?, before);
            let snapshot = overview(&catalog)?;
            assert_eq!(snapshot["drives"][0]["depth"], "metadata");
            assert_eq!(snapshot["frames"], json!([]));
            if !swap {
                run(
                    &mut conn,
                    &catalog,
                    &source,
                    "Archive",
                    "deep",
                    true,
                    &|| false,
                )?;
                assert_eq!(overview(&catalog)?["frames"].as_array().unwrap().len(), 1);
            }
        }
        Ok(())
    }
}
