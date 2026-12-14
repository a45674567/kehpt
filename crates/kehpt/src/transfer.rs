use crate::{photo::*, storage::*};
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, Local};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

fn xmp(
    star: i64,
    label: &str,
    pick: i64,
    reason: &str,
    confidence: Option<f64>,
    version: &str,
) -> String {
    let reason = reason
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");
    let conf = confidence
        .map(|v| format!("\n   kehpt:AiConfidence=\"{v:.3}\""))
        .unwrap_or_default();
    format!(
        r###"<?xpacket begin="﻿" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Kehpt {version}">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
   xmlns:xmp="http://ns.adobe.com/xap/1.0/"
   xmlns:xmpDM="http://ns.adobe.com/xmp/1.0/DynamicMedia/"
   xmlns:dc="http://purl.org/dc/elements/1.1/"
   xmlns:kehpt="http://kehpt.app/xmp/1.0/"
   xmp:Rating="{star}"
   xmp:Label="{label}"
   xmpDM:pick="{pick}"{conf}>
   <dc:description>
    <rdf:Alt>
     <rdf:li xml:lang="x-default">{reason}</rdf:li>
    </rdf:Alt>
   </dc:description>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"###
    )
}
fn owned(s: &str) -> Option<bool> {
    let tree = roxmltree::Document::parse(s).ok()?;
    let version = tree
        .root_element()
        .attributes()
        .find(|a| a.name() == "xmptk")?
        .value()
        .strip_prefix("Kehpt ")?;
    if !version
        .chars()
        .all(|c| c.is_ascii_digit() || ".abrc".contains(c))
    {
        return None;
    }
    let d = tree
        .descendants()
        .find(|n| n.tag_name().name() == "Description")?;
    let val = |k: &str| d.attributes().find(|a| a.name() == k).map(|a| a.value());
    let reason = tree
        .descendants()
        .find(|n| n.tag_name().name() == "li")?
        .text()
        .unwrap_or("");
    Some(
        s == xmp(
            val("Rating")?.parse().ok()?,
            val("Label")?,
            val("pick")?.parse().ok()?,
            reason,
            val("AiConfidence").and_then(|v| v.parse().ok()),
            version,
        ),
    )
}
fn sidecar(p: &Path) -> PathBuf {
    let lower = p.with_extension("xmp");
    if lower.exists() || lower.is_symlink() {
        return lower;
    }
    let upper = p.with_extension("XMP");
    if upper.exists() || upper.is_symlink() {
        return upper;
    }
    lower
}
pub fn export(
    dir: &Path,
    conn: &Connection,
    overwrite: bool,
    dry: bool,
    out: Option<&Path>,
    write_csv: bool,
) -> Result<Value> {
    let mut seen = HashSet::new();
    let (mut written, mut protected, mut backed, mut skipped) = (0, 0, 0, 0);
    let mut csv = csv::Writer::from_writer(Vec::new());
    csv.write_record([
        "filename",
        "selected",
        "star",
        "colour",
        "pick",
        "sharpness",
        "exposure",
        "blink",
        "faces",
        "composite",
        "confidence",
        "reason",
    ])?;
    // Check the entire set before writing the first sidecar.
    let selected = selections(conn)?;
    for v in &selected {
        let p = within(dir, Path::new(text(&v["path"])))?;
        if p.is_file() {
            crate::recovery::check(conn, int(&v["id"]), &p, &digest(&p)?)?;
        }
    }
    for v in selected {
        let action = if maybe(&v) {
            "MAYBE"
        } else if int(&v["selected"]) == 1 {
            "KEEP"
        } else {
            "REJECT"
        };
        let num = |key: &str| format!("{:.3}", number(&v[key]));
        csv.write_record([
            text(&v["filename"]),
            action,
            &int(&v["star"]).to_string(),
            text(&v["colour_label"]),
            text(&v["pick_flag"]),
            &num("sharpness"),
            &num("exposure"),
            if int(&v["blink_flag"]) > 0 {
                "YES"
            } else {
                "NO"
            },
            &v["face_count"].to_string(),
            &num("composite"),
            &num("ai_confidence"),
            text(&v["reason"]),
        ])?;
        let p = within(dir, Path::new(text(&v["path"])))?;
        let dest = within(dir, &sidecar(&p))?;
        if !p.is_file() || !seen.insert(utf(&dest)?.to_lowercase()) {
            skipped += 1;
            continue;
        }
        let existing = dest.try_exists()?;
        if existing {
            let meta = dest.metadata()?;
            ensure!(meta.is_file(), "Not a sidecar");
            let ours = meta.len() <= 65536
                && fs::read_to_string(&dest)
                    .ok()
                    .and_then(|s| owned(&s.replace("\r\n", "\n")))
                    == Some(true);
            if !ours {
                if !overwrite {
                    protected += 1;
                    continue;
                }
                if !dry {
                    let hash = digest(&dest)?;
                    let backup = dest.with_file_name(format!("{}.kehpt-bak", file_name(&dest)?));
                    let backup = unique(&backup, &hash)?;
                    copy_verified(&dest, &backup, &hash)?;
                }
                backed += 1;
            }
        }
        let label = match text(&v["colour_label"]) {
            "green" => "Green",
            "yellow" => "Yellow",
            "red" => "Red",
            "blue" => "Blue",
            "purple" => "Purple",
            _ => "",
        };
        let pick = match text(&v["pick_flag"]) {
            "pick" => 1,
            "reject" => -1,
            _ => 0,
        };
        let packet = xmp(
            int(&v["star"]).clamp(0, 5),
            label,
            pick,
            text(&v["reason"]),
            v["ai_confidence"].as_f64(),
            "0.5.0rc1",
        );
        roxmltree::Document::parse(&packet)?;
        if !dry {
            atomic(&dest, packet.as_bytes(), existing)?;
            if let Some(to) = out {
                let to = destination(to)?;
                let hash = digest(&dest)?;
                let target = unique(&to.join(file_name(&dest)?), &hash)?;
                copy_verified(&dest, &target, &hash)?;
            }
        }
        written += 1;
    }
    if !dry && write_csv {
        atomic(&dir.join("kehpt_selections.csv"), &csv.into_inner()?, true)?;
    }
    Ok(
        json!({"written":written,"protected":protected,"backed_up":backed,"failed":0,"skipped":skipped,"dry_run":dry}),
    )
}

