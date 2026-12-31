//! The catalogue remembers public identities locally. No catalogue or previous
//! package is needed to open a published list.
use super::*;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};

#[derive(clap::Args)]
pub(crate) struct Export {
    album: String,
    output: PathBuf,
    #[command(flatten)]
    approval: Approval,
}

struct Snapshot {
    project: Option<String>,
    head: Option<String>,
    members: Vec<Value>,
    token: String,
}

fn snapshot(conn: &Connection, album: &str, output: &Path) -> Result<Snapshot> {
    for drive in rows(conn, "SELECT root FROM drives", [])? {
        transfer::separate(Path::new(text(&drive["root"])), output)?;
    }
    // A read-only preview also works before the first schema upgrade.
    let upgraded = conn
        .prepare("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='oml_albums'")?
        .exists([])?;
    let (project, head, fields, join) = if upgraded {
        let identity = conn
            .query_row(
                "SELECT project,head FROM oml_albums WHERE album=?",
                [album],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()?;
        let (project, head) = identity.unzip();
        (
            project,
            head,
            "m.public_asset,m.public_file,m.digest AS exported",
            "LEFT JOIN oml_albums o ON o.album=l.name
             LEFT JOIN oml_members m ON m.project=o.project AND m.asset=a.id",
        )
    } else {
        (
            None,
            None,
            "NULL AS public_asset,NULL AS public_file,NULL AS exported",
            "",
        )
    };
    let members=rows(conn,&format!("SELECT a.id,a.drive,a.path,a.size,a.mtime,a.present,d.name AS source,d.root,p.digest AS pinned,{fields}
        FROM assets a JOIN drives d ON d.id=a.drive JOIN labels l ON l.asset=a.id
        LEFT JOIN album_pins p ON p.asset=a.id AND p.album=l.name
        {join} WHERE l.kind='album' AND l.name=? ORDER BY a.id"),[album])?;
    ensure!(!members.is_empty(), "Empty or unknown album");
    let token = plan_token((album, output, &project, &head, &members))?;
    Ok(Snapshot {
        project,
        head,
        members,
        token,
    })
}

fn member(row: &Value) -> Result<Item> {
    let path = format!(
        "drive-{}/{}",
        int(&row["drive"]),
        text(&row["path"]).replace(std::path::MAIN_SEPARATOR, "/")
    );
    ensure!(safe_name(&path), "Unsafe album path {path}");
    let pin = row["pinned"].as_str().with_context(|| {
        format!("Unverified {path}. Check the original and confirm it with library pin.")
    })?;
    Ok(Item {
        path,
        role: "document".into(),
        sha256: Some(pin.into()),
        previous: None,
        requires: vec![],
        derived_from: vec![],
    })
}

pub(crate) fn run(dir: &Path, args: &Export) -> Result<Value> {
    let out = destination(&args.output)?;
    transfer::separate(dir, &out)?;
    ensure!(!out.try_exists()?, "Choose a new output directory");
    ensure!(
        out.parent().is_some_and(Path::is_dir),
        "Choose an existing parent folder"
    );
    let mut conn = if args.approval.dry_run {
        crate::recovery::existing(dir, true, true)?
    } else {
        db(dir, true, false)?
    };
    let plan = {
        let tx = conn.transaction()?;
        snapshot(&tx, &args.album, &out)?
    };
    args.approval.check(&plan.token)?;
    let project = plan.project.clone().unwrap_or_else(id);
    let items = plan
        .members
        .iter()
        .map(member)
        .collect::<Result<Vec<_>>>()?;
    let mut entries = BTreeMap::new();
    let mut names = BTreeSet::new();
    let mut mapped = vec![];
    let (mut added, mut replaced) = (0, 0);
    for (i, (row, item)) in plan.members.iter().zip(&items).enumerate() {
        checkpoint("Checking album originals", i, items.len())?;
        let src = crate::library::source(row)?;
        file(&src)?;
        let hash = digest(&src)?;
        ensure!(
            Some(&hash) == item.sha256.as_ref(),
            "Changed {}. Rescan and verify the replacement before using library pin.",
            item.path
        );
        let path = mapped_path(&item.path, &src, &mut names, &mut mapped)?;
        let asset = row["public_asset"].as_str().map_or_else(id, str::to_owned);
        let fid = if row["exported"] == hash {
            row["public_file"]
                .as_str()
                .context("Missing mapped file ID")?
                .to_owned()
        } else {
            if row["public_asset"].is_null() {
                added += 1;
            } else {
                replaced += 1;
            }
            id()
        };
        let size = src.metadata()?.len().to_string();
        ensure!(
            entries
                .insert(
                    item.path.clone(),
                    Entry {
                        item,
                        src,
                        path,
                        hash,
                        size,
                        asset,
                        fid,
                        cid: id()
                    }
                )
                .is_none(),
            "Duplicate album path"
        );
    }
    checkpoint("Checking album originals", items.len(), items.len())?;
    let (manifest, mut report) =
        encode_package(&entries, "inventory", &project, plan.head.as_deref(), None)?;
    report["mapped"] = json!(mapped);
    report["changes"] =
        json!({"firstExport":added,"replacement":replaced,"sameFile":items.len()-added-replaced});
    if args.approval.dry_run {
        report["oml"] = json!("Album checked");
        report["planToken"] = json!(plan.token);
        report["album"] = json!(args.album);
        report["output"] = json!(args.output);
        report["projectId"] = json!(plan.project);
        report["revision"] = Value::Null;
        report.as_object_mut().unwrap().remove("selected");
        return Ok(report);
    }
    let staged = stage_files(
        entries
            .values()
            .map(|e| (e.src.as_path(), e.path.as_str(), e.hash.as_str())),
        &out,
        Some(&manifest),
        false,
    )?;
    // Hold the writer lock only for the final compare, ID updates and publication.
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    ensure!(
        snapshot(&tx, &args.album, &out)?.token == plan.token,
        "Album changed during export. Review again."
    );
    tx.execute(
        "INSERT INTO oml_albums(album,project,head) VALUES(?,?,?)
        ON CONFLICT(album) DO UPDATE SET head=excluded.head",
        params![args.album, project, report["revision"].as_str()],
    )?;
    for (row, item) in plan.members.iter().zip(&items) {
        let e = &entries[&item.path];
        tx.execute("INSERT INTO oml_members(project,asset,public_asset,public_file,digest) VALUES(?,?,?,?,?)
            ON CONFLICT(project,asset) DO UPDATE SET public_file=excluded.public_file,digest=excluded.digest",
            params![project,int(&row["id"]),e.asset,e.fid,e.hash])?;
    }
    checkpoint("Publishing album", items.len(), items.len())?;
    staged.publish()?;
    tx.commit().context(
        "Package written but catalogue commit failed. Check the output before retrying.",
    )?;
    report["oml"] = json!("Album saved");
    Ok(report)
}
