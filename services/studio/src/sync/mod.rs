//! Opt-in, file-scoped exchange. Ticket secrets never enter local queues,
//! revision history, command output or the Open Media List envelope.
mod access;
mod blocks;
mod client;
mod queue;
mod server;
mod transport;

use crate::{edits, files, vault::Vault};
pub(crate) use access::{check, check_promotion};
use anyhow::{Context, Result, ensure};
pub(crate) use blocks::capture;
use clap::Subcommand;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};
use transport::Endpoint;
use zeroize::Zeroize;

const LIMIT: u64 = 16 * 1024 * 1024;

#[derive(Subcommand)]
pub enum Command {
    /// Authorize a single submission. Protect the resulting ticket file.
    Issue {
        rev: String,
        path: String,
        ticket: PathBuf,
        #[arg(long)]
        editor: String,
        #[arg(long,default_value_t=86400,value_parser=clap::value_parser!(i64).range(1..=86400))]
        ttl: i64,
        /// Use resumable blocks and limit the proposed file to this many bytes.
        #[arg(long)]
        media_limit: Option<u64>,
    },
    /// Permanently disable a ticket.
    Revoke { id: String },
    /// Remove spent coordinator blocks without touching drafts.
    Prune,
    /// Remove local downloads no longer needed by any draft.
    TrimCache,
    /// Show queued files and any recorded receipts.
    List,
    /// Restore a queued file to a new destination without a coordinator.
    Export { id: String, output: PathBuf },
    /// Capture a changed file as an immutable offline proposal.
    Queue { ticket: PathBuf, source: PathBuf },
    /// Host the coordinator. Private IPv4 requires mutual TLS.
    Serve(Endpoint),
    /// Download and verify the assigned file.
    Fetch {
        ticket: PathBuf,
        output: PathBuf,
        #[command(flatten)]
        endpoint: Endpoint,
    },
    /// Check a ticket's current submission receipt.
    Status {
        ticket: PathBuf,
        #[command(flatten)]
        endpoint: Endpoint,
    },
    /// Send a draft or recover a committed receipt after interruption.
    Push {
        ticket: PathBuf,
        #[command(flatten)]
        endpoint: Endpoint,
    },
}
pub fn run(v: &Vault, cmd: &Command) -> Result<Value> {
    let result = match cmd {
        Command::Issue {
            rev,
            path,
            ticket,
            editor,
            ttl,
            media_limit,
        } => access::issue(v, rev, path, ticket, editor, *ttl, *media_limit),
        Command::Revoke { id } => access::revoke(v, id),
        Command::Prune => access::prune(v, None),
        Command::TrimCache => queue::trim(v),
        Command::List => queue::list(v),
        Command::Export { id, output } => queue::export(v, id, output),
        Command::Queue { ticket, source } => {
            Ticket::load(ticket).and_then(|t| queue::add(v, &t, source))
        }
        Command::Serve(endpoint) => server::serve(v, endpoint),
        Command::Fetch {
            ticket,
            output,
            endpoint,
        } => client::Client::open(ticket, endpoint).and_then(|c| c.fetch(v, output)),
        Command::Status { ticket, endpoint } => {
            client::Client::open(ticket, endpoint).and_then(|c| c.status())
        }
        Command::Push { ticket, endpoint } => {
            client::Client::open(ticket, endpoint).and_then(|c| c.push(v))
        }
    };
    if result.as_ref().is_err_and(full) {
        anyhow::bail!(
            "Local storage full. Keep the input, free space and check status before retrying."
        );
    }
    result
}

fn full(error: &anyhow::Error) -> bool {
    use rustix::io::Errno;
    error.chain().any(|e| {
        e.downcast_ref::<std::io::Error>()
            .is_some_and(|e| matches!(Errno::from_io_error(e), Some(Errno::NOSPC | Errno::DQUOT)))
            || e.downcast_ref::<rusqlite::Error>()
                .is_some_and(|e| e.sqlite_error_code() == Some(rusqlite::ErrorCode::DiskFull))
    })
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Ticket {
    id: String,
    secret: String,
    path: String,
    base: String,
    expires: i64,
    source_sha256: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "required_media"
    )]
    media: Option<blocks::Media>,
}
fn required_media<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<blocks::Media>, D::Error> {
    blocks::Media::deserialize(d).map(Some)
}
impl Drop for Ticket {
    fn drop(&mut self) {
        self.secret.zeroize();
    }
}
impl Ticket {
    fn load(path: &Path) -> Result<Self> {
        let mut bytes = stable(path, |file| {
            let m = file.metadata()?;
            ensure!(files::private(&m), "Use a private ticket file (0600)");
            read(file, blocks::MAP_LIMIT)
        })?;
        let ticket = serde_json::from_slice::<Self>(&bytes);
        bytes.zeroize();
        let t = ticket.map_err(|_| anyhow::anyhow!("Invalid ticket"))?;
        ensure!(
            blocks::valid(&t.id, 32)
                && blocks::valid(&t.secret, 64)
                && blocks::valid(&t.source_sha256, 64)
                && oml_rust::wire::identity(&t.base)
                && oml_rust::validate::portable(&t.path),
            "Invalid ticket scope"
        );
        if let Some(m) = &t.media {
            m.validate()?;
            ensure!(m.source.digest == t.source_sha256, "Wrong media source");
        }
        Ok(t)
    }
}

fn read(file: File, cap: u64) -> Result<Vec<u8>> {
    let size = file.metadata()?.len();
    ensure!(size <= cap, "Oversized input file");
    let mut data = Vec::new();
    file.take(cap + 1).read_to_end(&mut data)?;
    ensure!(size == data.len() as u64, "Input changed during capture");
    Ok(data)
}

fn stable<T>(path: &Path, consume: impl FnOnce(File) -> Result<T>) -> Result<T> {
    let path = std::path::absolute(path)?;
    let open = || {
        files::regular(
            path.parent().context("Missing parent")?,
            Path::new(path.file_name().context("Missing filename")?),
        )
    };
    let file = open()?;
    let before = edits::fingerprint(&file)?;
    let result = consume(file.try_clone()?)?;
    ensure!(
        before == edits::fingerprint(&file)? && before == edits::fingerprint(&open()?)?,
        "Input changed during capture"
    );
    Ok(result)
}

fn private_file(path: &Path, write: impl FnOnce(&mut File) -> Result<()>) -> Result<()> {
    let path = std::path::absolute(path)?;
    let parent = path.parent().context("Missing destination parent")?;
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    write(staged.as_file_mut())?;
    staged.as_file().sync_all()?;
    staged.persist_noclobber(&path).map_err(|e| e.error)?;
    files::sync_dir(parent)
}
