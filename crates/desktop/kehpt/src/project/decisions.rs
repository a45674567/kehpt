//! One-way, reviewed transfer from the classic Kehpt cull database.
//! A database path alone never authorizes reading a photo or changing an edit.
use super::*;
use crate::recovery;
use rusqlite::Connection;
use std::collections::HashSet;

#[derive(clap::Args)]
pub(super) struct Options {
    folder: PathBuf,
    /// Read a JSON array of selected {id, plan} entries from stdin and verify them again.
    #[arg(long)]
    write: bool,
}

const QUERY: &str =
    "SELECT i.id,i.path,s.selected,s.star,s.colour_label,s.pick_flag,s.human_override
    FROM images i JOIN selections s ON i.id=s.image_id";

fn label(value: &Value) -> &str {
    let original = text(value);
    ["Red", "Yellow", "Green", "Blue", "Purple"]
        .into_iter()
        .find(|name| original.eq_ignore_ascii_case(name))
        .unwrap_or(original)
}

pub(super) fn classic(row: &Value) -> Result<Value> {
    let star = row["star"]
        .as_u64()
        .filter(|s| *s <= 5)
        .context("Invalid classic rating")?;
    let flag = match text(&row["pick_flag"]) {
        "pick" => 1,
        "reject" => -1,
        "" if row["selected"] == 1 => 1,
        "" => 0,
        _ => anyhow::bail!("Unknown classic flag"),
    };
    Ok(json!({"star":star,"flag":flag,"label":label(&row["colour_label"])}))
}

fn portable(v: &Value) -> Value {
    json!({"star":int(&v["star"]),"flag":int(&v["flag"]),"label":label(&v["label"])})
}

struct Proposal {
    summary: Value,
    previous: Option<Value>,
    version: Value,
    sidecar: PathBuf,
}

fn review(dir: &Path, db: &Connection, row: &Value) -> Result<Option<Proposal>> {
    let id = int(&row["id"]);
    let rel = Path::new(text(&row["path"]))
        .strip_prefix(dir)
        .context("Reconnect the classic project to this folder first")?;
    ensure!(
        !rel.components()
            .any(|c| c.as_os_str().to_string_lossy().starts_with('.')),
        "Hidden or unsafe path"
    );
    let path = within(dir, &dir.join(rel))?;
    ensure!(path.is_file() && photo::photo(&path), "Missing original");
    ensure!(
        meta(db, &edit::key(id))?.is_null(),
        "Keep using Classic Review for this photo's local adjustments"
    );
    let decision = classic(row)?;
    let before = stamp(&path)?;
    let source = digest(&path)?;
    ensure!(
        recovery::check(db, id, &path, &source)?,
        "No verified original in the classic project"
    );
    let side = within(dir, &sidecar(&path)?)?;
    let previous = side.try_exists()?.then(|| document(&side)).transpose()?;
    let key = hash(&serde_json::to_vec(&("classic/1", &source, &decision))?);
    let mut current = Value::Null;
    let mut version = initial();
    let mut count = 0;
    if let Some(doc) = &previous {
        ensure!(
            doc["source"] == source,
            "Edit file belongs to a different original"
        );
        let versions = doc["versions"].as_array().unwrap();
        if versions
            .iter()
            .any(|v| portable(v) == decision || v["classic_decision"] == key)
        {
            return Ok(None);
        }
        count = versions.len();
        current = portable(&versions[0]);
        version = versions[0].clone();
        ensure!(
            version["legacy"] != true,
            "Use Classic Review for this photo"
        );
        masks::load(dir, &mut gradient::portable(&version["settings"])?)?;
        let copy_id = format!("classic-{key}");
        ensure!(
            !versions.iter().any(|v| v["id"] == copy_id),
            "Classic copy already exists"
        );
        version["id"] = json!(copy_id);
        let mut name = "Classic decision".to_owned();
        let mut n = 2;
        while versions.iter().any(|v| v["name"] == name) {
            name = format!("Classic decision {n}");
            n += 1;
        }
        version["name"] = json!(name);
        // A later Lightroom refresh must follow only the imported version.
        for field in ["baseline", "imported"] {
            version.as_object_mut().unwrap().remove(field);
        }
    }
    for field in ["flag", "star", "label"] {
        version[field] = decision[field].clone();
    }
    version["classic_decision"] = json!(key);
    ensure!(stamp(&path)? == before, "Original changed during review");
    let plan = hash(&serde_json::to_vec(&(
        "decisions/1",
        dir,
        row,
        &source,
        &previous,
    ))?);
    let summary = json!({"id":id,"path":relative(rel)?,"source":source,"manual":row["human_override"]==1,
        "decision":decision,"current":current,"versions":count,"plan":plan});
    Ok(Some(Proposal {
        summary,
        previous,
        version,
        sidecar: side,
    }))
}

