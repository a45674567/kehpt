pub(crate) mod attention;
use crate::{
    cull, edit, photo,
    retouch::{backdrop, gradient},
    storage::*,
    transfer,
};
use anyhow::{bail, ensure, Context, Result};
use rusqlite::{params, Connection, TransactionBehavior::Immediate};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};
use tiny_http::{Header, Request, Response, Server};

#[derive(clap::Args)]
pub struct ServerArgs {
    #[arg(short, long, default_value_t = 7842)]
    pub port: u16,
    #[arg(long,default_value="127.0.0.1",value_parser=["127.0.0.1","localhost"])]
    pub host: String,
    #[arg(long)]
    pub no_browser: bool,
}
type Worker = Box<dyn FnOnce() -> Result<Reply> + Send>;
pub struct Reply {
    worker: Option<Worker>,
    pub bytes: Vec<u8>,
    pub mime: &'static str,
    pub headers: Vec<(&'static str, String)>,
    pub status: u16,
}
pub fn reply(mime: &'static str, data: impl Into<Vec<u8>>) -> Reply {
    Reply {
        worker: None,
        bytes: data.into(),
        mime,
        headers: Vec::new(),
        status: 200,
    }
}
// Move expensive, independent work off the catalogue thread. Callers
// reserve a worker slot before handing off a request.
pub fn background(worker: impl FnOnce() -> Result<Reply> + Send + 'static) -> Reply {
    Reply {
        worker: Some(Box::new(worker)),
        ..reply("text/plain", "")
    }
}

pub fn json(v: Value) -> Result<Reply> {
    Ok(reply("application/json", serde_json::to_vec(&v)?))
}
pub fn problem(status: u16, message: &str) -> Result<Reply> {
    let mut r = json(json!({"error":message}))?;
    r.status = status;
    Ok(r)
}
pub fn html(s: String) -> Result<Reply> {
    Ok(reply(
        "text/html; charset=utf-8",
        crate::ui_theme::embed(&s),
    ))
}
pub fn header<'a>(r: &'a Request, k: &'static str) -> Option<&'a str> {
    r.headers()
        .iter()
        .find(|h| h.field.equiv(k))
        .map(|h| h.value.as_str())
}
pub fn serve(
    args: &ServerArgs,
    mut handler: impl FnMut(&Request, &url::Url, Value) -> Result<Reply>,
) -> Result<Value> {
    let srv = Server::http(("127.0.0.1", args.port)).map_err(|e| anyhow::anyhow!("{e}"))?;
    let port = srv.server_addr().to_ip().unwrap().port();
    let hosts = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    let base = format!("http://{}:{port}/", args.host);
    eprintln!("Open {base} · Ctrl+C to stop");
    if !args.no_browser {
        #[cfg(target_os = "macos")]
        let opener = "open";
        #[cfg(windows)]
        let opener = "explorer.exe";
        #[cfg(not(any(windows, target_os = "macos")))]
        let opener = "xdg-open";
        let _ = Command::new(opener).arg(&base).spawn();
    }
    for mut req in srv.incoming_requests() {
        let mut status = 400;
        let outcome = (|| -> Result<Reply> {
            status = 403;
            let host = header(&req, "Host").context("No host")?;
            ensure!(
                hosts.iter().any(|h| h == host)
                    && matches!(
                        header(&req, "Sec-Fetch-Site"),
                        None | Some("same-origin" | "none")
                    )
                    && header(&req, "Origin").is_none_or(|v| v == format!("http://{host}")),
                "Only same-origin requests accepted"
            );
            status = 400;
            ensure!(
                matches!(req.method().as_str(), "GET" | "POST"),
                "Method not allowed"
            );
            let url = url::Url::parse(&base)?.join(req.url())?;
            status = 413;
            // Eight 512px alpha planes, even when incompressible, fit in 3 MiB.
            let limit = if url.path().starts_with("/edit/") && req.method().as_str() == "POST" {
                3 * 1024 * 1024
            } else if url.path() == "/api/preset" {
                1024 * 1024
            } else {
                65536
            };
            ensure!(
                req.body_length().unwrap_or_default() <= limit,
                "Body too large"
            );
            let mut body = Vec::new();
            req.as_reader()
                .take(limit as u64 + 1)
                .read_to_end(&mut body)?;
            ensure!(body.len() <= limit, "Body too large");
            status = 400;
            let data = if url.path() == "/organize"
                && header(&req, "Content-Type") == Some("application/x-www-form-urlencoded")
            {
                let mut form = json!({"ids":[]});
                for (k, v) in url::form_urlencoded::parse(&body) {
                    if k == "ids" {
                        form["ids"]
                            .as_array_mut()
                            .unwrap()
                            .push(json!(v.parse::<i64>()?))
                    } else {
                        form[k.as_ref()] = json!(v);
                    }
                }
                form
            } else if body.is_empty() {
                Value::Null
            } else {
                ensure!(
                    header(&req, "Content-Type")
                        .unwrap_or_default()
                        .split(';')
                        .next()
                        == Some("application/json"),
                    "Expected JSON"
                );
                serde_json::from_slice(&body)?
            };
            handler(&req, &url, data)
        })();
        match outcome {
            Ok(mut r) if r.worker.is_some() => {
                let worker = r.worker.take().unwrap();
                std::thread::spawn(move || respond(req, worker(), 400));
            }
            result => respond(req, result, status),
        }
    }
    Ok(Value::Null)
}
fn respond(req: Request, outcome: Result<Reply>, status: u16) {
    let result = outcome.unwrap_or_else(|e| {
        let mut r = reply(
            "application/json",
            json!({"error":e.to_string()}).to_string(),
        );
        r.status = status;
        r
    });
    // The complete body is already in memory. Keep a known Content-Length
    // even when embedded webfonts push a page past tiny_http's 32 KiB limit.
    let mut response = Response::from_data(result.bytes)
        .with_chunked_threshold(usize::MAX)
        .with_status_code(result.status);
    let policy = concat!(
            "default-src 'self'; img-src 'self' blob: data:; media-src 'self' blob:; font-src 'self' data:; ",
            "script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; ",
            "object-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'"
        );
    for (k, v) in [
        ("Content-Type", result.mime),
        ("Cache-Control", "no-store"),
        ("X-Frame-Options", "DENY"),
        ("X-Content-Type-Options", "nosniff"),
        ("Cross-Origin-Resource-Policy", "same-origin"),
        ("Referrer-Policy", "same-origin"),
        ("Content-Security-Policy", policy),
    ]
    .into_iter()
    .chain(result.headers.iter().map(|(k, v)| (*k, v.as_str())))
    {
        response.add_header(Header::from_bytes(k, v).unwrap());
    }
    let _ = req.respond(response);
}
pub fn rate(
    conn: &mut Connection,
    id: Option<i64>,
    input: &Value,
    override_call: bool,
) -> Result<Value> {
    let ids = if let Some(i) = id {
        vec![i]
    } else {
        input["ids"]
            .as_array()
            .context("Select frames")?
            .iter()
            .map(int)
            .collect()
    };
    ensure!(
        (1..=250).contains(&ids.len())
            && ids.iter().all(|i| *i > 0)
            && ids.iter().collect::<HashSet<_>>().len() == ids.len(),
        "Select 1–250 unique frames"
    );
    let keep = if override_call {
        input["selected"].as_bool().context("Expected boolean")?
    } else {
        ensure!(
            input["star"].as_u64().is_some_and(|s| s <= 5),
            "Expected 0–5 stars"
        );
        true
    };
    let tx = conn.transaction_with_behavior(Immediate)?;
    let mut results = vec![];
    for i in ids {
        let row=rows(&tx,"SELECT sel.*,s.composite FROM selections sel JOIN scores s USING(image_id) WHERE sel.image_id=?",[i])?.pop().context("Missing frame")?;
        let was = int(&row["selected"]) == 1;
        let score = number(&row["composite"]);
        let star = if override_call {
            if !keep {
                0
            } else if score < 0.5 {
                3
            } else if score < 0.75 {
                4
            } else {
                5
            }
        } else {
            int(&input["star"])
        };
        if !override_call && !was && star == 0 {
            results.push(json!({"image_id":i,"selected":false,"star":row["star"],"changed":false,"maybe":maybe(&row)}));
            continue;
        }
        let mut reason = text(&row["reason"]).to_owned();
        if !reason.contains("[human-override]") {
            reason.push_str(" [human-override]")
        }
        tx.execute("UPDATE selections SET selected=?,star=?,colour_label=?,pick_flag=?,human_override=1,reason=?,selected_at=unixepoch() WHERE image_id=?",params![keep,star,if keep{"green"}else{""},if keep{"pick"}else{"reject"},reason.trim(),i])?;
        if override_call || (!was && int(&row["human_override"]) == 0) {
            tx.execute("INSERT INTO corrections(image_id,ai_decision,human_decision,composite_score) VALUES(?,?,?,?)",params![i,was,keep,score])?;
        }
        results
            .push(json!({"image_id":i,"selected":keep,"star":star,"changed":true,"maybe":false}));
    }
    tx.commit()?;
    let mut ret = if id.is_some() {
        results.remove(0)
    } else {
        json!({"results":results})
    };
    ret["success"] = json!(true);
    Ok(ret)
}
/// Serve only a generated gallery page and the proof JPEGs it references.
/// Never serve arbitrary HTML, manifests or other files from the folder.
pub fn proof(folder: &Path, server: &ServerArgs) -> Result<Value> {
    use sha2::{Digest, Sha256};
    use std::collections::HashMap;
    let dir = root(folder)?;
    let manifest = read_json(&within(&dir, &dir.join("manifest.json"))?, 32 * 1024 * 1024)?;
    let gallery_id = text(&manifest["gallery_id"]);
    ensure!(
        manifest["completed"] == true
            && gallery_id.len() == 32
            && gallery_id.bytes().all(|c| c.is_ascii_hexdigit()),
        "Choose a completed proof gallery"
    );
    let entries = manifest["entries"]
        .as_array()
        .context("Missing proof entries")?;
    ensure!(!entries.is_empty(), "Empty proof gallery");
    let mut images = HashMap::new();
    for photo in entries {
        let id = photo["id"].as_u64().context("Invalid proof ID")?;
        let file = text(&photo["file"]);
        let hash = text(&photo["sha256"]);
        ensure!(
            id > 0
                && file == format!("photo-{id:06}.jpg")
                && hash.len() == 64
                && hash.bytes().all(|c| c.is_ascii_hexdigit())
                && images.insert(file, hash).is_none(),
            "Invalid or duplicate proof entry"
        );
    }
    let title = manifest["title"].as_str().unwrap_or("Proofs");
    let prices = manifest
        .get("prices")
        .cloned()
        .map(crate::orders::Prices::parse)
        .transpose()?;
    let page = edit::proof_page(title, &manifest["entries"], gallery_id, prices.as_ref())?;
    serve(server, |req, url, _| {
        if req.method().as_str() != "GET" {
            return problem(405, "Proof previews are read-only");
        }
        if matches!(url.path(), "/" | "/index.html") {
            return Ok(reply("text/html; charset=utf-8", page.clone()));
        }
        let file = url.path().strip_prefix('/').unwrap_or_default();
        let Some(hash) = images.get(file) else {
            return problem(404, "Unknown proof");
        };
        let path = within(&dir, &dir.join(file))?;
        if !path.is_file() {
            return problem(404, "Missing proof");
        }
        const MAX_PROOF: u64 = 64 * 1024 * 1024;
        let mut bytes = Vec::new();
        std::fs::File::open(path)?
            .take(MAX_PROOF + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_PROOF
            || !bytes.starts_with(&[0xff, 0xd8])
            || !hash.eq_ignore_ascii_case(&format!("{:x}", Sha256::digest(&bytes)))
        {
            return problem(409, "The proof has changed. Recreate the gallery.");
        }
        Ok(reply("image/jpeg", bytes))
    })
}

/// Sample the same relative position in each oriented original. Pin the
/// crop to the image at the edges and never enlarge a small original.
fn detail(dir: &Path, conn: &Connection, id: i64, x: u32, y: u32) -> Result<Reply> {
    use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder};
    const UNITS: u32 = 10000;
    ensure!(x <= UNITS && y <= UNITS, "Choose a point inside the photo");
    let path = edit::original(dir, conn, id)?;
    let hash = digest(&path)?;
    ensure!(
        crate::recovery::check(conn, id, &path, &hash)?,
        "Re-cull to verify this original before comparing details"
    );
    let image = photo::decode(&path)?;
    let axis = |size: u32, position: u32| {
        let extent = size.min(320);
        let centre = (u64::from(position) * u64::from(size) / u64::from(UNITS)) as u32;
        (centre.saturating_sub(extent / 2).min(size - extent), extent)
    };
    let (left, w) = axis(image.width(), x);
    let (top, h) = axis(image.height(), y);
    let patch = image::imageops::crop_imm(&image, left, top, w, h).to_image();
    drop(image);
    ensure!(digest(&path)? == hash, "Original changed during comparison");
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes).write_image(patch.as_raw(), w, h, ExtendedColorType::Rgb8)?;
    Ok(reply("image/png", bytes))
}

