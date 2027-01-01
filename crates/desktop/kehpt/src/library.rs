//! Offline catalog. Asset IDs remain stable across scans, even after disconnects.
pub(crate) mod drive;
mod evaluation;
mod saved;
mod scan;
use crate::{models, photo::*, storage::*, transfer};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, params_from_iter, Connection, TransactionBehavior::Immediate};
pub(crate) use saved::{bind_reference, bins, forget, load_search, reference_key, save};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(clap::Args)]
pub struct Library {
    #[arg(long, env = "KEHPT_CATALOG")]
    store: Option<PathBuf>,
    #[command(subcommand)]
    action: Action,
}
#[derive(clap::Subcommand)]
enum Action {
    /// Return file counts and cached photos without creating a catalogue.
    #[command(hide = true)]
    Overview,
    Scan {
        folder: PathBuf,
        #[arg(long)]
        name: String,
        #[arg(long,default_value="metadata",value_parser=["metadata","light","deep"])]
        depth: String,
        /// Store photo and media locations for the offline map on this drive
        #[arg(long)]
        places: bool,
        #[arg(long)]
        semantic: bool,
    },
    /// Verify and reconnect a deep-indexed drive, including a replacement at the same path.
    Relink {
        name: String,
        folder: PathBuf,
        #[arg(long)]
        dry_run: bool,
        /// Require the same locations and verified files as a previous dry run.
        #[arg(long, conflicts_with = "dry_run")]
        expect: Option<String>,
    },
    /// Cache a representative frame for visual search on a deep-scanned drive
    IndexVideos {
        drive: String,
    },
    /// Verify installed search files without downloading or indexing anything
    ModelStatus,
    /// Suggest local keywords for one indexed file. No tags are written
    Suggest {
        asset: i64,
    },
    IndexPhotos {
        /// Convert existing full-precision entries without loading a model or original
        #[arg(long)]
        compact: bool,
        /// Process at most this many previews that still need indexing
        #[arg(long)]
        batch_size: Option<usize>,
        #[arg(long)]
        drive: Option<String>,
    },
    /// Detect faces in cached previews for local, photographer-confirmed groups
    Faces {
        #[arg(long)]
        drive: Option<String>,
        /// Remove the chosen drive's face regions and names
        #[arg(long, requires = "drive")]
        clear: bool,
    },
    Find(Find),
    /// Measure search ranking and speech errors against labelled examples
    Evaluate {
        reference: PathBuf,
        #[arg(long,default_value_t=10,value_parser=clap::value_parser!(i64).range(1..=100))]
        k: i64,
    },
    /// Remove a saved search without changing albums or media
    ForgetSearch {
        name: String,
    },
    Label {
        kind: String,
        name: String,
        #[arg(required = true)]
        ids: Vec<i64>,
        #[arg(long)]
        remove: bool,
    },
    /// Confirm the current bytes of one album member after reviewing its digest.
    Pin {
        album: String,
        asset: i64,
        #[arg(long)]
        digest: String,
    },
    /// Export the exact pinned members and remember public identities across rescans.
    ExportOml(crate::oml::album::Export),
    Gather {
        album: String,
        dest: PathBuf,
        #[arg(long)]
        dry_run: bool,
    },
    Transcribe {
        /// Process at most this many clips that still need transcription
        #[arg(long, conflicts_with = "force")]
        batch_size: Option<usize>,
        drive: String,
        ids: Vec<i64>,
        #[arg(long)]
        language: Option<String>,
        #[arg(long)]
        force: bool,
    },
    Transcript {
        asset: i64,
    },
    /// Browse one configured rclone remote in a read-only session
    Cloud {
        remote: String,
        #[command(flatten)]
        server: crate::web::ServerArgs,
    },
    Browse {
        #[arg(long, default_value_t = 7843)]
        port: u16,
        #[arg(long)]
        no_browser: bool,
        #[command(flatten)]
        grade: crate::lut::LutArgs,
    },
}
#[derive(clap::Args, Default)]
pub struct Find {
    #[arg(default_value = "")]
    pub query: String,
    /// Only show files with matching SHA-256 hashes in the last deep scans
    #[arg(long)]
    pub duplicates: bool,
    /// Restrict to photos with GPS (world) or an area code from the map
    #[arg(long)]
    pub place: Option<String>,
    /// Show photos assigned to a specific person
    #[arg(long)]
    pub person: Option<String>,
    #[arg(long)]
    pub drive: Option<String>,
    #[arg(long)]
    pub album: Option<String>,
    #[arg(long)]
    pub folder: Option<String>,
    #[arg(long)]
    pub similar: Option<i64>,
    #[arg(skip)]
    pub reference_key: Option<String>,
    #[arg(long)]
    pub semantic: bool,
    /// Lower the rank of photos matching this description
    #[arg(long, requires = "semantic")]
    pub negative: Option<String>,
    #[arg(long)]
    pub save: Option<String>,
    #[arg(long = "bin")]
    pub saved: Option<String>,
    #[arg(long,default_value_t=100,value_parser=clap::value_parser!(i64).range(1..=10000))]
    pub limit: i64,
    #[arg(long,default_value_t=0,value_parser=clap::value_parser!(i64).range(0..))]
    pub offset: i64,
}
pub fn media(s: &str) -> bool {
    crate::video::supported(s) || matches!(s, "mp3" | "wav" | "ogg" | "m4a" | "flac")
}
pub fn label(
    db: &mut Connection,
    kind: &str,
    name: &str,
    ids: &[i64],
    remove: bool,
) -> Result<Value> {
    ensure!(
        matches!(kind, "tag" | "album") && !name.trim().is_empty() && !ids.is_empty(),
        "Provide kind, name and file IDs"
    );
    let tx = db.transaction_with_behavior(Immediate)?;
    for id in ids {
        ensure!(
            tx.prepare("SELECT 1 FROM assets WHERE id=?")?
                .exists([id])?,
            "Unknown file ID"
        );
        let changed = tx.execute(
            if remove {
                "DELETE FROM labels WHERE asset=? AND kind=? AND name=?"
            } else {
                "INSERT OR IGNORE INTO labels VALUES(?,?,?)"
            },
            params![id, kind, name.trim()],
        )?;
        // Deep scans already have an identity. Only hash a light-scan
        // member when first added. Re-labelling never approves new bytes.
        if changed > 0 && !remove && kind == "album" {
            let row = album_asset(&tx, name.trim(), *id)?;
            if row["digest"].is_null() {
                if let Ok(path) = source(&row) {
                    let hash = digest(&path)?;
                    tx.execute(
                        "INSERT INTO album_pins VALUES(?,?,?,'selected')",
                        params![id, name.trim(), hash],
                    )?;
                }
            }
        }
    }
    tx.commit()?;
    Ok(json!({"files":ids.len()}))
}
pub fn find(db: &Connection, f: &Find) -> Result<Vec<Value>> {
    query(db, f, false)
}