#[derive(clap::Args)]
pub struct Import {
    #[arg(required_unless_present = "list_cards")]
    pub card: Option<PathBuf>,
    #[arg(required_unless_present = "list_cards")]
    pub library: Option<PathBuf>,
    #[arg(long,conflicts_with_all=["card","library"])]
    pub list_cards: bool,
    #[arg(long)]
    pub no_xmp: bool,
    #[arg(long)]
    pub backup: Option<PathBuf>,
    #[arg(long, default_value = "%Y-%m-%d")]
    pub folder_format: String,
    #[arg(long)]
    pub rename: Option<String>,
    #[arg(long)]
    pub cull: bool,
    #[arg(short = 'y', long)]
    pub yes: bool,
    #[command(flatten)]
    pub options: crate::cull::Options,
}
#[derive(clap::Args)]
pub struct Picks {
    pub directory: PathBuf,
    pub destination: PathBuf,
    #[arg(long)]
    pub tiers: bool,
    #[arg(long)]
    pub by_scene: bool,
    #[arg(long, default_value_t = 300.)]
    pub scene_gap: f64,
    #[arg(long)]
    pub maybes: bool,
    #[arg(long)]
    pub dry_run: bool,
    #[arg(long)]
    pub rename: Option<String>,
    #[arg(long,default_value_t=0,value_parser=clap::value_parser!(u8).range(..=5))]
    pub min_stars: u8,
    #[arg(long = "no-xmp", alias = "no-sidecars")]
    pub no_sidecars: bool,
}
fn renamed(
    p: &Path,
    fmt: Option<&str>,
    time: DateTime<Local>,
    data: &Value,
    seq: usize,
    tier: &str,
    scene: usize,
) -> Result<String> {
    let Some(fmt) = fmt else {
        return Ok(file_name(p)?.to_string());
    };
    let clean = |s: &str| s.replace(['<', '>', ':', '"', '/', '\\', '|', '?', '*'], "_");
    let mut name = fmt
        .replace("{seq}", &format!("{seq:04}"))
        .replace("{date}", &time.format("%Y%m%d").to_string())
        .replace("{time}", &time.format("%H%M%S").to_string())
        .replace("{camera}", &clean(text(&data["camera"])))
        .replace(
            "{name}",
            &clean(p.file_stem().and_then(|s| s.to_str()).unwrap_or_default()),
        );
    if !tier.is_empty() {
        name = name
            .replace("{scene}", &format!("{scene:03}"))
            .replace("{tier}", tier)
            .replace("{star}", &int(&data["star"]).to_string())
    }
    ensure!(
        !name.trim().is_empty()
            && !name.starts_with('.')
            && !name.contains(['{', '}', '/', '\\', ':'])
            && !name.chars().any(char::is_control),
        "Invalid rename template"
    );
    Ok(format!(
        "{name}.{}",
        p.extension().unwrap().to_string_lossy()
    ))
}
pub fn separate(src: &Path, dest: &Path) -> Result<()> {
    ensure!(
        !dest.starts_with(src) && !src.starts_with(dest),
        "Choose separate source and destination folders"
    );
    Ok(())
}

