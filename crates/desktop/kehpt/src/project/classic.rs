//! Lightroom Classic is only consulted during an explicit migration or refresh.
//! Query a private snapshot, including any committed WAL pages. Never run SQL
//! supplied by a catalog, load extensions or write SQLite files beside it.
use super::*;
use rusqlite::Connection;
use std::collections::{BTreeMap, HashMap, HashSet};
pub struct Photo {
    pub root_id: i64,
    pub path: PathBuf,
    pub target: PathBuf,
    pub versions: Vec<Value>,
    develop_keys: Vec<Option<i64>>,
}
pub struct Catalog {
    pub photos: Vec<Photo>,
    pub adjustments: HashMap<i64, Value>,
    pub groups: Vec<Value>,
    pub roots: BTreeMap<i64, PathBuf>,
    pub snapshot: tempfile::TempDir,
    pub signature: String,
}
impl Photo {
    // Wait until the drive is online and the original is being verified.
    // Read metadata inside the same stamp checks as the source digest.
    pub fn develop(&mut self, adjustments: &HashMap<i64, Value>) {
        let header = crop::adobe::Source::new(&self.path);
        for (v, key) in self.versions.iter_mut().zip(self.develop_keys.drain(..)) {
            let frame = header.frame(&v["orientation"]);
            match key {
                Some(k) => match adjustments.get(&k).and_then(Value::as_str) {
                    Some(data) => presets::apply(v, data, Some(frame)),
                    None => v["status"] = json!("Untranslated"),
                },
                None if !v["orientation"].is_null() => presets::apply(v, "", Some(frame)),
                None => (),
            }
        }
    }
}
pub(super) fn files<T>(
    path: &Path,
    mut fingerprint: impl FnMut(&Path) -> Result<T>,
) -> Result<Vec<(PathBuf, &'static str, T)>> {
    let suffix = |s: &str| {
        let mut p = path.as_os_str().to_owned();
        p.push(s);
        PathBuf::from(p)
    };
    for s in [".lock", "-journal"] {
        let marker = suffix(s);
        ensure!(
            !marker.is_symlink() && !marker.try_exists()?,
            "Close Lightroom and finish catalog recovery before copying"
        );
    }
    let mut files = vec![];
    for s in ["", "-wal"] {
        let p = suffix(s);
        ensure!(!p.is_symlink(), "Choose the original catalog and WAL");
        if s.is_empty() || p.try_exists()? {
            ensure!(p.is_file(), "Invalid catalog or WAL");
            let h = fingerprint(&p)?;
            files.push((p, s, h));
        }
    }
    Ok(files)
}
pub fn signature(path: &Path) -> Result<String> {
    Ok(combined(&files(path, digest)?))
}

