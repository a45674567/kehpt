//! Create a local grant for an indexed collection. Only a token digest is
//! stored. All fields, comparison references and account bindings are checked
//! in the same transaction that creates the grant.
use crate::{
    files,
    media::catalogue,
    vault::{Vault, audit, now},
};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use clap::Args;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fmt::Write,
    fs,
};
use uuid::Uuid;
use zeroize::Zeroizing;

#[derive(Args)]
#[allow(clippy::struct_excessive_bools)]
pub struct Options {
    rev: String,
    #[arg(long,required=true,num_args=1..)]
    files: Vec<String>,
    #[arg(long,default_value="viewer",value_parser=["viewer","reviewer","approver","staff"])]
    role: String,
    #[arg(long,num_args=3,value_names=["FILE","REFERENCE_REV","REFERENCE_FILE"])]
    compare: Vec<String>,
    #[arg(long, default_value = "Kehpt")]
    title: String,
    #[arg(long,default_value="teal",value_parser=["teal","indigo","clay"])]
    theme: String,
    #[arg(long, default_value = "")]
    message: String,
    #[arg(long,num_args=1..)]
    metadata: Vec<String>,
    #[arg(long,default_value_t=24,value_parser=clap::value_parser!(i64).range(1..=2160))]
    hours: i64,
    #[arg(long)]
    account: Option<String>,
    #[arg(long)]
    handle: Option<String>,
    #[arg(long)]
    attachments: bool,
    #[arg(long)]
    original: bool,
    #[arg(long)]
    proxy: bool,
    /// Prompt for a password on the controlling terminal.
    #[arg(long)]
    password: bool,
}

pub(super) fn password_hash(password: &str, id: &str) -> Result<String> {
    let params = scrypt::Params::new(15, 8, 1, 64)
        .map_err(|_| anyhow::anyhow!("Invalid password parameters"))?;
    let mut digest = Zeroizing::new([0u8; 64]);
    scrypt::scrypt(password.as_bytes(), id.as_bytes(), &params, &mut *digest)
        .map_err(|_| anyhow::anyhow!("Cannot protect password"))?;
    let mut hash = String::with_capacity(128);
    for b in digest.iter() {
        write!(hash, "{b:02x}")?;
    }
    Ok(hash)
}

pub(super) fn issuer() -> Result<Option<(String, String, Vec<u8>)>> {
    let value = |key: &str| -> Result<String> {
        match env::var(key) {
            Ok(s) => Ok(s),
            Err(env::VarError::NotPresent) => Ok(String::new()),
            Err(_) => anyhow::bail!("Invalid issuer configuration"),
        }
    };
    let issuer = value("KEHPT_OIDC_ISSUER")?;
    let audience = value("KEHPT_OIDC_AUDIENCE")?;
    let path = value("KEHPT_OIDC_PUBLIC_KEY")?;
    if issuer.is_empty() && audience.is_empty() && path.is_empty() {
        return Ok(None);
    }
    ensure!(
        issuer.starts_with("https://") && !audience.is_empty() && !path.is_empty(),
        "Configure the entire issuer profile"
    );
    let key = fs::read(path)?;
    ensure!(!key.is_empty(), "Empty issuer key");
    Ok(Some((issuer, audience, key)))
}