pub fn transfer(entries: &mut Vec<Value>, src: &Path, to: &Path, hash: &str) -> Result<()> {
    let copied = copy_verified(src, to, hash)?;
    entries.push(json!({"source":src,"dest":to,"sha256":hash,"copied":copied}));
    Ok(())
}
pub fn report(entries: Vec<Value>, manifest: &Path, fail: Option<String>) -> Result<Value> {
    let n = entries.iter().filter(|e| e["copied"] == true).count();
    let result = json!({"completed":fail.is_none(),"error":fail,"copied":n,"already_present":entries.len()-n,"entries":entries,"manifest":manifest});
    write_json(manifest, &result, false)?;
    if let Some(e) = fail {
        anyhow::bail!("{e}. See {}", manifest.display())
    }
    Ok(json!({"manifest":manifest,"copied":n,"already_present":entries.len()-n,"completed":true}))
}
fn date(p: &Path, data: &Value) -> Result<DateTime<Local>> {
    if let Some(v) = data["capture_ts"].as_f64() {
        if let Some(t) = DateTime::from_timestamp(v as i64, 0) {
            return Ok(t.with_timezone(&Local));
        }
    }
    Ok(p.metadata()?.modified()?.into())
}
fn cards() -> Vec<PathBuf> {
    #[cfg(windows)]
    let mut candidates = (b'D'..=b'Z')
        .map(|d| PathBuf::from(format!("{}:/", char::from(d))))
        .collect::<Vec<_>>();
    #[cfg(not(windows))]
    let mut candidates = {
        let user = std::env::var("USER").unwrap_or_default();
        [
            "/Volumes",
            "/media",
            "/mnt",
            &format!("/media/{user}"),
            &format!("/run/media/{user}"),
        ]
        .into_iter()
        .filter_map(|p| fs::read_dir(p).ok())
        .flatten()
        .flatten()
        .map(|p| p.path())
        .collect::<Vec<_>>()
    };
    candidates.retain(|p| {
        !p.is_symlink()
            && p.is_dir()
            && fs::read_dir(p).is_ok_and(|mut entries| {
                entries.any(|entry| {
                    entry.is_ok_and(|e| {
                        e.file_name().eq_ignore_ascii_case("DCIM")
                            && e.file_type().is_ok_and(|t| t.is_dir())
                    })
                })
            })
    });
    candidates.sort();
    candidates.dedup();
    candidates
}
// Keep stem-based and full-name XMP files attached to the same photo even
// when either destination name needs a collision suffix.
struct Companion {
    path: PathBuf,
    hash: String,
    full: bool,
}

fn xmp_name(photo: &Path, full: bool, extension: &str) -> Result<PathBuf> {
    Ok(if full {
        photo.with_file_name(format!("{}.{extension}", file_name(photo)?))
    } else {
        photo.with_extension(extension)
    })
}

fn existing_xmp(photo: &Path, full: bool) -> Result<Option<PathBuf>> {
    let mut found = None;
    for extension in ["xmp", "XMP"] {
        let path = xmp_name(photo, full, extension)?;
        ensure!(!path.is_symlink(), "Unsafe sidecar {}", path.display());
        if path.try_exists()? {
            ensure!(path.is_file(), "Not a sidecar file: {}", path.display());
            let path = absolute(&path)?;
            if let Some(other) = &found {
                ensure!(
                    other == &path,
                    "Ambiguous XMP files for {}",
                    photo.display()
                );
            }
            found = Some(path);
        }
    }
    Ok(found)
}