pub(super) fn combined(inputs: &[(PathBuf, &str, String)]) -> String {
    hash(
        inputs
            .iter()
            .map(|f| f.2.as_str())
            .collect::<String>()
            .as_bytes(),
    )
}
fn read(db: &Connection, name: &str, columns: &str, required: bool) -> Result<Vec<Value>> {
    let cols = rows(db, "SELECT name FROM pragma_table_info(?)", [name])?;
    let available: HashSet<_> = cols
        .iter()
        .map(|c| text(&c["name"]).to_ascii_lowercase())
        .collect();
    ensure!(
        !required || !available.is_empty(),
        "Unsupported Lightroom catalog. Missing {name}"
    );
    if available.is_empty() {
        return Ok(vec![]);
    }
    ensure!(db.query_row("SELECT type='table' AND instr(upper(sql),'VIRTUAL TABLE')=0 FROM sqlite_master WHERE name=? COLLATE NOCASE",[name],|r|r.get::<_,bool>(0))?,"Expected an ordinary table");
    // Names are all constants supplied below, never string values from the DB.
    let select = columns
        .split_whitespace()
        .map(|key| {
            if available.contains(&key.to_lowercase()) {
                format!("\"{key}\" AS \"{key}\"")
            } else {
                format!("NULL AS \"{key}\"")
            }
        })
        .collect::<Vec<_>>()
        .join(",");
    rows(db, &format!("SELECT {select} FROM \"{name}\""), [])
}
fn hierarchy(list: &[Value]) -> HashMap<i64, String> {
    let nodes: HashMap<_, _> = list.iter().map(|r| (int(&r["id_local"]), r)).collect();
    nodes
        .keys()
        .map(|&id| {
            let mut cur = id;
            let mut parents = vec![];
            let mut seen = HashSet::new();
            while let Some(r) = nodes.get(&cur) {
                if !seen.insert(cur) || seen.len() > 100 {
                    break;
                }
                let name = text(&r["name"]);
                if !name.is_empty() {
                    parents.push(name)
                }
                let Some(n) = r["parent"].as_i64() else { break };
                cur = n;
            }
            parents.reverse();
            (id, parents.join(" / "))
        })
        .collect()
}
fn links(
    db: &Connection,
    table: &str,
    key: &str,
    names: &HashMap<i64, String>,
) -> Result<HashMap<i64, Vec<String>>> {
    let mut map = HashMap::<i64, Vec<String>>::new();
    for r in read(db, table, &format!("image {key}"), false)? {
        if let Some(s) = names.get(&int(&r[key])) {
            map.entry(int(&r["image"])).or_default().push(s.clone())
        }
    }
    for names in map.values_mut() {
        names.sort();
        names.dedup()
    }
    Ok(map)
}
fn clean(path: &str) -> Result<PathBuf> {
    let p = path.replace('\\', "/");
    ensure!(
        !p.starts_with('/') && !p.contains(':') && !p.contains('\0'),
        "Unsafe relative catalog path"
    );
    let mut out = PathBuf::new();
    for part in p.split('/').filter(|s| !s.is_empty()) {
        ensure!(
            !part.starts_with('.') && part != "..",
            "Unsafe or hidden catalog path"
        );
        out.push(part);
    }
    Ok(out)
}
pub fn load(
    path: &Path,
    remap: &[String],
    check_stop: &impl Fn() -> Result<()>,
) -> Result<Catalog> {
    ensure!(
        photo::ext(path) == "lrcat",
        "Choose a Lightroom Classic .lrcat file"
    );
    check_stop()?;
    let snapshot = tempfile::tempdir()?;
    let originals = files(path, digest)?;
    let signature = combined(&originals);
    for (p, s, h) in originals {
        copy_verified(&p, &snapshot.path().join(format!("catalog.lrcat{s}")), &h)?;
    }
    ensure!(
        signature == self::signature(path)?,
        "Catalog changed while being read. Close Lightroom and retry."
    );
    let db = Connection::open_with_flags(
        snapshot.path().join("catalog.lrcat"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")?;
    check_stop()?;
    let mut roots = BTreeMap::new();
    for r in read(&db, "AgLibraryRootFolder", "id_local absolutePath", true)? {
        let p = PathBuf::from(text(&r["absolutePath"]).replace('\\', "/"));
        roots.insert(int(&r["id_local"]), p);
    }
    for pair in remap {
        let (id, folder) = pair.split_once('=').context("Expected ID=FOLDER")?;
        // Saved mappings may be offline. Keep their IDs visible in the
        // preview so the photographer can locate a reconnected drive.
        let folder = Path::new(folder);
        ensure!(folder.is_absolute(), "Expected an absolute drive mapping");
        *roots
            .get_mut(&id.parse::<i64>()?)
            .context("Unknown catalog root")? = if folder.try_exists()? {
            root(folder)?
        } else {
            folder.to_owned()
        };
    }
    let mut folders = HashMap::new();
    for r in read(
        &db,
        "AgLibraryFolder",
        "id_local rootFolder pathFromRoot",
        true,
    )? {
        folders.insert(
            int(&r["id_local"]),
            (
                int(&r["rootFolder"]),
                clean(r["pathFromRoot"].as_str().context("Missing folder path")?)?,
            ),
        );
    }
    let groups = read(
        &db,
        "AgLibraryCollection",
        "id_local name parent creationId",
        false,
    )?;
    let collections = links(
        &db,
        "AgLibraryCollectionImage",
        "collection",
        &hierarchy(&groups),
    )?;
    let words = read(&db, "AgLibraryKeyword", "id_local name parent", false)?;
    let keywords = links(&db, "AgLibraryKeywordImage", "tag", &hierarchy(&words))?;
    let mut stacks = HashMap::new();
    for s in read(
        &db,
        "AgLibraryFolderStackImage",
        "image stack position",
        false,
    )? {
        stacks.insert(int(&s["image"]), s);
    }
    let mut captions = HashMap::new();
    for v in read(&db, "AgLibraryIPTC", "image caption title", false)? {
        captions.insert(int(&v["image"]), v);
    }
    check_stop()?;
    let mut edits = HashMap::new();
    let mut ids = HashMap::new();
    for r in read(
        &db,
        "Adobe_imageDevelopSettings",
        "id_local image text",
        false,
    )? {
        if let Some(im) = r["image"].as_i64() {
            edits.insert(im, int(&r["id_local"]));
        }
        ids.insert(int(&r["id_local"]), r["text"].clone());
    }
    let mut byfile = HashMap::<i64, Vec<(Value, Option<i64>)>>::new();
    check_stop()?;
    let versions = read(&db,"Adobe_images","id_local id_global rootFile rating pick colorLabels copyName masterImage captureTime developSettingsID orientation",true)?;
    let mut progress = Scan::new("Reading photo versions", versions.len());
    for (index, r) in versions.into_iter().enumerate() {
        if index.is_multiple_of(256) {
            check_stop()?;
        }
        progress.update(index, 0);
        let id = r["id_local"].as_i64().context("Missing image ID")?;
        let mut v = initial();
        let stable = r["id_global"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| id.to_string());
        v["id"] = json!(format!("lr-{stable}"));
        v["name"] = json!(r["copyName"].as_str().filter(|s| !s.is_empty()).unwrap_or(
            if r["masterImage"].is_null() {
                "Original"
            } else {
                "Virtual copy"
            }
        ));
        v["star"] = json!(number(&r["rating"]).round().clamp(0., 5.) as i64);
        v["flag"] = json!(int(&r["pick"]).clamp(-1, 1));
        v["label"] = json!(text(&r["colorLabels"]));
        v["time"] = r["captureTime"].clone();
        v["orientation"] = r["orientation"].clone();
        v["keywords"] = json!(keywords.get(&id).cloned().unwrap_or_default());
        v["collections"] = json!(collections.get(&id).cloned().unwrap_or_default());
        if let Some(s) = stacks.get(&id) {
            v["stack"] = s["stack"].clone();
            v["position"] = s["position"].clone();
        }
        if let Some(c) = captions.get(&id) {
            v["title"] = c["title"].clone();
            v["caption"] = c["caption"].clone()
        }
        let key = r["developSettingsID"]
            .as_i64()
            .or_else(|| edits.get(&id).copied());
        let file = r["rootFile"].as_i64().context("Missing original file ID")?;
        byfile.entry(file).or_default().push((v, key));
    }
    progress.update(progress.total, 0);
    check_stop()?;
    let mut photos = vec![];
    let files = read(
        &db,
        "AgLibraryFile",
        "id_local folder baseName extension idx_filename",
        true,
    )?;
    let mut locating = Scan::new("Locating originals", files.len());
    for (index, r) in files.into_iter().enumerate() {
        check_stop()?;
        locating.update(index, 0);
        let Some(mut pending) = byfile.remove(&int(&r["id_local"])) else {
            continue;
        };
        let (id, folder) = folders
            .get(&int(&r["folder"]))
            .context("Missing root folder")?;
        let base = roots.get(id).context("Missing drive")?;
        let name = if !text(&r["baseName"]).is_empty() && !text(&r["extension"]).is_empty() {
            format!("{}.{}", text(&r["baseName"]), text(&r["extension"]))
        } else {
            text(&r["idx_filename"]).to_owned()
        };
        let leaf = clean(&name)?;
        ensure!(leaf.components().count() == 1, "Invalid catalog filename");
        let rel = folder.join(&leaf);
        let mut source = base.join(&rel);
        if base.is_absolute() {
            ensure!(
                !base.is_symlink(),
                "Locate the original drive instead of a symbolic link"
            );
            within(base, &source)?;
        }
        if !source.exists() {
            let alt = text(&r["idx_filename"]);
            if alt.eq_ignore_ascii_case(&name) && source.with_file_name(alt).is_file() {
                source = source.with_file_name(alt);
            }
        }
        let target = PathBuf::from(format!("Root-{id}"))
            .join(folder)
            .join(source.file_name().context("Invalid filename")?);
        pending.sort_by_key(|(v, _)| v["name"] != "Original");
        let (versions, develop_keys) = pending.into_iter().unzip();
        photos.push(Photo {
            root_id: *id,
            path: source,
            target,
            versions,
            develop_keys,
        });
    }
    locating.update(locating.total, 0);
    ensure!(byfile.is_empty(), "Catalog contains missing file records");
    photos.sort_by(|a, b| a.target.cmp(&b.target));
    Ok(Catalog {
        photos,
        adjustments: ids,
        groups,
        roots,
        snapshot,
        signature,
    })
}