fn indexed(db: &Connection, rev: &str, fid: &str) -> Result<(String, Value)> {
    let (project, data): (String, String) = db
        .query_row(
            "SELECT r.project,a.info FROM assets a JOIN revisions r ON r.rev=a.rev
        WHERE a.rev=? AND a.fid=?",
            [rev, fid],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .context("Unknown file")?;
    let info: Value = serde_json::from_str(&data)?;
    ensure!(
        info["render"].is_string()
            && info["artifacts"].is_object()
            && matches!(info["mode"].as_str(), Some("photo" | "video")),
        "Index each selected file before inviting"
    );
    Ok((project, info))
}

fn scope(db: &Connection, o: &Options) -> Result<Value> {
    let mut result = json!({"files":o.files,"original":o.original,"proxy":o.proxy,"theme":o.theme,"message":o.message});
    if o.attachments {
        result["attachments"] = json!(true);
    }
    if let Some(user) = &o.account {
        ensure!(
            !user.is_empty()
                && db
                    .prepare("SELECT 1 FROM people WHERE active=1 AND subject=?")?
                    .exists([user])?,
            "Inactive account"
        );
        if let Some((issuer, audience, _)) = issuer()? {
            result["issuer"] = json!(issuer);
            result["audience"] = json!(audience);
        }
    }
    let mut targets = BTreeMap::new();
    let mut approvals = json!({});
    if !o.metadata.is_empty() {
        catalogue::check(&o.metadata)?;
    }
    for fid in &o.files {
        let (project, info) = indexed(db, &o.rev, fid)?;
        targets.insert(fid, (project, info["mode"].clone()));
        if !o.metadata.is_empty() {
            let allowed = catalogue::approved(&o.rev, fid, &info);
            ensure!(
                o.metadata.iter().all(|key| allowed.contains_key(key)),
                "Approve all requested metadata fields on each item first"
            );
            let sharing = &info["sharing"];
            approvals[fid] = sharing.get("approval").unwrap_or(&sharing["token"]).clone();
        }
    }
    if !o.metadata.is_empty() {
        result["fields"] = json!(o.metadata);
        result["approvals"] = approvals;
    }
    let mut references: BTreeMap<&str, Vec<Value>> = BTreeMap::new();
    for [fid, rev, other] in o.compare.as_chunks::<3>().0 {
        ensure!(
            *rev != o.rev && targets.contains_key(fid),
            "Choose a selected item and another revision"
        );
        let (project, info) = indexed(db, rev, other)?;
        let target = &targets[fid];
        ensure!(
            project == target.0 && info["mode"] == target.1,
            "Compare the same media type within one project"
        );
        let entry = json!({"rev":rev,"fid":other});
        let refs = references.entry(fid).or_default();
        ensure!(!refs.contains(&entry), "Duplicate comparison");
        refs.push(entry);
    }
    if !references.is_empty() {
        result["references"] = json!(references);
    }
    Ok(result)
}

pub(super) fn normalize_handle(handle: &str) -> Result<String> {
    let name = handle
        .strip_prefix('@')
        .unwrap_or(handle)
        .to_ascii_lowercase();
    ensure!(
        name.len() <= 32
            && name.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')),
        "Invalid review handle"
    );
    Ok(name)
}

pub fn create(v: &Vault, o: &Options) -> Result<Value> {
    ensure!(
        (1..=100).contains(&o.title.chars().count()) && o.message.chars().count() <= 400,
        "Invalid title or brief"
    );
    ensure!(
        o.files.iter().collect::<BTreeSet<_>>().len() == o.files.len(),
        "Select distinct files"
    );
    let id = Uuid::new_v4().simple().to_string();
    let mut entropy = [0u8; 32];
    getrandom::fill(&mut entropy).map_err(|_| anyhow::anyhow!("No secure randomness"))?;
    let token = URL_SAFE_NO_PAD.encode(entropy);
    let passhash = if o.password {
        let pass = Zeroizing::new(rpassword::prompt_password("Review password: ")?);
        ensure!(
            (10..=256).contains(&pass.chars().count()),
            "Use 10–256 characters"
        );
        Some(password_hash(&pass, &id)?)
    } else {
        None
    };
    let expires = now() + o.hours * 3600;
    let db = v.transaction()?;
    let scope = scope(&db, o)?;
    db.execute(
        "INSERT INTO grants VALUES(?,?,?,?,?,?,1,?,?,?)",
        params![
            id,
            files::sha(token.as_bytes()),
            o.rev,
            scope.to_string(),
            o.role,
            expires,
            passhash,
            o.title,
            o.account
        ],
    )?;
    if let Some(handle) = &o.handle {
        let name = normalize_handle(handle)?;
        ensure!(
            db.execute(
                "INSERT OR IGNORE INTO review_handles VALUES(?,?,?)",
                [&id, &o.rev, &name]
            )? == 1,
            "Handle already assigned on this revision"
        );
    }
    audit(
        &db,
        "operator",
        "invite",
        &json!({"grant":id,"revision":o.rev,"role":o.role,"expires":expires,"scope":scope}),
    )?;
    db.commit()?;
    Ok(json!({"id":id,"fragment":format!("#{token}"),"expires":expires}))
}

#[test]
fn matches_existing_studio_password_format() -> Result<()> {
    // Fixed interoperability fixture from the reference implementation.
    assert_eq!(
        password_hash(
            "synthetic studio example",
            "00000000000000000000000000000001"
        )?,
        "d4c95d0e3b0221a57e3a1078c06583a0a66b29085ec79d3f23d840dd94646a0ebdc652ead1fd0e80bc8780a0282bcadd85577ff44ae7f48f35486ce48f265cc4"
    );
    Ok(())
}
