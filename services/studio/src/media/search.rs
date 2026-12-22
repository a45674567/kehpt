//! Shared views project approved fields before searching. Keep local-only
//! transcript search, including the tag review queue, on a separate path.
use super::{
    catalogue::{self, Fields},
    compat, text,
};
use crate::{
    files,
    vault::{Vault, rows},
};
use anyhow::{Context, Result, ensure};
use caseless::Caseless;
use clap::Args;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

#[derive(Args)]
pub struct SearchOptions {
    rev: String,
    #[arg(long, default_value = "")]
    query: String,
    #[arg(long,num_args=1..)]
    fields: Option<Vec<String>>,
    #[arg(long)]
    view: Option<String>,
    #[arg(long)]
    save: Option<String>,
    #[arg(long)]
    csv: Option<PathBuf>,
    #[arg(long)]
    shared: bool,
}
pub(crate) fn fold(s: &str) -> String {
    s.chars().default_case_fold().collect()
}
pub(crate) fn display(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        Value::Number(n) => compat::number(n),
        Value::Bool(b) => if *b { "True" } else { "False" }.into(),
        _ => value.to_string(),
    }
}
fn project(row: &Fields, fields: &[String]) -> Value {
    Value::Object(
        fields
            .iter()
            .map(|k| (k.clone(), row.get(k).cloned().unwrap_or_default()))
            .collect(),
    )
}
fn shared_rows(
    db: &Connection,
    rev: &str,
    needle: &str,
    selection: Option<Vec<String>>,
) -> Result<(Vec<String>, Vec<Value>)> {
    if let Some(fields) = &selection {
        catalogue::check(fields)?;
        ensure!(
            fields.iter().all(|k| k == "fid" || catalogue::shareable(k)),
            "Restricted shared view column"
        );
    }
    let mut stmt = db.prepare("SELECT fid,info FROM assets WHERE rev=? ORDER BY fid")?;
    let mut data = stmt.query([rev])?;
    let mut available = BTreeSet::new();
    let mut entries = vec![];
    while let Some(row) = data.next()? {
        let file = row.get_ref(0)?.as_str()?;
        let info = serde_json::from_str(row.get_ref(1)?.as_str()?)?;
        let mut approved = catalogue::approved(rev, file, &info);
        if !approved.is_empty() {
            available.extend(approved.keys().cloned());
            approved.insert("fid".into(), json!(file));
            entries.push(approved);
        }
    }
    let ids_only = selection.as_ref().is_some_and(|keys| keys == &["fid"]);
    let fields: Vec<_> = if let Some(keys) = selection {
        keys.into_iter()
            .filter(|k| k == "fid" || available.contains(k))
            .collect()
    } else {
        std::iter::once("fid".into()).chain(available).collect()
    };
    ensure!(!fields.is_empty(), "No approved columns in this selection");
    let results = entries
        .iter()
        .filter(|row| ids_only || fields.iter().any(|k| k != "fid" && row.contains_key(k)))
        .filter(|row| {
            fields
                .iter()
                .filter_map(|k| row.get(k))
                .any(|v| fold(&display(v)).contains(needle))
        })
        .map(|r| project(r, &fields))
        .collect();
    Ok((fields, results))
}

