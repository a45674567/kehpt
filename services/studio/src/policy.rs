//! Denials may narrow a review invitation. They never grant access.
use crate::vault::{Vault, audit, rows};
use anyhow::{Context, Result, ensure};
use clap::{Args, Subcommand};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use uuid::Uuid;

const RIGHTS: [&str; 5] = ["view", "original", "proxy", "metadata", "attachments"];

#[derive(Subcommand)]
pub enum Policy {
    List,
    Drives,
    Assign {
        drive: String,
        project: String,
    },
    Unassign {
        drive: String,
        project: String,
    },
    Deny(Rule),
    Remove {
        id: String,
    },
    Explain {
        rev: String,
        file: String,
        #[arg(long)]
        account: Option<String>,
    },
}

#[derive(Args)]
pub struct Rule {
    #[arg(value_parser=RIGHTS)]
    permission: String,
    #[arg(long, conflicts_with = "project")]
    drive: Option<String>,
    #[arg(long)]
    project: Option<String>,
    #[arg(long, requires = "project", conflicts_with = "file")]
    folder: Option<String>,
    #[arg(long, requires = "project")]
    file: Option<String>,
    #[arg(long, conflicts_with = "guests")]
    account: Option<String>,
    #[arg(long)]
    guests: bool,
}

fn exists(db: &Connection, query: &str, args: impl rusqlite::Params) -> Result<bool> {
    Ok(db.prepare_cached(query)?.exists(args)?)
}

fn check_account(db: &Connection, account: Option<&str>) -> Result<()> {
    if let Some(name) = account {
        ensure!(
            !name.is_empty() && exists(db, "SELECT 1 FROM people WHERE subject=?", [name])?,
            "Unknown account"
        );
    }
    Ok(())
}

fn check_project(db: &Connection, project: &str) -> Result<()> {
    ensure!(
        exists(db, "SELECT 1 FROM revisions WHERE project=?", [project])?,
        "Unknown project"
    );
    Ok(())
}

fn add(db: &Connection, r: &Rule) -> Result<Value> {
    check_account(db, r.account.as_deref())?;
    if let Some(drive) = &r.drive {
        ensure!(
            exists(db, "SELECT 1 FROM review_drives WHERE drive=?", [drive])?,
            "Unknown or empty drive"
        );
    }
    if let Some(project) = &r.project {
        check_project(db, project)?;
        if r.file.is_some() || r.folder.is_some() {
            ensure!(
                exists(
                    db,
                    "SELECT 1 FROM assets a JOIN revisions r ON a.rev=r.rev
                    WHERE r.project=?1 AND (a.fid=?2 OR substr(a.path,1,length(?3)+1)=?3 || '/')",
                    params![project, r.file, r.folder]
                )?,
                "Unknown project file or folder"
            );
        }
    }
    let id = Uuid::new_v4().simple().to_string();
    // Serialize duplicate detection with insertion, including NULL scopes.
    ensure!(
        db.execute(
            "INSERT INTO review_policy(id,drive,project,folder,fid,subject,guests,permission)
        SELECT ?1,?2,?3,?4,?5,?6,?7,?8 WHERE NOT EXISTS(
        SELECT 1 FROM review_policy WHERE drive IS ?2 AND project IS ?3 AND folder IS ?4
        AND fid IS ?5 AND subject IS ?6 AND guests=?7 AND permission=?8)",
            params![
                id,
                r.drive,
                r.project,
                r.folder,
                r.file,
                r.account,
                r.guests,
                r.permission
            ]
        )? == 1,
        "Rule already exists"
    );
    let rule = rows(db, "SELECT * FROM review_policy WHERE id=?", [id])?[0].take();
    audit(db, "operator", "policy-deny", &rule)?;
    Ok(rule)
}

pub(crate) fn explain(
    db: &Connection,
    rev: &str,
    file: &str,
    account: Option<&str>,
) -> Result<Value> {
    check_account(db, account)?;
    let (drive, project, path): (Option<String>, String, String) = db
        .query_row(
            "SELECT d.drive,r.project,a.path FROM assets a JOIN revisions r ON r.rev=a.rev
        LEFT JOIN review_drives d ON d.project=r.project WHERE a.rev=? AND a.fid=?",
            [rev, file],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?
        .context("Unknown revision or file")?;
    let rules = rows(
        db,
        "SELECT * FROM review_policy WHERE
        (drive IS NULL OR drive=?1) AND (project IS NULL OR project=?2) AND
        (folder IS NULL OR substr(?3,1,length(folder)+1)=folder || '/') AND
        (fid IS NULL OR fid=?4) AND (subject IS NULL OR subject=?5) AND
        (guests=0 OR ?5 IS NULL) ORDER BY rowid",
        params![drive, project, path, file, account],
    )?;
    let mut denied = BTreeSet::new();
    for rule in rules.as_array().context("Invalid policy")? {
        denied.insert(rule["permission"].as_str().context("Invalid permission")?);
    }
    if denied.contains("view") {
        denied.extend(RIGHTS);
    }
    Ok(json!({"denied":denied,"rules":rules}))
}

fn membership(db: &Connection, drive: &str, project: &str, assigned: bool) -> Result<Value> {
    ensure!(
        drive.len() <= 63
            && drive
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
            && drive
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')),
        "Use a short drive name without spaces"
    );
    check_project(db, project)?;
    if assigned {
        ensure!(
            db.execute(
                "INSERT OR IGNORE INTO review_drives(project,drive) VALUES(?,?)",
                [project, drive]
            )? == 1,
            "Project already assigned"
        );
    } else {
        ensure!(
            db.execute(
                "DELETE FROM review_drives WHERE project=? AND drive=?",
                [project, drive]
            )? == 1,
            "Project does not belong to this drive"
        );
    }
    let detail = json!({"drive":drive,"project":project,"assigned":assigned});
    audit(db, "operator", "policy-drive", &detail)?;
    Ok(detail)
}

pub fn run(v: &Vault, action: &Policy) -> Result<Value> {
    let db = match action {
        Policy::Drives | Policy::List | Policy::Explain { .. } => v.db.unchecked_transaction()?,
        _ => v.transaction()?,
    };
    let result = match action {
        Policy::List => rows(&db, "SELECT * FROM review_policy ORDER BY rowid", [])?,
        Policy::Drives => rows(
            &db,
            "SELECT * FROM review_drives ORDER BY drive,project",
            [],
        )?,
        Policy::Explain { rev, file, account } => explain(&db, rev, file, account.as_deref())?,
        Policy::Deny(rule) => add(&db, rule)?,
        Policy::Assign { drive, project } => membership(&db, drive, project, true)?,
        Policy::Unassign { drive, project } => membership(&db, drive, project, false)?,
        Policy::Remove { id } => {
            ensure!(
                db.execute("DELETE FROM review_policy WHERE id=?", [id])? == 1,
                "Unknown rule"
            );
            audit(&db, "operator", "policy-remove", &json!({"id":id}))?;
            json!({"removed":id})
        }
    };
    db.commit()?;
    Ok(result)
}