struct PhotoCopy<'a> {
    source: &'a Path,
    hash: String,
    companions: Vec<Companion>,
}

impl<'a> PhotoCopy<'a> {
    fn read(source: &'a Path, include_xmp: bool) -> Result<Self> {
        let mut companions = vec![];
        if include_xmp {
            for full in [false, true] {
                if let Some(path) = existing_xmp(source, full)? {
                    companions.push(Companion {
                        hash: digest(&path)?,
                        path,
                        full,
                    });
                }
            }
        }
        Ok(Self {
            source,
            hash: digest(source)?,
            companions,
        })
    }

    fn copy(&self, entries: &mut Vec<Value>, desired: &Path) -> Result<PathBuf> {
        let mut targets = vec![];
        let target = unique_if(desired, &self.hash, |photo| {
            targets.clear();
            for full in [false, true] {
                let companion = self.companions.iter().find(|c| c.full == full);
                let existing = existing_xmp(photo, full)?;
                match (companion, existing) {
                    (Some(c), Some(path)) if digest(&path)? == c.hash => targets.push(path),
                    (Some(c), None) => targets.push(xmp_name(
                        photo,
                        full,
                        c.path
                            .extension()
                            .and_then(|s| s.to_str())
                            .context("Missing sidecar extension")?,
                    )?),
                    (None, None) => (),
                    // Reuse an identical photo even when sidecars were opted out.
                    (None, Some(_)) if photo.is_file() => (),
                    _ => return Ok(false),
                }
            }
            Ok(true)
        })?;
        // Publish the photo last. A retry can reuse completed companions
        // without classifying an interrupted group as an imported photo.
        for (c, path) in self.companions.iter().zip(targets) {
            transfer(entries, &c.path, &path, &c.hash)?;
        }
        transfer(entries, self.source, &target, &self.hash)?;
        Ok(target)
    }
}

