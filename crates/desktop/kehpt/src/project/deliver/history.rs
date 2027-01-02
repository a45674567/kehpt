//! One immutable receipt per completed native delivery. Filenames in a receipt
//! are labels only. A lookup reads only a JPEG explicitly supplied by the user.
mod reopen;
use super::*;
use serde::{Deserialize, Serialize};

const LIMIT: u64 = 64 << 20;

#[derive(clap::Args)]
pub(in crate::project) struct Options {
    folder: PathBuf,
    /// Inspect the numbered files and edit fingerprints of one delivery.
    #[arg(long, conflicts_with = "jpeg")]
    id: Option<String>,
    /// Return all exact byte matches, even if the JPEG was renamed.
    #[arg(long)]
    jpeg: Option<PathBuf>,
    /// Check whether one delivered filename can be reopened in Develop.
    #[arg(long, requires = "id")]
    file: Option<String>,
    /// Save a verified edit as a separate version.
    #[arg(long, requires_all = ["file", "expect"])]
    write: bool,
    /// Plan from checking this delivery and filename.
    #[arg(long, requires = "write")]
    expect: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Entry {
    file: String,
    sha256: String,
    path: String,
    source: String,
    source_bytes: Option<u64>,
    #[serde(default)]
    had_sidecar: bool,
    version: String,
    revision: Option<String>,
    name: String,
    edit: String,
    recipe: String,
    proof: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Receipt {
    format: String,
    time: String,
    output: String,
    kind: String,
    edge: Option<u32>,
    gallery: Option<String>,
    entries: Vec<Entry>,
}

fn folder(dir: &Path) -> Result<PathBuf> {
    within(dir, &dir.join(".kehpt/deliveries"))
}

pub(super) fn edit(record: &Value, proofed: bool) -> &'static str {
    if proofed {
        "proofed"
    } else if record["proof_recipe"] == record["recipe"] {
        "unchanged"
    } else {
        "current"
    }
}

pub(super) fn entry(row: &Value, record: &Value, name: &str, sha: &str, proofed: bool) -> Entry {
    let recipe = if proofed { "proof_recipe" } else { "recipe" };
    let revision = if proofed {
        &record["proof_revision"]
    } else {
        &row["revision"]
    };
    Entry {
        file: name.into(),
        sha256: sha.into(),
        path: text(&row["path"]).into(),
        source: text(&record["source"]).into(),
        source_bytes: row["stamp"][0].as_u64(),
        had_sidecar: row["source"].is_string() && row["from_classic"] != true,
        version: text(&row["id"]).into(),
        revision: revision.as_str().map(str::to_owned),
        name: text(&row["name"]).into(),
        edit: edit(record, proofed).into(),
        recipe: text(&record[recipe]).into(),
        proof: record["proof_file"].as_str().map(str::to_owned),
    }
}

fn save(
    dir: &Path,
    output: &Path,
    kind: &str,
    report: &Value,
    entries: Vec<Entry>,
) -> Result<String> {
    let receipt = Receipt {
        format: "kehpt.delivery/1".into(),
        time: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Nanos, true),
        output: file_name(output)?.into(),
        kind: kind.into(),
        edge: report["edge"].as_u64().map(|n| n as u32),
        gallery: report["gallery"].as_str().map(str::to_owned),
        entries,
    };
    let data = serde_json::to_vec(&receipt)?;
    ensure!(
        data.len() as u64 <= LIMIT,
        "Delivery history exceeds 64 MiB"
    );
    let id = hash(&data);
    let parent = folder(dir)?;
    fs::create_dir_all(&parent)?;
    let path = within(dir, &parent.join(format!("{id}.json")))?;
    atomic(&path, &data, false)?;
    Ok(id)
}

// The output has already been published. A full or read-only project drive
// must not make the photographer retry an otherwise successful delivery.
pub(super) fn record(
    dir: &Path,
    output: &Path,
    kind: &str,
    report: &mut Value,
    entries: Vec<Entry>,
) {
    match save(dir, output, kind, report, entries) {
        Ok(id) => report["history_id"] = json!(id),
        Err(e) => {
            report["history_warning"] = json!(format!("Could not save delivery history. {e}"))
        }
    }
}

pub(in crate::project) fn single(dir: &Path, output: &Path, mut row: Value) -> Result<Value> {
    let target = destination(output)?;
    let source = match row["source"].as_str() {
        Some(value) => value.to_owned(),
        None => digest(&original(dir, &row)?)?,
    };
    let recipe = settings(&row["settings"])?.fingerprint()?;
    let details = json!({"source":source,"recipe":recipe});
    let mut item = entry(&row, &details, file_name(&target)?, "", false);
    row["source"] = json!(source);
    let bytes = render_delivery(dir, &row, None, RenderSource::Project)?;
    item.sha256 = hash(&bytes);
    atomic(&target, &bytes, false)?;
    let mut report = json!({"output":output,"bytes":bytes.len()});
    record(dir, &target, "single", &mut report, vec![item]);
    Ok(report)
}

fn read(dir: &Path, id: &str) -> Result<Receipt> {
    ensure!(queue::valid(id), "Invalid delivery identifier");
    let path = within(dir, &folder(dir)?.join(format!("{id}.json")))?;
    ensure!(
        path.is_file() && path.metadata()?.len() <= LIMIT,
        "Invalid delivery record"
    );
    let mut data = Vec::new();
    fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_end(&mut data)?;
    ensure!(
        data.len() as u64 <= LIMIT && hash(&data) == id,
        "Delivery record changed"
    );
    let receipt: Receipt = serde_json::from_slice(&data)?;
    ensure!(
        receipt.format == "kehpt.delivery/1" && !receipt.entries.is_empty(),
        "Invalid delivery record"
    );
    Ok(receipt)
}

pub(in crate::project) fn run(opt: Options) -> Result<Value> {
    let dir = root(&opt.folder)?;
    if let Some(id) = opt.id {
        let receipt = read(&dir, &id)?;
        if let Some(file) = opt.file {
            return reopen::run(&dir, receipt, &id, &file, opt.expect.as_deref());
        }
        return Ok(json!({"id":id,"delivery":receipt}));
    }
    let wanted = if let Some(file) = &opt.jpeg {
        ensure!(
            file.is_file() && !file.is_symlink(),
            "Choose a regular JPEG file"
        );
        let before = stamp(file)?;
        let sha = digest(file)?;
        ensure!(before == stamp(file)?, "File changed during lookup");
        Some(sha)
    } else {
        None
    };
    let mut deliveries = Vec::new();
    let mut unreadable = 0;
    let path = folder(&dir)?;
    if path.try_exists()? {
        for item in fs::read_dir(path)? {
            let file = item?.file_name();
            let Some(id) = file.to_str().and_then(|s| s.strip_suffix(".json")) else {
                continue;
            };
            let Ok(mut receipt) = read(&dir, id) else {
                unreadable += 1;
                continue;
            };
            let count = receipt.entries.len();
            let mut summary = json!({
                "id":id,"time":receipt.time,"output":receipt.output,"kind":receipt.kind,
                "count":count,"edge":receipt.edge
            });
            if let Some(sha) = &wanted {
                receipt.entries.retain(|entry| entry.sha256 == *sha);
                if receipt.entries.is_empty() {
                    continue;
                }
                summary["entries"] = serde_json::to_value(receipt.entries)?;
            }
            deliveries.push(summary);
        }
    }
    deliveries.sort_by(|a, b| text(&b["time"]).cmp(text(&a["time"])));
    Ok(json!({"deliveries":deliveries,"unreadable":unreadable,"sha256":wanted}))
}