fn selected(dir: &Path, db: &Connection, choice: &Value) -> Result<Proposal> {
    let id = choice["id"].as_i64().context("Missing photo ID")?;
    let row = rows(db, &format!("{QUERY} WHERE i.id=?"), [id])?
        .pop()
        .context("Missing classic decision")?;
    let proposal = review(dir, db, &row)?.context("Decision already present. Review again.")?;
    ensure!(
        choice["plan"] == proposal.summary["plan"],
        "Photo or decision changed. Review again."
    );
    Ok(proposal)
}

fn apply(dir: &Path, db: &Connection) -> Result<Value> {
    let selection = input()?;
    let choices = selection
        .as_array()
        .filter(|a| !a.is_empty())
        .context("Select decisions to import")?;
    let stop = transfer::stop_token();
    let mut ids = HashSet::new();
    let mut paths = HashSet::new();
    // Reject a bad or stale batch before writing even the first file.
    for (i, choice) in choices.iter().enumerate() {
        if stop() {
            return Err(transfer::stopped("Stopped before importing decisions."));
        }
        let proposal = selected(dir, db, choice)?;
        ensure!(
            ids.insert(int(&choice["id"])) && paths.insert(proposal.sidecar),
            "Repeated photo"
        );
        transfer::progress("Checking selected decisions", i + 1, choices.len(), 0);
    }
    let mut copies = 0;
    for (i, choice) in choices.iter().enumerate() {
        if stop() {
            return Err(transfer::stopped(format!(
                "Stopped after {i} decisions. Reload the folder before continuing."
            )));
        }
        let p = selected(dir, db, choice)?;
        let mut doc = p.previous.clone().unwrap_or_else(|| {
            json!({
                "format":"kehpt.photo/1","source":p.summary["source"],"versions":[]
            })
        });
        doc["versions"].as_array_mut().unwrap().push(p.version);
        commit(dir, &p.sidecar, &doc, p.previous.as_ref())?;
        copies += usize::from(p.previous.is_some());
        transfer::progress("Saving portable decisions", i + 1, choices.len(), 0);
    }
    Ok(json!({"written":true,"saved":choices.len(),"copies":copies}))
}

pub(super) fn run(opts: Options) -> Result<Value> {
    let dir = root(&opts.folder)?;
    references::require_copy(&dir)?;
    let _guard = opts.write.then(|| lock(&dir)).transpose()?;
    let project = within(&dir, &dir.join(".kehpt/project.json"))?;
    if project.try_exists()? {
        ensure!(
            record::read(&project)?["complete"] != false,
            "Resume the migration first"
        );
    }
    let db = recovery::existing(&dir, false, true)?;
    if opts.write {
        return apply(&dir, &db);
    }
    let records = rows(
        &db,
        &format!("{QUERY} ORDER BY s.human_override DESC,i.path"),
        [],
    )?;
    let mut choices = Vec::new();
    let mut skipped = Vec::new();
    let mut matched = 0;
    let stop = transfer::stop_token();
    for (i, row) in records.iter().enumerate() {
        if stop() {
            return Err(transfer::stopped("Stopped before importing decisions."));
        }
        match review(&dir, &db, row) {
            Ok(Some(p)) => choices.push(p.summary),
            Ok(None) => matched += 1,
            Err(e) => skipped.push(json!({"path":row["path"],"reason":e.to_string()})),
        }
        transfer::progress("Comparing classic decisions", i + 1, records.len(), 0);
    }
    Ok(json!({"choices":choices,"skipped":skipped,"matched":matched,"written":false}))
}