pub fn ingest(cmd: &Import) -> Result<Value> {
    if cmd.list_cards {
        return Ok(json!({"cards":cards()}));
    }
    let src = root(cmd.card.as_deref().context("Supply a source")?)?;
    let dest = destination(cmd.library.as_deref().context("Supply a destination")?)?;
    separate(&src, &dest)?;
    let backup = cmd.backup.as_deref().map(destination).transpose()?;
    if let Some(b) = &backup {
        separate(&src, b)?;
        separate(&dest, b)?;
    }
    ensure!(
        cmd.folder_format.contains('%')
            && !cmd.folder_format.contains('\\')
            && chrono::format::StrftimeItems::new(&cmd.folder_format)
                .all(|item| item != chrono::format::Item::Error),
        "Invalid folder format"
    );
    let files: Vec<_> = walk(&src)?.into_iter().filter(|p| photo(p)).collect();
    let mut indexed = HashMap::new();
    let mut counts = HashMap::new();
    if dest.is_dir() {
        for path in walk(&dest)?.into_iter().filter(|p| photo(p)) {
            *counts
                .entry(path.parent().unwrap().to_path_buf())
                .or_insert(0usize) += 1;
            indexed.insert(digest(&path)?, path);
        }
    }
    if cmd.options.dry_run {
        return Ok(
            json!({"files":files.len(),"duplicates":files.iter().map(|p|digest(p)).collect::<Result<Vec<_>>>()?.iter().filter(|h|indexed.contains_key(*h)).count(),"dry_run":true}),
        );
    }
    if !cmd.yes {
        eprint!("Copy {} photos to {}? [y/N] ", files.len(), dest.display());
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer)?;
        ensure!(
            matches!(answer.trim().to_lowercase().as_str(), "y" | "yes"),
            "Import cancelled"
        );
    }
    let log = within(
        &dest,
        &dest
            .join("kehpt_import_logs")
            .join(uuid::Uuid::new_v4().simple().to_string()),
    )?;
    fs::create_dir_all(&log)?;
    let mut entries = vec![];
    let mut folders = HashSet::new();
    let result = (|| -> Result<()> {
        for p in &files {
            let photo = PhotoCopy::read(p, !cmd.no_xmp)?;
            if let Some(old) = indexed.get(&photo.hash) {
                // A library duplicate may already have newer edits. Leave them alone.
                transfer(&mut entries, p, old, &photo.hash)?;
            } else {
                let data = exif(p);
                let time = date(p, &data)?;
                let folder = time.format(&cmd.folder_format).to_string();
                ensure!(
                    folder
                        .split('/')
                        .all(|s| !s.is_empty() && !s.starts_with('.') && !s.contains(':')),
                    "Unsafe folder format"
                );
                let folder = within(&dest, &dest.join(folder))?;
                let count = counts.entry(folder.clone()).or_default();
                *count += 1;
                let filename = renamed(p, cmd.rename.as_deref(), time, &data, *count, "", 0)?;
                let target = photo.copy(&mut entries, &folder.join(filename))?;
                folders.insert(folder);
                indexed.insert(photo.hash.clone(), target);
            }
            if let Some(b) = &backup {
                let desired = within(b, &b.join(p.strip_prefix(&src)?))?;
                photo.copy(&mut entries, &desired)?;
            }
        }
        Ok(())
    })();
    let mut outcome = report(
        entries,
        &log.join("summary.json"),
        result.err().map(|e| e.to_string()),
    )?;
    if cmd.cull {
        let mut results = vec![];
        for folder in folders {
            results.push(crate::cull::run(&folder, &cmd.options)?);
        }
        outcome["culled"] = json!(results);
    }
    Ok(outcome)
}
pub fn picks(cmd: &Picks) -> Result<Value> {
    let dir = root(&cmd.directory)?;
    let dest = destination(&cmd.destination)?;
    separate(&dir, &dest)?;
    let db = db(&dir, false, false)?;
    let mut frames = selections(&db)?;
    frames.retain(|r| {
        (int(&r["selected"]) != 0 && int(&r["star"]) >= cmd.min_stars as i64)
            || (cmd.maybes && maybe(r))
    });
    frames.sort_by(|a, b| number(&a["capture_ts"]).total_cmp(&number(&b["capture_ts"])));
    let paths = frames
        .iter()
        .map(|v| within(&dir, Path::new(text(&v["path"]))))
        .collect::<Result<Vec<_>>>()?;
    let copies = frames
        .iter()
        .zip(&paths)
        .map(|(v, path)| -> Result<_> {
            let photo = PhotoCopy::read(path, !cmd.no_sidecars)?;
            crate::recovery::check(&db, int(&v["id"]), path, &photo.hash)?;
            Ok(photo)
        })
        .collect::<Result<Vec<_>>>()?;
    if cmd.dry_run {
        return Ok(json!({"photos":frames.len(),"dry_run":true}));
    }
    fs::create_dir_all(&dest)?;
    let mut entries = vec![];
    let (mut scene, mut prev) = (0, None);
    let result = (|| -> Result<()> {
        for (i, (v, photo)) in frames.iter().zip(&copies).enumerate() {
            let path = photo.source;
            let time = date(path, v)?;
            if prev.is_none_or(|t: i64| time.timestamp() - t > cmd.scene_gap as i64) {
                scene += 1
            }
            prev = Some(time.timestamp());
            let tier = if maybe(v) {
                "Maybe"
            } else {
                match int(&v["star"]) {
                    4.. => "A",
                    3 => "B",
                    _ => "C",
                }
            };
            let mut folder = dest.clone();
            if maybe(v) {
                folder.push("Maybe")
            } else if cmd.tiers {
                folder.push(format!("Tier_{tier}"))
            }
            if cmd.by_scene {
                folder.push(format!("Scene_{scene:03}"))
            }
            let name = renamed(path, cmd.rename.as_deref(), time, v, i + 1, tier, scene)?;
            photo.copy(&mut entries, &within(&dest, &folder.join(name))?)?;
        }
        Ok(())
    })();
    let mut manifest = dest.join("kehpt_delivery.json");
    if manifest.exists() {
        manifest = dest.join(format!(
            "kehpt_delivery-{}.json",
            uuid::Uuid::new_v4().simple()
        ));
    }
    report(entries, &manifest, result.err().map(|e| e.to_string()))
}
