//! An explicit save is independent of portable edits and the Lightroom report.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const FILE: &str = ".kehpt/clock-alignment.json";
const FORMAT: &str = "kehpt.clock-alignment/1";
const LIMIT: u64 = 128 << 20;
const RANGE: i64 = 48 * 3600 * 1_000_000_000;

#[derive(clap::Args)]
pub(super) struct Options {
    folder: PathBuf,
    /// Revision returned when reading capture times, or "absent" for a new file.
    #[arg(long)]
    expect: String,
    /// Replace the reviewed alignment with the supplied corrections.
    #[arg(long, conflicts_with = "remove")]
    save: bool,
    /// Remove only the reviewed alignment.
    #[arg(long)]
    remove: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    path: String,
    version: String,
    time: String,
    offset_ns: i64,
    sha256: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    format: String,
    entries: Vec<Entry>,
}

fn valid_key(name: &str, id: &str) -> bool {
    !id.is_empty()
        && !name.is_empty()
        && !Path::new(name).is_absolute()
        && name
            .split('/')
            .all(|s| !s.is_empty() && !matches!(s, "." | "..") && !s.contains(['\\', ':', '\0']))
        && photo::photo(Path::new(name))
}
fn valid_time(t: &str) -> bool {
    capture::normalized(t).as_deref() == Some(t)
}

fn read(dir: &Path) -> Result<(String, Vec<Entry>)> {
    let file = within(dir, &dir.join(FILE))?;
    if !file.try_exists()? {
        return Ok(("absent".into(), Vec::new()));
    }
    ensure!(
        file.is_file() && file.metadata()?.len() <= LIMIT,
        "Invalid clock alignment file"
    );
    let mut bytes = Vec::new();
    fs::File::open(&file)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= LIMIT,
        "Clock alignment exceeds the size limit"
    );
    let record: Record =
        serde_json::from_slice(&bytes).context("Cannot read saved clock alignment")?;
    ensure!(
        record.format == FORMAT && !record.entries.is_empty(),
        "Unsupported clock alignment"
    );
    let mut keys = HashSet::new();
    for e in &record.entries {
        ensure!(
            valid_key(&e.path, &e.version)
                && keys.insert((&e.path, &e.version))
                && valid_time(&e.time)
                && e.offset_ns != 0
                && (-RANGE..=RANGE).contains(&e.offset_ns)
                && e.sha256.len() == 64
                && e.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid saved clock correction"
        );
    }
    Ok((hash(&bytes), record.entries))
}

pub(super) fn status(dir: &Path) -> Result<Value> {
    let (revision, entries) = read(dir)?;
    Ok(json!({"revision":revision,"count":entries.len()}))
}

type Request = (String, String, (u64, i64), Option<String>, i64);

pub(super) fn run(opt: Options) -> Result<Value> {
    let dir = root(&opt.folder)?;
    let anchor = transfer::Anchor::open(&dir)?;
    let (revision, old) = read(&dir)?;
    let conflict = "Saved alignment changed. Read capture times again before continuing.";
    ensure!(revision == opt.expect, "{conflict}");
    ensure!(opt.save || !old.is_empty(), "No saved clock alignment");
    let stop = transfer::stop_token();
    let check_stop = || -> Result<()> {
        if stop() {
            return Err(transfer::stopped(
                "Stopped checking clocks. The saved alignment is unchanged.",
            ));
        }
        Ok(())
    };
    check_stop()?;
    let requests: Vec<Request> = if opt.remove {
        vec![]
    } else {
        serde_json::from_reader(std::io::stdin().take(LIMIT))?
    };
    let saved = old
        .iter()
        .map(|e| ((e.path.as_str(), e.version.as_str()), e))
        .collect::<HashMap<_, _>>();
    let mut entries = Vec::new();
    let mut matches = Vec::new();
    let mut seen = HashSet::new();
    let sources = references::Map::load(&dir)?;
    let path_for = |name: &str| match &sources {
        Some(map) => map.by_name(name),
        None => within(&dir, &dir.join(name)),
    };
    let mut hashes = HashMap::new();
    let mut scan = Scan::new("Checking clock alignment", requests.len());
    let mut bytes = 0;
    for (i, (name, id, expected, time, offset)) in requests.iter().enumerate() {
        scan.update(i, bytes);
        check_stop()?;
        ensure!(seen.insert((name, id)), "Duplicate photo version");
        let prior = saved.get(&(name.as_str(), id.as_str()));
        if !opt.save && prior.is_none() {
            continue;
        }
        ensure!(valid_key(name, id), "Invalid photo or version");
        let time = time.as_deref().unwrap_or_default();
        if opt.save {
            ensure!(
                valid_time(time) && *offset != 0 && (-RANGE..=RANGE).contains(offset),
                "Invalid clock correction"
            );
        } else if prior.is_some_and(|e| e.time != time) {
            continue;
        }
        let p = path_for(name)?;
        if !p.is_file() || stamp(&p)? != *expected {
            ensure!(
                !opt.save,
                "An original changed. Reopen the project before saving."
            );
            continue;
        }
        let digest = match hashes.entry((name, expected)) {
            std::collections::hash_map::Entry::Occupied(v) => v.into_mut(),
            std::collections::hash_map::Entry::Vacant(v) => {
                let digest = digest_with_progress(fs::File::open(&p)?, |n| {
                    check_stop()?;
                    bytes += n as u64;
                    scan.update(i, bytes);
                    Ok(())
                })?;
                ensure!(
                    stamp(&p)? == *expected,
                    "An original changed while checking clocks"
                );
                v.insert(digest)
            }
        };
        if opt.save {
            entries.push(Entry {
                path: name.clone(),
                version: id.clone(),
                time: time.into(),
                offset_ns: *offset,
                sha256: digest.clone(),
            });
        } else if let Some(e) = prior.filter(|e| e.sha256 == *digest) {
            matches.push((i, e.offset_ns));
        }
    }
    scan.update(scan.total, bytes);
    check_stop()?;
    ensure!(anchor.current(), "Project disconnected or moved");
    let output = if opt.save {
        ensure!(!entries.is_empty(), "No corrections to save");
        let record = Record {
            format: FORMAT.into(),
            entries,
        };
        let data = serde_json::to_vec(&record)?;
        ensure!(
            data.len() as u64 <= LIMIT,
            "Clock alignment exceeds the size limit"
        );
        Some(data)
    } else {
        None
    };
    let writing = opt.save || opt.remove;
    let _lock = writing.then(|| lock(&dir)).transpose()?;
    let file = within(&dir, &dir.join(FILE))?;
    let parent = transfer::Anchor::open(file.parent().context("Missing project metadata folder")?)?;
    // A long batch can outlive a card remount or changes to an earlier file.
    for (name, expected) in hashes.keys() {
        check_stop()?;
        ensure!(
            stamp(&path_for(name)?)? == **expected,
            "An original changed while checking clocks"
        );
    }
    ensure!(read(&dir)?.0 == revision, "{conflict}");
    check_stop()?;
    ensure!(anchor.current(), "Project disconnected or moved");
    ensure!(parent.current(), "Project metadata folder changed");
    if !writing {
        return Ok(json!({"matches":matches,"total":saved.len(),"originals":hashes.len()}));
    }
    let revision = if let Some(data) = output {
        atomic(&file, &data, !old.is_empty())?;
        hash(&data)
    } else {
        fs::remove_file(file)?;
        "absent".into()
    };
    Ok(json!({"revision":revision,"count":requests.len(),"originals":hashes.len()}))
}
