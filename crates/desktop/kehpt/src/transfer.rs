mod companions;
mod sidecars;
use crate::{photo::*, storage::*};
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, Local};
use companions::{greycard_owner, Role};
use rusqlite::Connection;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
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
// Never reconstruct an original from the sidecar name. Resolve the indexed
// companion, then check its relationship and digest before publishing anything.
fn paired_path(db: &Connection, dir: &Path, row: &Value, raw: &Path) -> Result<Option<PathBuf>> {
    let Some(id) = row["jpeg_id"].as_i64() else {
        return Ok(None);
    };
    let path: String = db
        .prepare_cached("SELECT path FROM images WHERE id=?")?
        .query_row([id], |r| r.get(0))?;
    let path = within(dir, Path::new(&path))?;
    ensure!(
        raw_photo(raw)
            && raw.is_file()
            && path.is_file()
            && matches!(ext(&path).as_str(), "jpg" | "jpeg")
            && raw.parent() == path.parent()
            && raw.file_stem() == path.file_stem(),
        "Missing or inconsistent RAW+JPEG pair for {}",
        raw.display()
    );
    Ok(Some(path))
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
    // Resolve unsafe or ambiguous destinations before writing any files.
    let out = out.map(destination).transpose()?;
    let mut plans = Vec::new();
    let selected = selections(conn)?;
    for v in &selected {
        let p = within(dir, Path::new(text(&v["path"])))?;
        if let Some(jpeg) = paired_path(conn, dir, v, &p)? {
            ensure!(
                crate::recovery::check(conn, int(&v["jpeg_id"]), &jpeg, &digest(&jpeg)?)?,
                "Missing paired JPEG checksum"
            );
        }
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
        if !p.is_file() || !seen.insert(utf(&p.with_extension("xmp"))?.to_lowercase()) {
            skipped += 1;
            continue;
        }
        let Some(plan) = sidecars::Sidecar::plan(&p, overwrite)? else {
            protected += 1;
            continue;
        };
        if plan.backup.is_some() {
            backed += 1;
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
            &env!("CARGO_PKG_VERSION").replace("-rc.", "rc"),
        );
        roxmltree::Document::parse(&packet)?;
        plans.push((p, plan, packet));
        written += 1;
    }
    if !dry {
        for (p, plan, packet) in plans {
            let photo = within(dir, &p)?;
            ensure!(
                photo.is_file(),
                "Missing original during export: {}",
                photo.display()
            );
            plan.publish(dir, &photo, packet.as_bytes())?;
            if let Some(to) = &out {
                let hash = format!("{:x}", Sha256::digest(packet.as_bytes()));
                let target = unique(&to.join(file_name(&plan.dest)?), &hash)?;
                copy_verified(&plan.dest, &target, &hash)?;
            }
        }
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
    /// Read one card-relative photo path per line, then freeze this import plan.
    #[arg(long, conflicts_with = "list_cards")]
    pub select: Option<PathBuf>,
    /// Require the plan ID returned by a previous selection or resume dry run.
    #[arg(long, conflicts_with = "list_cards")]
    pub expect_plan: Option<String>,
    /// Retry a saved selection using its original library, backup and filenames.
    #[arg(long,conflicts_with_all=["list_cards","select","no_xmp","greycard","skip_paired_jpegs","pair_raw_jpeg","folder_format","rename","cull"])]
    pub resume: Option<PathBuf>,
    #[arg(long)]
    pub no_xmp: bool,
    /// Preserve exact Greycard .gcd and .gcd.other files beside photos and in .greycard folders.
    #[arg(long)]
    pub greycard: bool,
    /// Leave a JPEG on the card when exactly one RAW shares its folder and stem. Applies to both destinations.
    #[arg(long, conflicts_with = "pair_raw_jpeg")]
    pub skip_paired_jpegs: bool,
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

pub fn transfer(entries: &mut Vec<Value>, src: &Path, to: &Path, hash: &str) -> Result<bool> {
    let size = src.metadata()?.len();
    let copied = copy_verified(src, to, hash)?;
    entries.push(json!({"source":src,"dest":to,"sha256":hash,"bytes":size,"copied":copied}));
    Ok(copied)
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
// Keep each edit attached to the same photo even
// when either destination name needs a collision suffix.
struct Companion {
    path: PathBuf,
    hash: String,
    role: Role,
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

struct Target {
    image: PathBuf,
    edits: Vec<PathBuf>,
}

struct PhotoCopy<'a> {
    source: &'a Path,
    hash: String,
    companions: Vec<Companion>,
    greycard: bool,
}

impl<'a> PhotoCopy<'a> {
    fn read(source: &'a Path, include_xmp: bool, greycard: bool) -> Result<Self> {
        let mut companions = vec![];
        for role in Role::all(greycard) {
            if !include_xmp && !matches!(role, Role::Greycard { .. }) {
                continue;
            }
            if let Some(path) = role.existing(source)? {
                companions.push(Companion {
                    hash: digest(&path)?,
                    path,
                    role,
                });
            }
        }
        Ok(Self {
            source,
            hash: digest(source)?,
            companions,
            greycard,
        })
    }

    // Import and pick delivery must settle on one collision suffix for
    // both members and their edits before publishing either photograph.
    fn targets(
        &self,
        desired: &Path,
        jpeg: Option<&PhotoCopy<'_>>,
        reserved: &HashMap<String, String>,
        mut available: impl FnMut(&Path, Option<&Path>) -> Result<bool>,
    ) -> Result<Vec<Target>> {
        let mut first = vec![];
        let mut second = vec![];
        let mut mate = None;
        let target = unique_if(desired, &self.hash, |path| {
            mate = jpeg.map(|j| path.with_extension(j.source.extension().unwrap()));
            if !available(path, mate.as_deref())? || !self.accepts(path, reserved, &mut first)? {
                return Ok(false);
            }
            let Some((jpeg, other)) = jpeg.zip(mate.as_ref()) else {
                return Ok(true);
            };
            ensure!(!other.is_symlink(), "Unsafe paired destination");
            if other.try_exists()? && (!other.is_file() || digest(other)? != jpeg.hash) {
                return Ok(false);
            }
            jpeg.accepts(other, reserved, &mut second)
        })?;
        let mut result = vec![Target {
            image: target,
            edits: first,
        }];
        if let Some(image) = mate {
            result.push(Target {
                image,
                edits: second,
            });
        }
        Ok(result)
    }

    fn accepts(
        &self,
        photo: &Path,
        reserved: &HashMap<String, String>,
        targets: &mut Vec<PathBuf>,
    ) -> Result<bool> {
        targets.clear();
        if reserved.contains_key(&utf(photo)?.to_lowercase()) {
            return Ok(false);
        }
        for role in Role::all(self.greycard) {
            let companion = self.companions.iter().find(|c| c.role == role);
            // A renamed RAW and JPEG can share a stem. Only share an XMP
            // when both sources expect the same edits (or both have none).
            let key = utf(&role.name(photo, None)?)?.to_lowercase();
            let expected = companion.map_or("", |c| c.hash.as_str());
            if reserved.get(&key).is_some_and(|hash| hash != expected) {
                return Ok(false);
            }
            let existing = role.existing(photo)?;
            match (companion, existing) {
                (Some(c), Some(path)) if digest(&path)? == c.hash => targets.push(path),
                (Some(c), None) => targets.push(role.name(photo, Some(&c.path))?),
                (None, None) => (),
                // Reuse an identical photo even when sidecars were opted out.
                (None, Some(_)) if photo.is_file() => (),
                _ => return Ok(false),
            }
        }
        Ok(true)
    }

    fn publish(
        &self,
        entries: &mut Vec<Value>,
        target: &Path,
        targets: Vec<PathBuf>,
        shared: bool,
    ) -> Result<()> {
        for (c, path) in self.companions.iter().zip(targets) {
            if !shared || c.role != Role::StemXmp {
                transfer(entries, &c.path, &path, &c.hash)?;
            }
        }
        transfer(entries, self.source, target, &self.hash)?;
        Ok(())
    }

    fn copy(
        &self,
        entries: &mut Vec<Value>,
        desired: &Path,
        jpeg: Option<&PhotoCopy<'_>>,
    ) -> Result<()> {
        let targets = self.targets(desired, jpeg, &HashMap::new(), |_, _| Ok(true))?;
        for (index, (photo, target)) in std::iter::once(self).chain(jpeg).zip(targets).enumerate() {
            photo.publish(entries, &target.image, target.edits, index > 0)?;
        }
        Ok(())
    }
}

mod verify;
pub use verify::{verify_import, VerifyImport};
mod ingest;
pub use ingest::ingest;
pub(crate) use ingest::{progress, stop_token, stopped, Anchor};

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
        .map(|v| -> Result<_> {
            let raw = within(&dir, Path::new(text(&v["path"])))?;
            let jpeg = paired_path(&db, &dir, v, &raw)?;
            Ok((raw, jpeg))
        })
        .collect::<Result<Vec<_>>>()?;
    let copies = frames
        .iter()
        .zip(&paths)
        .map(|(v, (path, jpeg))| -> Result<_> {
            let photo = PhotoCopy::read(path, !cmd.no_sidecars, false)?;
            crate::recovery::check(&db, int(&v["id"]), path, &photo.hash)?;
            let paired = if let Some(jpeg) = jpeg {
                let paired = PhotoCopy::read(jpeg, !cmd.no_sidecars, false)?;
                ensure!(
                    crate::recovery::check(&db, int(&v["jpeg_id"]), jpeg, &paired.hash)?,
                    "Missing paired JPEG checksum"
                );
                let shared = |p: &PhotoCopy<'_>| {
                    p.companions
                        .iter()
                        .find(|c| c.role == Role::StemXmp)
                        .map(|c| c.hash.clone())
                };
                ensure!(
                    shared(&photo) == shared(&paired),
                    "Shared XMP changed during copy planning"
                );
                Some(paired)
            } else {
                None
            };
            Ok((photo, paired))
        })
        .collect::<Result<Vec<_>>>()?;
    if cmd.dry_run {
        return Ok(json!({"photos":frames.len(),"dry_run":true}));
    }
    fs::create_dir_all(&dest)?;
    let mut entries = vec![];
    let (mut scene, mut prev) = (0, None);
    let result = (|| -> Result<()> {
        for (i, (v, (photo, jpeg))) in frames.iter().zip(&copies).enumerate() {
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
            photo.copy(
                &mut entries,
                &within(&dest, &folder.join(name))?,
                jpeg.as_ref(),
            )?;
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