pub fn review(
    dir: &Path,
    server: &ServerArgs,
    editor: Option<PathBuf>,
    editor_copies: Option<PathBuf>,
) -> Result<Value> {
    let dir = root(dir)?;
    let mut conn = db(&dir, false, false)?;
    let editor = editor
        .as_deref()
        .map(|program| crate::handoff::Editor::new(&dir, program, editor_copies.as_deref()))
        .transpose()?;
    // A review process serves one project. Never put edits on the OS clipboard
    // or persist them across review sessions.
    // One mask worker per local Review process, even with several tabs.
    let mask_slot = std::sync::Arc::new(());
    let mut copied: Option<Value> = None;
    let mut cache: Option<(PathBuf, String, image::RgbImage)> = None;
    serve(server, |req, url, data| {
        let path = url
            .path()
            .trim_start_matches('/')
            .split('/')
            .collect::<Vec<_>>();
        match (req.method().as_str(), path.as_slice()) {
            ("GET", [""]) => {
                let page = include_str!("../../../../kehpt/ui/templates/review.html")
                    .replace("id=\"detail\" hidden", "id=\"detail\"")
                    .replace("id=\"keywords\" hidden", "id=\"keywords\"");
                html(if let Some(editor) = editor.as_ref() {
                    page.replace("id=\"editor\" hidden", "id=\"editor\"")
                        .replace("Open in editor", editor.label())
                } else {
                    page
                })
            }
            ("POST", ["api", "preset"]) => json(crate::preset::parse(
                data["xmp"]
                    .as_str()
                    .context("Choose a Camera Raw XMP file")?,
            )?),
            ("GET", ["api", "project"]) => json(cull::status(&conn, &dir)?),
            ("GET", ["api", "selections"]) => {
                let q = url
                    .query_pairs()
                    .collect::<std::collections::HashMap<_, _>>();
                let min = q
                    .get("min_stars")
                    .map(|s| s.parse::<i64>())
                    .transpose()?
                    .unwrap_or(0)
                    .clamp(0, 5);
                let mut list = vec![];
                let sets = crate::brackets::read(&conn)?;
                let variations = meta(&conn, "variation_groups:v1")?;
                let mut images = selections(&conn)?;
                attention::annotate(&mut images);
                for mut r in images {
                    if let Some(reason) = variations
                        .get(r["group_id"].to_string())
                        .and_then(Value::as_str)
                    {
                        r["variation"] = json!(reason);
                    }
                    if let Some(set) = sets.get(&int(&r["group_id"])) {
                        if let Some(delta) = set.get(&int(&r["id"])) {
                            r["bracket_ev"] = json!(delta);
                            r["bracket_size"] = json!(set.len());
                        }
                    }
                    let kept = int(&r["selected"]) != 0;
                    if int(&r["star"]) < min
                        || match q.get("filter").map(|f| f.as_ref()) {
                            Some("brackets") => r["bracket_ev"].is_null(),
                            Some("kept") => !kept,
                            Some("maybe") => !maybe(&r),
                            Some("rejected") => kept || maybe(&r),
                            Some("attention") => r["review_hint"].is_null(),
                            Some("uncertain") => number(&r["ai_confidence"]) >= 0.65,
                            _ => false,
                        }
                    {
                        continue;
                    }
                    r["maybe"] = json!(maybe(&r));
                    r["has_preview"] = json!(r["preview_path"].is_string());
                    for k in ["selected", "blink_flag", "human_override"] {
                        r[k] = json!(int(&r[k]) != 0)
                    }
                    for k in ["preview_path", "path"] {
                        r.as_object_mut().unwrap().remove(k);
                    }
                    list.push(r)
                }
                json(json!(list))
            }
            ("GET", ["api", "detail", i, x, y]) => {
                detail(&dir, &conn, i.parse()?, x.parse()?, y.parse()?)
            }
            ("GET", ["api", "preview", i]) => {
                let p: String = conn.query_row(
                    "SELECT preview_path FROM images WHERE id=?",
                    [i.parse::<i64>()?],
                    |r| r.get(0),
                )?;
                let p = within(&dir, Path::new(&p))?;
                ensure!(
                    p.starts_with(dir.join(".kehpt_previews"))
                        && photo::ext(&p) == "jpg"
                        && p.metadata()?.len() < 16_000_000,
                    "Invalid preview"
                );
                Ok(reply("image/jpeg", std::fs::read(p)?))
            }
            ("GET" | "POST", ["api", "keywords", i]) => {
                let id = i.parse()?;
                let path = edit::original(&dir, &conn, id)?;
                let hash = digest(&path)?;
                crate::recovery::check(&conn, id, &path, &hash)?;
                let key = edit::keyword_key(id);
                let tx = conn.transaction_with_behavior(Immediate)?;
                let prior = meta(&tx, &key)?;
                if !prior.is_null() && prior["sha256"] != hash {
                    return problem(409, "Photo changed since keywords were saved.");
                }
                if req.method().as_str() == "GET" {
                    let words = if prior.is_null() {
                        json!([])
                    } else {
                        prior["words"].clone()
                    };
                    return json(json!({"words":words,"revision":prior["revision"],"digest":hash}));
                }
                if data["digest"] != hash || prior["revision"] != data["revision"] {
                    return problem(409, "Photo or keywords changed. Reopen the keyword editor.");
                }
                let input = data["words"]
                    .as_array()
                    .context("Expected a keyword list")?;
                ensure!(input.len() <= 32, "Use up to 32 keywords");
                let mut words = Vec::new();
                let mut seen = std::collections::HashSet::new();
                for word in input {
                    let s = word.as_str().context("Expected text")?.trim();
                    ensure!(
                        (1..=64).contains(&s.chars().count())
                            && !s.contains(',')
                            && !s.chars().any(char::is_control),
                        "Use keywords of 1–64 characters without commas or line breaks"
                    );
                    if seen.insert(s.to_lowercase()) {
                        words.push(s);
                    }
                }
                let revision = uuid::Uuid::new_v4().simple().to_string();
                set_meta(
                    &tx,
                    &key,
                    &json!({"words":words,"revision":revision,"sha256":hash}),
                )?;
                tx.commit()?;
                json(json!({"words":words,"revision":revision}))
            }
            ("POST", ["api", "export"]) => {
                json(transfer::export(&dir, &conn, false, false, None, true)?)
            }
            ("POST", ["api", "rate"]) => json(rate(&mut conn, None, &data, false)?),
            ("POST", ["api", op @ ("override" | "rate"), i]) => {
                json(rate(&mut conn, Some(i.parse()?), &data, *op == "override")?)
            }
            ("POST", ["api", "open", i]) => {
                let Some(program) = editor.as_ref().filter(|_| data.is_object()) else {
                    return problem(403, "Configure an editor and send a JSON request");
                };
                program.open(&dir, &conn, i.parse()?)?;
                json(json!({"success":true}))
            }
            ("GET", ["edit", i])
            | (
                "POST",
                ["edit", i, "select-subject" | "refine-matte" | "preview" | "download" | "save"
                | "auto-exposure" | "copy" | "paste" | "paste-all" | "snapshot" | "recall"
                | "remove-snapshot"],
            ) => {
                let id = i.parse()?;
                let p = edit::original(&dir, &conn, id)?;
                let key = edit::key(id);
                let (n, t) = stamp(&p)?;
                let token = format!("{n}-{t}");
                let hash = digest(&p)?;
                if let Err(error) = crate::recovery::check(&conn, id, &p, &hash) {
                    return problem(409, &error.to_string());
                }
                let shelf = edit::snapshots::Shelf::new(id, &hash);
                if path.len() == 2 {
                    let old = meta(&conn, &key)?;
                    let changed = !old.is_null() && old["sha256"] != hash;
                    let settings = if changed || old.is_null() {
                        edit::defaults()
                    } else {
                        edit::validate(&old["settings"])?
                    };
                    let mut controls = json!({});
                    for (k, name, low, default) in edit::CONTROLS {
                        controls[k] = json!([name, low, default])
                    }
                    for (key, name, default) in kehpt_render::noise::CONTROLS {
                        controls[key] = json!([name, 0, default]);
                    }
                    controls["sharpen"] = json!(["Amount", 0, 0, 150]);
                    controls["sharpen_radius"] = json!(["Radius (px)", 0.5, 1, 3, 0.1]);
                    controls["sharpen_detail"] = json!(["Detail", 0, 25]);
                    controls["sharpen_masking"] = json!(["Masking", 0, 0]);
                    controls["texture"] = json!(["Texture", -100, 0]);
                    controls["clarity"] = json!(["Clarity", -100, 0]);
                    controls["dehaze"] = json!(["Dehaze", -100, 0]);
                    controls["whites"] = json!(["Whites", -100, 0]);
                    controls["blacks"] = json!(["Blacks", -100, 0]);
                    controls["curve_shadows"] = json!(["Curve shadows", -100, 0]);
                    controls["curve_highlights"] = json!(["Curve highlights", -100, 0]);
                    for ((key, label), default) in edit::SPLITS
                        .into_iter()
                        .zip([
                            "Shadow split (%)",
                            "Midtone split (%)",
                            "Highlight split (%)",
                        ])
                        .zip(kehpt_render::lightcraft::DEFAULT_SPLITS)
                    {
                        controls[key] = json!([label, 1, default, 99]);
                    }
                    let calibration = kehpt_render::calibration::CONTROLS.map(|(key, label, _)| {
                        controls[key] = json!([label, -100, 0]);
                        key
                    });
                    let mut grading = vec![];
                    for (field, label) in kehpt_render::grading::controls().zip([
                        "Shadow hue",
                        "Shadow saturation",
                        "Shadow luminance",
                        "Midtone hue",
                        "Midtone saturation",
                        "Midtone luminance",
                        "Highlight hue",
                        "Highlight saturation",
                        "Highlight luminance",
                        "Global hue",
                        "Global saturation",
                        "Global luminance",
                        "Balance",
                        "Blending",
                    ]) {
                        controls[field.key] = json!([label, field.min, field.default, field.max]);
                        grading.push(field.key);
                    }
                    let switches: std::collections::BTreeMap<_, _> = kehpt_render::panels::ALL
                        .iter()
                        .map(|p| (p.label, p.key))
                        .collect();
                    let groups = json!([
                        ["Tone curve", ["highlights", "shadows", "whites", "blacks"]],
                        [
                            "Curve regions",
                            [
                                "curve_highlights",
                                "lights",
                                "darks",
                                "curve_shadows",
                                "shadow_split",
                                "midtone_split",
                                "highlight_split"
                            ]
                        ],
                        ["Presence", ["texture", "clarity", "dehaze"]],
                        [
                            "Noise reduction",
                            kehpt_render::noise::CONTROLS.map(|(key, _, _)| key)
                        ],
                        ["Sharpening", kehpt_render::sharpen::KEYS],
                        ["Colour grading", grading],
                        ["Calibration", calibration],
                        [
                            "Vignette",
                            ["vignette", "midpoint", "feather", "roundness", "protect"]
                        ],
                        ["Film grain", ["grain", "grain_size", "roughness"]]
                    ]);
                    let spots = if changed {
                        vec![]
                    } else {
                        crate::retouch::read(&old)?
                    };
                    let background = if changed { None } else { backdrop::read(&old)? };
                    let gradients = if changed {
                        vec![]
                    } else {
                        gradient::read(&old)?
                    };
                    let state = json!({"snapshots":shelf.list(&conn)?,"gradients":gradients,"backdrop":background,"spots":spots,"stamp":token,"digest":hash,"revision":old["revision"],"changed":changed,"settings":settings,"defaults":edit::defaults()});
                    return html(edit::html(
                        "edit.html",
                        &include_str!("../../../../kehpt/ui/templates/edit.html")
                            .replace("groups.items()", "groups"),
                        json!({"session_tools":true,"switches":switches,"bands":edit::BANDS,"mix":edit::MIX,"state":state,"groups":groups,"controls":controls,"filename":file_name(&p)?,"image_id":id,"installed":true}),
                    )?);
                }
                if data["stamp"] != token || data["digest"] != hash {
                    return problem(409, "Original changed. Reload the editor.");
                }
                if path[2] == "recall" {
                    return json(shelf.load(&conn, &data["snapshot"])?);
                }
                let settings = edit::validate(&data["settings"])?;
                let spots = crate::retouch::read(&data)?;
                let background = backdrop::read(&data)?;
                let gradients = gradient::read(&data)?;
                if path[2] == "copy" {
                    copied = Some(settings);
                    return json(json!({"copied":id}));
                }
                if matches!(path[2], "paste" | "paste-all") {
                    let Some(mut next) = copied.clone() else {
                        return problem(
                            409,
                            "Copy edits from a frame in this review session first.",
                        );
                    };
                    if path[2] == "paste" {
                        next["exposure"] = settings["exposure"].clone();
                    }
                    return json(json!({"settings":next}));
                }
                if path[2] == "auto-exposure" {
                    let exposure = edit::auto_exposure(&photo::decode(&p)?);
                    if stamp(&p)? != (n, t) || digest(&p)? != hash {
                        return problem(409, "Original changed. Reload the editor.");
                    }
                    return json(json!({"exposure":exposure}));
                }
                if matches!(path[2], "save" | "snapshot" | "remove-snapshot") {
                    let tx = conn.transaction_with_behavior(Immediate)?;
                    if meta(&tx, &key)?["revision"] != data["revision"] {
                        return problem(409, "Edits changed in another window. Reload first.");
                    }
                    if edit::original(&dir, &tx, id)? != p
                        || stamp(&p)? != (n, t)
                        || digest(&p)? != hash
                    {
                        return problem(409, "Original changed. Reload the editor.");
                    }
                    let mut recipe = json!({"sha256":hash,"settings":edit::stored(settings),"spots":spots,"backdrop":background,"gradients":gradients});
                    if path[2] != "save" {
                        if path[2] == "snapshot" {
                            shelf.add(&tx, &data["snapshot"], recipe)?;
                        } else {
                            shelf.remove(&tx, &data["snapshot"])?;
                        }
                        let snapshots = shelf.list(&tx)?;
                        tx.commit()?;
                        return json(json!({"snapshots":snapshots}));
                    }
                    let revision = uuid::Uuid::new_v4().simple().to_string();
                    recipe["revision"] = json!(revision);
                    set_meta(&tx, &key, &recipe)?;
                    tx.commit()?;
                    return json(json!({"revision":revision}));
                }
                let masking = matches!(path[2], "select-subject" | "refine-matte");
                let refine = path[2] == "refine-matte";
                if masking {
                    ensure!(
                        refine || gradients.len() < 8,
                        "Remove a mask before adding another."
                    );
                    if std::sync::Arc::strong_count(&mask_slot) > 1 {
                        return problem(
                            429,
                            "Another mask is being processed. Try again when it finishes.",
                        );
                    }
                }
                let full = path[2] == "download";
                let mut im = if full {
                    photo::decode(&p)?
                } else {
                    if cache
                        .as_ref()
                        .is_none_or(|(path, h, _)| path != &p || h != &hash)
                    {
                        cache = Some((
                            p.clone(),
                            hash.clone(),
                            photo::resize(photo::decode(&p)?, 1600),
                        ))
                    }
                    cache.as_ref().unwrap().2.clone()
                };
                crate::retouch::apply(&mut im, &spots);
                let mask_only =
                    path[2] == "preview" && data["show_mask"] == true && background.is_some();
                backdrop::apply(&mut im, background, mask_only)?;
                if masking {
                    let layer = if refine {
                        let index = serde_json::from_value::<usize>(data["layer"].clone())?;
                        Some(
                            gradients
                                .get(index)
                                .context("Choose an existing mask")?
                                .clone(),
                        )
                    } else {
                        None
                    };
                    let fine_edges = !refine && data["fine_edges"] == true;
                    let slot = mask_slot.clone();
                    return Ok(self::background(move || {
                        let _slot = slot;
                        crate::matte::preflight(refine)?;
                        if fine_edges {
                            crate::matte::preflight(true)?;
                        }
                        let result = crate::matte::generate(&im, layer.as_ref(), fine_edges)?;
                        if stamp(&p)? != (n, t) || digest(&p)? != hash {
                            return problem(409, "Original changed. Reload the editor.");
                        }
                        json(json!({"matte":result}))
                    }));
                }
                let inspect = if path[2] == "preview" && !data["inspect_gradient"].is_null() {
                    Some(serde_json::from_value::<usize>(
                        data["inspect_gradient"].clone(),
                    )?)
                } else {
                    None
                };
                let scope = if path[2] == "preview" && !data["scope"].is_null() {
                    Some(serde_json::from_value::<edit::scopes::Options>(
                        data["scope"].clone(),
                    )?)
                } else {
                    None
                };
                let selection = if let Some(layer) = scope.as_ref().and_then(|s| s.layer) {
                    ensure!(
                        !mask_only && inspect.is_none(),
                        "Show the edited image to measure a mask"
                    );
                    let mut weights = im.clone();
                    gradient::apply(&mut weights, &gradients, Some(layer))?;
                    Some(weights)
                } else {
                    None
                };
                if !mask_only {
                    gradient::apply(&mut im, &gradients, inspect)?;
                }
                let curve = if mask_only || inspect.is_some() {
                    std::array::from_fn(|i| i as u8)
                } else {
                    edit::render(&mut im, &settings, None)?.1
                };
                if stamp(&p)? != (n, t) || (full && digest(&p)? != hash) {
                    return problem(409, "Original changed. Reload the editor.");
                }
                if let Some(scope) = scope {
                    let mut report = scope.render(&mut im, selection.as_ref())?;
                    report["preview"] = json!(base64::encode(photo::jpeg(&im, 87)?));
                    report["curve"] =
                        json!(curve.iter().map(|b| format!("{b:02x}")).collect::<String>());
                    return json(report);
                }
                let mut r = reply(
                    "image/jpeg",
                    if full {
                        photo::delivery_jpeg(&im)?
                    } else {
                        photo::jpeg(&im, 87)?
                    },
                );
                r.headers.push((
                    "X-Kehpt-Curve",
                    curve.iter().map(|b| format!("{b:02x}")).collect(),
                ));
                if full {
                    r.headers.push((
                        "Content-Disposition",
                        format!("attachment; filename=\"photo-{id:06}.jpg\""),
                    ))
                }
                Ok(r)
            }
            _ => bail!("Unknown route"),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rating_is_atomic_and_zero_never_rescues_a_reject() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut conn = db(tmp.path(), false, true)?;
        conn.execute_batch(
            "INSERT INTO images(id,path,filename,ext) VALUES(1,'a.jpg','a.jpg','.jpg');
      INSERT INTO scores(image_id,composite) VALUES(1,0.77);
      INSERT INTO selections(image_id,selected) VALUES(1,0);",
        )?;
        assert!(rate(&mut conn, None, &json!({"ids":[1,9],"star":4}), false).is_err());
        assert_eq!(selections(&conn)?[0]["selected"], 0);
        assert_eq!(
            rate(&mut conn, Some(1), &json!({"star":0}), false)?["changed"],
            false
        );
        rate(&mut conn, Some(1), &json!({"star":5}), false)?;
        let v = selections(&conn)?.remove(0);
        assert_eq!(v["star"], 5);
        assert_eq!(v["human_override"], 1);
        assert_eq!(rows(&conn, "SELECT * FROM corrections", [])?.len(), 1);
        rate(&mut conn, Some(1), &json!({"selected":false}), true)?;
        assert_eq!(selections(&conn)?[0]["star"], 0);
        Ok(())
    }
}

#[cfg(test)]
mod theme_tests {
    use super::*;

    #[test]
    fn proof_export_includes_the_offline_theme_and_escapes_the_title() {
        let page = edit::proof_page("<script>bad()</script>", &json!([]), "example", None).unwrap();
        assert!(page.contains("prefers-color-scheme"));
        assert!(!page.contains("<!-- Theme -->"));
        assert!(!page.contains("<script>bad()</script>"));
    }
}