pub fn map_points(db: &Connection, f: &Find) -> Result<Vec<Value>> {
    query(db, f, true)
}

fn query(db: &Connection, f: &Find, map: bool) -> Result<Vec<Value>> {
    let mut profile = (f.semantic && std::env::var("KEHPT_SEARCH_PROFILE").as_deref() == Ok("1"))
        .then(models::SearchProfile::default);
    query_profiled(db, f, map, profile.as_mut())
}
pub(crate) fn query_profiled(
    db: &Connection,
    f: &Find,
    map: bool,
    mut profile: Option<&mut models::SearchProfile>,
) -> Result<Vec<Value>> {
    let mut args = Vec::<Value>::new();
    let mut filters = vec!["1"];
    if let Some(album) = &f.album {
        // Start from the album's by_label index. A correlated EXISTS walks
        // both vector tables even when the album has only a few photos.
        filters.push("a.id IN (SELECT asset FROM labels WHERE kind='album' AND name=?)");
        args.push(json!(album));
    } else {
        filters.push("a.present=1")
    }
    if let Some(d) = &f.drive {
        filters.push("d.name=?");
        args.push(json!(d));
    }
    if let Some(pre) = &f.folder {
        filters.push("substr(a.path,1,length(?))=?");
        args.extend([json!(pre), json!(pre)]);
    }
    if let Some(person) = &f.person {
        filters.push("EXISTS(SELECT 1 FROM face_regions f JOIN face_scans s ON s.asset=f.asset WHERE f.asset=a.id AND s.preview=a.preview AND f.person=?)");
        args.push(json!(person));
    }
    let area = f.place.as_deref().map(crate::places::prefix).transpose()?;
    if let Some(area) = area {
        filters.push("a.present=1 AND p.place GLOB ?");
        args.push(json!(format!("{area}*")));
    }
    let q = f.query.trim();
    ensure!(
        q.chars().count() <= 500 && q.split_whitespace().count() <= 30,
        "Query too long"
    );
    let mut rank = "NULL";
    let mut sort = "";
    let mut joined = String::new();
    ensure!(
        f.semantic || f.negative.is_none(),
        "Select photo content to use negative descriptions"
    );
    if f.semantic {
        models::rank(
            db,
            q,
            f.similar,
            f.negative.as_deref().unwrap_or_default(),
            profile.as_deref_mut(),
        )?;
        joined = format!(
            "JOIN {} v ON v.asset=a.id AND v.preview=a.preview",
            models::index_source(db)?
        );
        filters.push("v.version=? AND a.present=1");
        args.push(json!(models::VERSION));
        rank = "photo_similarity(v.vector)";
        sort = "relevance DESC,";
    } else {
        for word in q.split_whitespace() {
            filters.push("(instr(lower(a.path||' '||d.name||' '||coalesce(a.camera,'')||' '||coalesce(m.transcript,'')||' '||coalesce(m.info,'')||' '||coalesce(p.details,'')||' '||coalesce(t.body,'')),?) OR EXISTS(SELECT 1 FROM labels WHERE asset=a.id AND instr(lower(name),?)))");
            args.extend([json!(word.to_lowercase()), json!(word.to_lowercase())]);
        }
        if let Some(id) = f.similar {
            let (h, c): (String, String) = db
                .query_row(
                    "SELECT phash,rgb FROM assets WHERE id=? AND present=1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .context("Reference requires a preview")?;
            let base = u64::from_str_radix(&h, 16)?;
            let color: [f64; 3] = serde_json::from_str(&c)?;
            db.create_scalar_function(
                "distance",
                2,
                rusqlite::functions::FunctionFlags::SQLITE_UTF8
                    | rusqlite::functions::FunctionFlags::SQLITE_DIRECTONLY,
                move |ctx| {
                    let hash = u64::from_str_radix(&ctx.get::<String>(0)?, 16).unwrap_or(0);
                    let rgb = serde_json::from_str::<[f64; 3]>(&ctx.get::<String>(1)?)
                        .unwrap_or_default();
                    Ok((base ^ hash).count_ones() as f64
                        + color
                            .iter()
                            .zip(rgb)
                            .map(|(a, b)| (a - b).abs())
                            .sum::<f64>()
                            / 24.)
                },
            )?;
            filters.push("a.phash IS NOT NULL");
            sort = "distance(a.phash,a.rgb),";
        }
    }
    if let Some(id) = f.similar {
        filters.push("a.id<>?");
        args.push(json!(id));
    }
    // Count across all drives before narrowing the results by folder, tag or search.
    let (duplicate_join, copies, grouping) = if f.duplicates {
        filters.push("a.present=1 AND a.depth='deep'");
        (
            "JOIN (SELECT digest, count(*) AS copies FROM assets
            WHERE present=1 AND depth='deep' AND length(digest)=64
            GROUP BY digest HAVING count(*)>1) dup ON dup.digest=a.digest",
            "dup.copies,",
            "a.digest,",
        )
    } else {
        ("", "", "")
    };
    let from = format!(
        "FROM assets a JOIN drives d ON a.drive=d.id
        LEFT JOIN media m ON m.asset=a.id LEFT JOIN speech t ON t.asset=a.id
        LEFT JOIN asset_details p ON p.asset=a.id AND p.preview IS a.preview
        {joined} {duplicate_join} WHERE {}",
        filters.join(" AND ")
    );
    let sql = if map {
        let length = area.context("Choose a map area")?.len() + 2;
        format!("SELECT substr(p.place,1,{length}) region, count(*) count,avg(p.latitude) lat,avg(p.longitude) lon {from} GROUP BY region ORDER BY region")
    } else {
        args.extend([json!(f.limit), json!(f.offset)]);
        format!("SELECT a.*,{copies}d.name source,d.root,coalesce(m.info,p.details) info,p.latitude,p.longitude,t.asset transcribed,{rank} relevance,
            (SELECT group_concat(name,', ') FROM labels WHERE kind='tag' AND asset=a.id) tags
            {from} ORDER BY {sort} {grouping} d.name,a.path LIMIT ? OFFSET ?")
    };
    let args = args.iter().map(|s| {
        if let Some(x) = s.as_str() {
            rusqlite::types::Value::Text(x.into())
        } else {
            rusqlite::types::Value::Integer(int(s))
        }
    });
    let start = profile.as_ref().map(|_| std::time::Instant::now());
    let mut statement = db.prepare(&sql)?;
    let result = statement_rows(&mut statement, params_from_iter(args));
    if let (Some(p), Some(start)) = (profile, start) {
        p.fullscan_steps = statement.get_status(rusqlite::StatementStatus::FullscanStep);
        eprintln!("{}", p.metrics(start.elapsed()));
    }
    result
}
pub fn source(row: &Value) -> Result<PathBuf> {
    let dir = Path::new(text(&row["root"]));
    ensure!(
        dir.is_absolute() && root(dir)? == dir && row["present"] == 1,
        "Drive unavailable. Reconnect {}",
        text(&row["source"])
    );
    let p = within(dir, &dir.join(text(&row["path"])))?;
    ensure!(
        p.is_file()
            && stamp(&p)?
                == (
                    row["size"].as_u64().context("Invalid size")?,
                    int(&row["mtime"])
                ),
        "Source changed. Rescan {}",
        p.display()
    );
    Ok(p)
}
fn album_asset(db: &Connection, album: &str, id: i64) -> Result<Value> {
    rows(db,"SELECT a.*,d.root,d.name source FROM assets a JOIN drives d ON a.drive=d.id JOIN labels l ON l.asset=a.id WHERE l.kind='album' AND l.name=? AND a.id=?",params![album,id])?.pop().context("Unknown album member")
}
fn pin(db: &mut Connection, album: &str, id: i64, expected: &str) -> Result<Value> {
    ensure!(
        (12..=64).contains(&expected.len()) && expected.bytes().all(|b| b.is_ascii_hexdigit()),
        "Supply at least 12 hex digits of the reviewed SHA-256"
    );
    let tx = db.transaction_with_behavior(Immediate)?;
    let row = album_asset(&tx, album, id)?;
    let hash = digest(&source(&row)?)?;
    ensure!(
        hash.starts_with(&expected.to_ascii_lowercase()),
        "File differs from the reviewed checksum"
    );
    ensure!(
        row["digest"].is_null() || row["digest"] == hash,
        "Rescan the drive before confirming this replacement"
    );
    tx.execute("INSERT INTO album_pins VALUES(?,?,?,'confirmed') ON CONFLICT(asset,album) DO UPDATE SET digest=excluded.digest,basis=excluded.basis",params![id,album,hash])?;
    tx.commit()?;
    Ok(json!({"asset":id,"album":album,"digest":hash}))
}
fn gather(db: &Connection, album: String, dest: &Path, dry: bool) -> Result<Value> {
    let dest = destination(dest)?;
    for r in rows(db, "SELECT root FROM drives", [])? {
        ensure!(
            !dest.starts_with(text(&r["root"])),
            "Gather outside indexed drives"
        );
    }
    let files=rows(db,"SELECT a.*,d.name source,d.root,p.digest pinned FROM assets a JOIN drives d ON d.id=a.drive JOIN labels l ON l.asset=a.id LEFT JOIN album_pins p ON p.asset=a.id AND p.album=l.name WHERE l.kind='album' AND l.name=? ORDER BY d.name,a.path",[album])?;
    ensure!(!files.is_empty(), "Empty or unknown album");
    let mut plan = vec![];
    let mut unresolved = vec![];
    for r in files {
        let pinned = text(&r["pinned"]);
        let path = source(&r);
        let hash = path.as_ref().ok().and_then(|p| digest(p).ok());
        let reason = match hash.as_deref() {
            None if !Path::new(text(&r["root"])).is_dir() => "drive_missing",
            None => "unavailable_or_changed",
            Some(_) if pinned.is_empty() => "unverified",
            Some(current) if current != pinned => "replaced",
            Some(_) => {
                let target = within(
                    &dest,
                    &dest
                        .join(format!("drive-{}", int(&r["drive"])))
                        .join(text(&r["path"])),
                )?;
                plan.push((path?, target, pinned.to_owned()));
                continue;
            }
        };
        unresolved.push(json!({"id":r["id"],"path":r["path"],"drive":r["source"],"reason":reason,"pinned":r["pinned"],"current":hash}));
    }
    ensure!(unresolved.is_empty(),"Album needs review before gathering. Rescan changed drives and confirm replacements with library pin. {}",json!({"dry_run":dry,"ready":plan.len(),"unresolved":unresolved}));
    if dry {
        return Ok(json!({"files":plan.len(),"ready":plan.len(),"unresolved":[],"dry_run":true}));
    }
    fs::create_dir_all(&dest)?;
    let mut entries = vec![];
    let copied = (|| -> Result<()> {
        for (p, target, hash) in plan {
            transfer::transfer(&mut entries, &p, &unique(&target, &hash)?, &hash)?;
        }
        Ok(())
    })();
    transfer::report(
        entries,
        &dest.join(format!(
            "kehpt-gather-{}.json",
            uuid::Uuid::new_v4().simple()
        )),
        copied.err().map(|e| e.to_string()),
    )
}
pub fn transcript(conn: &Connection, id: i64) -> Result<Value> {
    let mut v=rows(conn,"SELECT a.*,d.root,t.language,t.segments FROM assets a JOIN drives d ON d.id=a.drive JOIN speech t ON a.id=t.asset WHERE a.id=?",[id])?.pop().context("No transcript")?;
    v["segments"] = serde_json::from_str(text(&v["segments"]))?;
    Ok(v)
}
// Show the last scan even while a drive is disconnected. Never open an
// original or follow a path stored in the catalogue to build the filmstrip.
fn overview(dir: &Path) -> Result<Value> {
    if !database_path(dir, true)?.try_exists()? {
        return Ok(json!({"files":0, "drives":[], "frames":[], "albums":[]}));
    }
    let mut conn = crate::recovery::existing(dir, true, true)?;
    let db = conn.transaction()?;
    let mut drives = rows(
        &db,
        "SELECT d.name,d.root,d.depth,count(a.id) files FROM drives d
         LEFT JOIN assets a ON a.drive=d.id AND a.present=1
         GROUP BY d.id ORDER BY d.scanned DESC,d.name",
        [],
    )?;
    for drive in &mut drives {
        drive["deep"] = json!(drive["depth"] == "deep");
    }
    let files: i64 = drives.iter().map(|d| int(&d["files"])).sum();
    let cached = rows(
        &db,
        "SELECT path,preview FROM assets WHERE present=1 AND preview IS NOT NULL
         ORDER BY id DESC LIMIT 24",
        [],
    )?;
    let frames: Vec<_> = cached
        .iter()
        .filter_map(|a| {
            let path = models::preview(dir, text(&a["preview"])).ok()?;
            let filename = Path::new(text(&a["path"])).file_name()?.to_str()?;
            path.is_file()
                .then(|| json!({"filename":filename,"preview_path":path}))
        })
        .take(6)
        .collect();
    let albums = rows(
        &db,
        "SELECT name, count(*) AS files FROM labels WHERE kind='album' GROUP BY name ORDER BY name",
        [],
    )?;
    Ok(json!({"files":files, "drives":drives, "frames":frames, "albums":albums}))
}

pub fn run(args: Library) -> Result<Value> {
    if let Action::ModelStatus = &args.action {
        return Ok(models::status());
    }
    if let Action::Cloud { remote, server } = &args.action {
        return crate::cloud::run(remote, server);
    }
    let dir = destination(&args.store.unwrap_or(home()?.join("catalog")))?;
    if let Action::ExportOml(options) = &args.action {
        return crate::oml::album::run(&dir, options);
    }
    if let Action::Suggest { asset } = &args.action {
        let conn = crate::recovery::existing(&dir, true, true)?;
        return models::Keywords::default().suggest(models::reference(&conn, *asset)?);
    }
    if let Action::Overview = &args.action {
        return overview(&dir);
    }
    if let Action::Scan { folder, .. } = &args.action {
        transfer::separate(&root(folder)?, &dir)?;
    }
    if let Action::Evaluate { reference, k } = &args.action {
        let mut conn = crate::recovery::existing(&dir, true, true)?;
        let snapshot = conn.transaction()?;
        return evaluation::run(&snapshot, reference, *k);
    }
    let mut conn = if let Action::Relink { dry_run, .. } = &args.action {
        crate::recovery::existing(&dir, true, *dry_run)?
    } else {
        fs::create_dir_all(&dir)?;
        db(&dir, true, true)?
    };
    match args.action {
        Action::Overview
        | Action::ExportOml(_)
        | Action::Evaluate { .. }
        | Action::ModelStatus
        | Action::Suggest { .. } => unreachable!(),
        Action::Relink {
            name,
            folder,
            dry_run,
            expect,
        } => crate::recovery::drive(&mut conn, &dir, &name, &folder, dry_run, expect.as_deref()),
        Action::Scan {
            folder,
            name,
            depth,
            places,
            semantic,
        } => {
            ensure!(
                (!semantic && !places) || depth != "metadata",
                "Select --depth light or deep to index photo content"
            );
            let mut report = scan::run(
                &mut conn,
                &dir,
                &root(&folder)?,
                &name,
                &depth,
                places,
                &transfer::stop_token(),
            )?;
            if semantic {
                report["search"] = models::index(&dir, &mut conn, Some(&name), None, false)?;
            }
            Ok(report)
        }
        Action::Faces { drive, clear } => {
            crate::people::index(&dir, &mut conn, drive.as_deref(), clear)
        }
        Action::IndexVideos { drive } => crate::video::index(&dir, &mut conn, &drive),
        Action::IndexPhotos {
            drive,
            batch_size,
            compact,
        } => {
            ensure!(batch_size != Some(0), "Use a positive batch size");
            models::index(&dir, &mut conn, drive.as_deref(), batch_size, compact)
        }
        Action::ForgetSearch { name } => {
            forget(&conn, &name)?;
            Ok(json!({"removed":name}))
        }
        Action::Find(mut f) => {
            let snapshot = conn.transaction()?;
            if let Some(name) = f.saved.take() {
                load_search(&snapshot, &name, &mut f)?;
            } else if f.save.is_some() {
                bind_reference(&snapshot, &mut f)?;
            }
            let result = find(&snapshot, &f)?;
            snapshot.commit()?;
            if let Some(name) = &f.save {
                save(&conn, name, &f)?;
            }
            Ok(json!(result))
        }
        Action::Label {
            kind,
            name,
            ids,
            remove,
        } => label(&mut conn, &kind, &name, &ids, remove),
        Action::Pin {
            album,
            asset,
            digest,
        } => pin(&mut conn, &album, asset, &digest),
        Action::Gather {
            album,
            dest,
            dry_run,
        } => gather(&conn, album, &dest, dry_run),
        Action::Transcript { asset } => transcript(&conn, asset),
        Action::Transcribe {
            drive,
            ids,
            language,
            force,
            batch_size,
        } => {
            ensure!(batch_size != Some(0), "Use a positive batch size");
            let all = rows(
                &conn,
                "SELECT a.*,d.root,t.version,t.requested,m.info FROM assets a
                 JOIN drives d ON a.drive=d.id
                 LEFT JOIN media m ON m.asset=a.id
                 LEFT JOIN speech t ON t.asset=a.id
                 WHERE a.present=1 AND d.name=? ORDER BY a.id",
                [drive],
            )?;
            let eligible = all
                .iter()
                .filter(|r| {
                    media(&ext(Path::new(text(&r["path"]))))
                        && (ids.is_empty() || ids.contains(&int(&r["id"])))
                })
                .collect::<Vec<_>>();
            ensure!(
                !eligible.is_empty() && ids.iter().all(|i| eligible.iter().any(|r| r["id"] == *i)),
                "No matching media"
            );
            let mut done = 0;
            let mut cached = 0;
            let mut silent = 0;
            for (i, r) in eligible.iter().enumerate() {
                transfer::progress("Checking clips for speech", i, eligible.len(), 0);
                // A deep scan can establish that a clip has no audio track.
                // Missing probe data is inconclusive, so still try those clips.
                if ids.is_empty()
                    && serde_json::from_str::<Value>(text(&r["info"])).is_ok_and(|info| {
                        info.get("Video").is_some() && info.get("Audio").is_none()
                    })
                {
                    silent += 1;
                    continue;
                }
                if !force
                    && r["version"] == models::SPEECH
                    && r["requested"].as_str() == language.as_deref()
                {
                    cached += 1;
                    continue;
                }
                if batch_size == Some(done) {
                    continue;
                }
                let path = source(r)?;
                transfer::progress("Transcribing speech", i, eligible.len(), 0);
                let (lang, segments, body) = models::transcribe(&path, language.as_deref())
                    .with_context(|| format!("Transcribing {}", text(&r["path"])))?;
                source(r)?;
                ensure!(conn.execute("INSERT OR REPLACE INTO speech SELECT id,?,?,?,?,? FROM assets WHERE id=? AND size=? AND mtime=? AND present=1",params![models::SPEECH,language,lang,body,segments.to_string(),r["id"],r["size"],r["mtime"]])?==1,"Source changed during transcription");
                done += 1;
            }
            let mut result = json!({"transcribed":done,"cached":cached});
            if batch_size.is_some() {
                result["remaining"] = json!(eligible.len() - done - cached - silent);
            }
            if silent > 0 {
                result["no_audio"] = json!(silent);
            }
            Ok(result)
        }
        Action::Cloud { .. } => unreachable!(),
        Action::Browse {
            port,
            no_browser,
            grade,
        } => crate::browse::run(&dir, &mut conn, port, no_browser, grade.load()?),
    }
}

#[cfg(test)]
mod overview_tests {
    use super::*;

    #[test]
    fn empty_catalogue_stays_absent_and_offline_counts_use_last_scan() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        assert_eq!(overview(dir).unwrap()["files"], 0);
        assert_eq!(dir.read_dir().unwrap().count(), 0);
        let conn = db(dir, true, true).unwrap();
        conn.execute_batch(
            "INSERT INTO drives(name,root,depth) VALUES('Travel','/offline','deep'),('New','/empty','metadata');
             INSERT INTO assets(drive,path,present,preview) VALUES
             (1,'day/one.jpg',1,'cached.jpg'), (1,'lost.jpg',0,'lost.jpg'), (1,'two.jpg',1,'../outside.jpg');"
        ).unwrap();
        fs::create_dir(dir.join("previews")).unwrap();
        fs::write(dir.join("previews/cached.jpg"), b"jpeg").unwrap();
        fs::write(dir.join("outside.jpg"), b"wrong").unwrap();
        let result = overview(dir).unwrap();
        assert_eq!(result["files"], 2);
        assert_eq!(result["drives"][0]["name"], "New");
        assert_eq!(result["drives"][0]["files"], 0);
        assert_eq!(result["drives"][1]["files"], 2);
        assert_eq!(result["frames"].as_array().unwrap().len(), 1);
        assert_eq!(result["frames"][0]["filename"], "one.jpg");
    }
}
