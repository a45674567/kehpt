use crate::{library::*, models, photo::ext, storage::*, web::*};
use anyhow::{bail, ensure, Context, Result};
use minijinja::value::Kwargs;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::Arc,
};

fn render(src: &str, data: Value) -> Result<Reply> {
    let mut env = minijinja::Environment::new();
    env.add_function("url_for", |endpoint: String, kw: Kwargs| {
        let mut base = "/".to_owned();
        let mut query = url::form_urlencoded::Serializer::new(String::new());
        for k in kw.args() {
            if let Ok(v) = kw.peek::<minijinja::Value>(k) {
                if v.is_none() || v.is_undefined() {
                    continue;
                }
                if k == "asset" && endpoint == "transcript" {
                    base = format!("/transcript/{v}");
                } else {
                    query.append_pair(k, &v.to_string());
                }
            }
        }
        format!("{base}?{}", query.finish())
    });
    env.add_function("timestamp", |s: f64| {
        let s = s as u64;
        format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    });
    env.add_filter("truncate", |s: String, n: usize| {
        s.chars().take(n).collect::<String>()
    });
    env.add_filter("filesizeformat", |n: u64| {
        if n < 1_000_000 {
            format!("{:.1} kB", n as f64 / 1000.)
        } else {
            format!("{:.1} MB", n as f64 / 1e6)
        }
    });
    let source = src
        .replace(
            "<!-- video-lut -->",
            if data["lut_strength"].is_number() {
                include_str!("../../../kehpt/ui/templates/video-grade.js")
            } else {
                ""
            },
        )
        .replace("filters.items()", "filters|items")
        .replace("drives|sum(attribute='total')", "total")
        .replace("row.path.rsplit('.',1)[-1].lower()", "row.ext")
        .replace("row.path.rsplit('/',1)[-1]", "row.filename")
        .replace("online[row.drive]", "row.online")
        .replace("online[d.id]", "d.online")
        .replace("info.get(row.id)", "row.details")
        .replace("info[row.id].items()", "row.details|items")
        .replace("row.id in indexed", "row.indexed")
        .replace("'.'+ext", "'.'~ext")
        .replace(
            "filters.folder+item.name+'/'",
            "filters.folder~item.name~'/'",
        );
    env.add_template("library.html", &source)?;
    html(env.get_template("library.html")?.render(data)?)
}
const PLAYABLE: [&str; 8] = [
    ".mp4", ".webm", ".mov", ".mp3", ".wav", ".ogg", ".m4a", ".flac",
];
fn page(conn: &Connection, q: &Value, lut_strength: Option<u8>) -> Result<Reply> {
    let param = |k: &str| q[k].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
    let d = param("drive");
    let folder = param("folder").unwrap_or_default();
    let f = Find {
        query: text(&q["q"]).into(),
        duplicates: q["duplicates"] == "1",
        place: param("place"),
        person: param("person"),
        drive: d.clone(),
        album: param("album"),
        folder: Some(folder.clone()),
        similar: param("similar").map(|s| s.parse()).transpose()?,
        semantic: q["mode"] == "semantic",
        negative: param("negative"),
        limit: 61,
        offset: text(&q["offset"])
            .parse::<i64>()
            .unwrap_or_default()
            .clamp(0, 1_000_000_000),
        ..Default::default()
    };
    let mut drives=rows(conn,"SELECT d.*,count(a.id) total FROM drives d LEFT JOIN assets a ON a.drive=d.id AND a.present=1 GROUP BY d.id ORDER BY d.name",[])?;
    let mut total = 0;
    for drive in &mut drives {
        drive["online"] = json!(Path::new(text(&drive["root"])).is_dir());
        total += int(&drive["total"]);
    }
    let albums = rows(
        conn,
        "SELECT name,count(*) total FROM labels WHERE kind='album' GROUP BY name ORDER BY name",
        [],
    )?;
    let saved = bins(conn)?;
    let mut error = String::new();
    let mut list = match find(conn, &f) {
        Ok(v) => v,
        Err(e) if f.semantic => {
            error = e.to_string();
            vec![]
        }
        Err(e) => return Err(e),
    };
    let more = list.len() > 60;
    list.truncate(60);
    for r in &mut list {
        let p = Path::new(text(&r["path"])).to_owned();
        let online = Path::new(text(&r["root"])).is_dir();
        r["ext"] = json!(ext(&p));
        r["review"] =
            json!(crate::video::supported(text(&r["ext"])) && r["present"] == 1 && online);
        r["filename"] = json!(file_name(&p)?);
        r["online"] = json!(online);
        r["details"] = serde_json::from_str(text(&r["info"])).unwrap_or_default();
        if let (Some(lat), Some(lon)) = (r["latitude"].as_f64(), r["longitude"].as_f64()) {
            r["details"]["GPS"] = json!(format!("{lat:.6}°, {lon:.6}°"));
        }
        r["indexed"] = json!(conn
            .prepare_cached("SELECT 1 FROM photo_index WHERE asset=? AND preview=? AND version=?")?
            .exists(rusqlite::params![
                int(&r["id"]),
                r["preview"].as_str(),
                models::VERSION
            ])?);
    }
    let coverage = rows(
        conn,
        "SELECT count(*) photos,
          count(*) FILTER(WHERE EXISTS(SELECT 1 FROM photo_index v
          WHERE a.id=v.asset AND a.preview=v.preview AND v.version=?)) AS [indexed]
         FROM assets a JOIN drives d ON a.drive=d.id
         WHERE a.present=1 AND a.preview IS NOT NULL AND (? IS NULL OR d.name=?)",
        [Some(models::VERSION), d.as_deref(), d.as_deref()],
    )?
    .remove(0);
    let folders=rows(conn,"WITH paths AS (SELECT substr(a.path,length(?)+1) part FROM assets a JOIN drives d ON a.drive=d.id WHERE d.name=? AND a.present=1 AND substr(a.path,1,length(?))=?) SELECT substr(part,1,instr(part,'/')-1) name,count(*) total FROM paths WHERE instr(part,'/')>0 GROUP BY 1 ORDER BY 1",[&folder,d.as_deref().unwrap_or_default(),&folder,&folder])?;
    let parent = folder
        .trim_end_matches('/')
        .rsplit_once('/')
        .map(|(s, _)| format!("{s}/"))
        .unwrap_or_default();
    let map = match &f.place {
        Some(area) if error.is_empty() => crate::places::view(area, map_points(conn, &f)?)?,
        _ => Value::Null,
    };
    let filters = json!({"negative":f.negative,"person":f.person,"place":f.place,"q":f.query,"drive":f.drive,"album":f.album,"similar":f.similar,"mode":f.semantic.then_some("semantic"),"folder":folder,"duplicates":f.duplicates.then_some("1")});
    render(
        include_str!("../../../kehpt/ui/templates/library.html"),
        json!({"review_window":list.iter().any(|r| r["review"]==true).then_some(crate::video::WINDOW),"places_map":map,"lut_strength":lut_strength,"total":total,"error":error,"rows":list,"filters":filters,"offset":f.offset,"more":more,"page":60,"albums":albums,"drives":drives,"folders":folders,"parent":parent,"saved":saved,"coverage":coverage,"playable":PLAYABLE}),
    )
}
fn play(p: &Path, range: Option<&str>) -> Result<Reply> {
    let mime = media_type(p)?;
    let mut file = File::open(p)?;
    let n = file.metadata()?.len();
    media_reply(mime, n, range, |start, count| {
        file.seek(SeekFrom::Start(start))?;
        let mut bytes = vec![];
        (&mut file).take(count).read_to_end(&mut bytes)?;
        Ok(bytes)
    })
}
pub fn media_type(p: &Path) -> Result<&'static str> {
    Ok(match ext(p).as_str() {
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "flac" => "audio/flac",
        "m4a" => "audio/mp4",
        _ => bail!("Not playable"),
    })
}
pub fn media_reply(
    mime: &'static str,
    n: u64,
    range: Option<&str>,
    fetch: impl FnOnce(u64, u64) -> Result<Vec<u8>>,
) -> Result<Reply> {
    ensure!(n > 0, "Empty file");
    let (start, end) = if let Some(s) = range {
        let (from, to) = s
            .strip_prefix("bytes=")
            .and_then(|v| v.split_once('-'))
            .context("Invalid range")?;
        if from.is_empty() {
            (n.saturating_sub(to.parse()?), n - 1)
        } else {
            (
                from.parse()?,
                if to.is_empty() {
                    n - 1
                } else {
                    to.parse::<u64>()?.min(n - 1)
                },
            )
        }
    } else {
        (0, n - 1)
    };
    ensure!(start <= end && end < n, "Invalid range");
    let end = end.min(start.saturating_add(4_194_303));
    let count = end - start + 1;
    let bytes = fetch(start, count)?;
    ensure!(
        bytes.len() as u64 == count,
        "Media changed or read was incomplete"
    );
    let mut r = reply(mime, bytes);
    r.headers.push(("Accept-Ranges", "bytes".into()));
    if range.is_some() || end < n - 1 {
        r.status = 206;
        r.headers
            .push(("Content-Range", format!("bytes {start}-{end}/{n}")));
    }
    Ok(r)
}
pub fn run(
    dir: &Path,
    conn: &mut Connection,
    port: u16,
    no_browser: bool,
    grade: Option<crate::lut::Cube>,
) -> Result<Value> {
    let mut grid = None;
    let review_slot = Arc::new(());
    let keywords = Arc::new(std::sync::Mutex::new(models::Keywords::default()));
    serve(
        &ServerArgs {
            port,
            no_browser,
            host: "127.0.0.1".into(),
        },
        |req, url, data| {
            let mut q = json!({});
            for (k, v) in url.query_pairs() {
                q[k.as_ref()] = json!(v);
            }
            let path = url
                .path()
                .trim_start_matches('/')
                .split('/')
                .collect::<Vec<_>>();
            match (req.method().as_str(), path.as_slice()) {
                ("GET", [""]) => page(conn, &q, grade.as_ref().map(|g| g.strength)),
                ("GET", ["duplicates"]) => render(
                    include_str!("../../../kehpt/ui/templates/duplicates.html"),
                    crate::people::duplicates::page(dir, conn, &q)?,
                ),
                ("POST", ["duplicates"]) => json(crate::people::duplicates::index(dir, conn)?),
                ("POST", ["suggest", id]) => {
                    if Arc::strong_count(&keywords) > 1 {
                        return problem(409, "Still suggesting keywords. Try again in a moment.");
                    }
                    let source = models::reference(conn, id.parse()?)?;
                    let keywords = Arc::clone(&keywords);
                    Ok(background(move || {
                        let mut engine = keywords
                            .lock()
                            .map_err(|_| anyhow::anyhow!("Restart Library to suggest keywords"))?;
                        json(engine.suggest(source)?)
                    }))
                }
                ("POST", ["keywords", id]) => {
                    json(models::approve_keywords(conn, id.parse()?, &data)?)
                }
                ("GET", ["people"]) => render(
                    include_str!("../../../kehpt/ui/templates/people.html"),
                    crate::people::page(conn, &q)?,
                ),
                ("GET", ["face", id]) => Ok(reply(
                    "image/jpeg",
                    crate::people::crop(dir, conn, id.parse()?)?,
                )),
                ("POST", ["people"]) => json(crate::people::assign(conn, &data)?),
                ("POST", ["organize"]) => {
                    if data["kind"] == "forget-search" {
                        forget(conn, text(&data["name"]))?;
                    } else if data["kind"] == "search" {
                        let param = |k: &str| {
                            data[k]
                                .as_str()
                                .filter(|v| !v.is_empty())
                                .map(str::to_owned)
                        };
                        let search = Find {
                            query: text(&data["q"]).into(),
                            semantic: data["mode"] == "semantic",
                            negative: param("negative"),
                            duplicates: data["duplicates"] == "1",
                            drive: param("drive"),
                            folder: param("folder"),
                            album: param("album"),
                            person: param("person"),
                            place: param("place"),
                            similar: param("similar").map(|s| s.parse()).transpose()?,
                            ..Default::default()
                        };
                        save(conn, text(&data["name"]), &search)?;
                    } else {
                        label(
                            conn,
                            text(&data["kind"]),
                            text(&data["name"]),
                            &serde_json::from_value::<Vec<i64>>(data["ids"].clone())?,
                            data.get("remove").is_some(),
                        )?;
                    }
                    let mut loc = url::form_urlencoded::Serializer::new(String::new());
                    for key in [
                        "drive",
                        "folder",
                        "album",
                        "mode",
                        "q",
                        "similar",
                        "negative",
                        "offset",
                        "duplicates",
                        "place",
                        "person",
                    ] {
                        if let Some(v) = data[key].as_str() {
                            loc.append_pair(key, v);
                        }
                    }
                    let mut r = reply("text/plain", "");
                    r.status = 303;
                    r.headers.push(("Location", format!("/?{}", loc.finish())));
                    Ok(r)
                }
                ("GET", ["preview", id]) => {
                    let name: String = conn.query_row(
                        "SELECT preview FROM assets WHERE id=?",
                        [id.parse::<i64>()?],
                        |r| r.get(0),
                    )?;
                    let bytes = if q["lut"] == "1" {
                        let lut = grade.as_ref().context("No LUT selected")?;
                        let mut im = models::cached_image(dir, &name)?;
                        lut.apply(&mut im);
                        crate::photo::jpeg(&im, 90)?
                    } else {
                        models::cached_bytes(dir, &name)?
                    };
                    Ok(reply("image/jpeg", bytes))
                }
                ("GET", ["video-lut"]) => {
                    let lut = grade.as_ref().context("No LUT selected")?;
                    let pixels = grid.get_or_insert_with(|| lut.video_grid());
                    Ok(reply("application/octet-stream", pixels.clone()))
                }
                ("POST", ["review", id]) => {
                    let start = data["start"]
                        .as_u64()
                        .context("Enter a start time in whole seconds")?;
                    let r=rows(conn,"SELECT a.*,d.root FROM assets a JOIN drives d ON a.drive=d.id WHERE a.id=?",[id.parse::<i64>()?])?.pop().context("Missing asset")?;
                    if Arc::strong_count(&review_slot) > 1 {
                        return problem(
                            409,
                            "A preview is already being prepared. Try again shortly.",
                        );
                    }
                    let slot = Arc::clone(&review_slot);
                    Ok(background(move || {
                        let _slot = slot;
                        crate::video::review(&r, start)
                    }))
                }
                ("GET", ["play", id]) => {
                    let r=rows(conn,"SELECT a.*,d.root FROM assets a JOIN drives d ON a.drive=d.id WHERE a.id=?",[id.parse::<i64>()?])?.pop().context("Missing asset")?;
                    play(&source(&r)?, header(req, "Range"))
                }
                ("GET", ["transcript", id]) => {
                    let r = transcript(conn, id.parse()?)?;
                    let p = Path::new(text(&r["path"]));
                    let available = source(&r).is_ok();
                    render(
                        include_str!("../../../kehpt/ui/templates/transcript.html"),
                        json!({"asset":r["id"],"query":text(&q["q"]),"name":file_name(p)?,"segments":r["segments"],"language":r["language"],"audio":matches!(ext(p).as_str(),"mp3"|"wav"|"ogg"|"flac"|"m4a"),"playable":available&&PLAYABLE.contains(&format!(".{}",ext(p)).as_str()),"changed":!available&&Path::new(text(&r["root"])).is_dir()}),
                    )
                }
                _ => bail!("Unknown route"),
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disconnected_drive_still_renders_search_and_transcript() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let conn = db(temp.path(), true, true)?;
        conn.execute(
            "INSERT INTO drives(id,name,root) VALUES(1,'Voice',?)",
            [utf(&temp.path().join("unplugged"))?],
        )?;
        conn.execute_batch(
            "INSERT INTO assets(id,drive,path,size,present) VALUES(1,1,'speech.flac',100,1);
            INSERT INTO speech VALUES(1,'legacy',NULL,'en','country','[[0.0,\"country\"]]');",
        )?;
        let response = page(&conn, &json!({"q":"country"}), None)?;
        let body = String::from_utf8(response.bytes)?;
        assert!(
            body.contains("Offline")
                && body.contains("speech.flac")
                && body.contains("View transcript")
        );
        assert!(!body.contains("src=\"/play/1\""));
        assert_eq!(transcript(&conn, 1)?["segments"][0][1], "country");
        Ok(())
    }
}