fn word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}
fn whole(s: &str, term: &str) -> bool {
    term.is_empty()
        || s.match_indices(term).any(|(i, _)| {
            !s[..i].chars().next_back().is_some_and(word)
                && !s[i + term.len()..].chars().next().is_some_and(word)
        })
}
fn local_rows(db: &Connection, rev: &str, term: &str, fields: &[String]) -> Result<Vec<Value>> {
    catalogue::check(fields)?;
    let mut matches = Vec::new();
    let mut partial = Vec::new();
    let mut consider = |body: &str, base: &Fields, span: Option<&Fields>| {
        let body = fold(body);
        if !body.contains(term) {
            return;
        }
        let row = Value::Object(
            fields
                .iter()
                .map(|key| {
                    let value = span
                        .and_then(|s| s.get(key))
                        .or_else(|| base.get(key))
                        .cloned()
                        .unwrap_or_default();
                    (key.clone(), value)
                })
                .collect(),
        );
        if whole(&body, term) {
            matches.push(row);
        } else {
            partial.push(row);
        }
    };
    let mut stmt = db.prepare("SELECT * FROM assets WHERE rev=? ORDER BY path")?;
    let mut data = stmt.query([rev])?;
    while let Some(asset) = data.next()? {
        let file = asset.get_ref("fid")?.as_str()?;
        let digest = asset.get_ref("digest")?.as_str()?;
        let mut info: Value = serde_json::from_str(asset.get_ref("info")?.as_str()?)?;
        let mut base = catalogue::columns(&info);
        let obj = info.as_object_mut().context("Invalid asset metadata")?;
        for key in fields {
            if let Some(value) = obj.get(key) {
                base.insert(key.clone(), value.clone());
            }
        }
        for key in ["rev", "fid", "name", "path", "asset", "digest", "info"] {
            if fields.iter().any(|k| k == key) {
                base.insert(key.into(), json!(asset.get_ref(key)?.as_str()?));
            }
        }
        base.insert("kind".into(), json!("file"));
        for key in ["render", "samples", "sharing", "artifacts"] {
            obj.remove(key);
        }
        consider(
            &format!("{} {info}", asset.get_ref("name")?.as_str()?),
            &base,
            None,
        );
        let spans=rows(db,"SELECT * FROM spans WHERE rev=?1 AND fid=?2
            UNION ALL SELECT rev,fid,start_ms,end_ms,'reviewed-tag' AS kind,label AS body FROM tag_reviews
            WHERE rev=?1 AND fid=?2 AND digest=?3 AND state='approved' ORDER BY start_ms,end_ms,kind,body",
            [rev,file,digest])?;
        for span in spans.as_array().context("Invalid spans")? {
            consider(text(span, "body")?, &base, span.as_object());
        }
    }
    matches.extend(partial);
    Ok(matches)
}

fn safe(s: &str) -> String {
    if s.trim_start().starts_with(['=', '+', '-', '@']) {
        format!("'{s}")
    } else {
        s.to_owned()
    }
}
pub(crate) fn export(output: &Path, keys: &[String], results: &[Value]) -> Result<()> {
    let mut csv = csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .from_writer(Vec::new());
    csv.write_record(keys.iter().map(|k| safe(k)))?;
    for row in results {
        csv.write_record(
            keys.iter()
                .map(|k| row[k].as_str().map_or_else(|| display(&row[k]), safe)),
        )?;
    }
    files::write_new(&std::path::absolute(output)?, &csv.into_inner()?)
}

pub fn run(v: &Vault, options: &SearchOptions) -> Result<Value> {
    let db = if options.save.is_some() {
        v.transaction()?
    } else {
        v.db.unchecked_transaction()?
    };
    let (mut query, mut selection, mut shared) = (
        options.query.clone(),
        options.fields.clone(),
        options.shared,
    );
    if let Some(name) = &options.view {
        let (saved, raw): (String, String) = db
            .query_row("SELECT query,fields FROM views WHERE name=?", [name], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?
            .context("Unknown view")?;
        query = saved;
        let mut config: Value = serde_json::from_str(&raw)?;
        selection = Some(if config.is_object() {
            ensure!(config["mode"] == "shared", "Unknown view format");
            shared = true;
            serde_json::from_value(config["columns"].take())?
        } else {
            ensure!(!shared, "Create a separate shared view");
            serde_json::from_value(config)?
        });
    }
    let term = fold(&query);
    let (fields, results) = if shared {
        let ids_only = selection.as_ref().is_some_and(|f| f == &["fid"]);
        let (keys, hits) = shared_rows(&db, &options.rev, &term, selection)?;
        ensure!(
            options.save.is_none() || ids_only || keys != ["fid"],
            "Approve the requested columns before saving"
        );
        (keys, hits)
    } else {
        let keys = selection.unwrap_or_else(|| {
            ["fid", "name", "kind", "start_ms", "end_ms", "body"]
                .map(str::to_owned)
                .to_vec()
        });
        let hits = local_rows(&db, &options.rev, &term, &keys)?;
        (keys, hits)
    };
    if let Some(name) = &options.save {
        let prior: Option<String> = db
            .query_row("SELECT fields FROM views WHERE name=?", [name], |r| {
                r.get(0)
            })
            .optional()?;
        if let Some(old) = prior {
            ensure!(
                serde_json::from_str::<Value>(&old)?.is_object() == shared,
                "Choose a different name for a different view mode"
            );
        }
        let config = if shared {
            json!({"mode":"shared","columns":fields})
        } else {
            json!(fields)
        };
        db.execute(
            "INSERT OR REPLACE INTO views VALUES(?,?,?)",
            params![name, query, config.to_string()],
        )?;
    }
    db.commit()?;
    if let Some(path) = &options.csv {
        export(path, &fields, &results)?;
    }
    Ok(Value::Array(results))
}
