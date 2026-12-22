//! Linux implementation of the Studio vault and local edit protocol.
#![cfg(target_os = "linux")]

mod backup;
mod costs;
mod drive;
mod edits;
mod files;
mod loopback;
mod manifest;
mod media;
mod policy;
mod review;
pub use review::verify_delivery;
mod sync;
mod transfer;
mod vault;
use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
use manifest::Package;
use serde_json::Value;
use std::{path::PathBuf, process::ExitCode};
use vault::Vault;

#[derive(Parser)]
#[command(
    name = "kehpt-studio",
    about = "Manage offline Studio vaults and revision-bound edits"
)]
struct Cli {
    #[arg(long)]
    vault: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Clone, Copy, ValueEnum)]
enum State {
    Enable,
    Disable,
}

#[derive(Subcommand)]
enum Command {
    /// Exchange one authorized file with a trusted coordinator.
    #[command(subcommand)]
    Sync(sync::Command),
    #[command(flatten)]
    Review(review::Review),
    #[command(flatten)]
    Drive(drive::Action),
    #[command(flatten)]
    Media(media::Media),
    /// Pin a remote package using bounded, resumable rclone reads.
    Pull(transfer::Pull),
    /// Verify and pin an ordinary package.
    Publish {
        manifest: PathBuf,
        #[arg(long)]
        budget: Option<u64>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Copy verified revisions and selected metadata into an isolated new vault.
    Backup { output: PathBuf },
    /// Plan or start a read-only rclone mount of a verified package.
    Mount {
        rev: String,
        mountpoint: PathBuf,
        #[arg(long)]
        cache_bytes: u64,
        #[arg(long)]
        execute: bool,
    },
    /// Plan or start a read-only rclone mount of a remote prefix.
    RemoteMount {
        remote: String,
        prefix: String,
        mountpoint: PathBuf,
        #[arg(long)]
        cache_bytes: u64,
        #[arg(long)]
        execute: bool,
    },
    /// Read back all file bytes.
    Verify { rev: String },
    /// Check offline availability without trusting cached flags.
    PinStatus { rev: String },
    /// Show revisions and current heads.
    History,
    /// Restore an immutable package into a new directory.
    Checkout { rev: String, output: PathBuf },
    /// Inspect differences by asset and file identity.
    Compare { left: String, right: String },
    /// Promote an existing revision if the current head still matches.
    Choose { rev: String, expected: String },
    /// Enable or disable an editor or a review grant.
    Access {
        table: String,
        identifier: String,
        state: State,
    },
    /// Show the workspace audit trail.
    Audit,
    /// Manage file locks, saves and crash recovery.
    #[command(subcommand)]
    Edit(edits::Edit),
    /// Manage restrictions on browser invitations.
    #[command(subcommand)]
    Policy(policy::Policy),
    /// Configure rates and estimate storage and read costs.
    #[command(subcommand)]
    Costs(costs::Costs),
}

fn execute(v: &Vault, command: &Command) -> Result<Value> {
    match command {
        Command::Sync(action) => sync::run(v, action),
        Command::Review(action) => review::run(v, action),
        Command::Drive(action) => drive::run(v, action),
        Command::Publish {
            manifest,
            budget,
            dry_run,
        } => v.publish(manifest, *budget, *dry_run),
        Command::Backup { output } => backup::create(v, output),
        Command::Mount {
            rev,
            mountpoint,
            cache_bytes,
            execute,
        } => {
            if *execute {
                v.verify(rev)?;
            }
            backup::mount(
                v,
                v.folder(rev)?
                    .to_str()
                    .ok_or_else(|| anyhow::anyhow!("Invalid path"))?,
                mountpoint,
                *cache_bytes,
                *execute,
            )
        }
        Command::RemoteMount {
            remote,
            prefix,
            mountpoint,
            cache_bytes,
            execute,
        } => backup::mount(
            v,
            &backup::remote_root(remote, prefix)?,
            mountpoint,
            *cache_bytes,
            *execute,
        ),
        Command::Verify { rev } => v.verify(rev),
        Command::PinStatus { rev } => v.pin(rev),
        Command::History => v.history(),
        Command::Checkout { rev, output } => v.checkout(rev, output),
        Command::Compare { left, right } => {
            let first = v.stored(left)?;
            let second = v.stored(right)?;
            Package::decode(&first)?.compare(&Package::decode(&second)?)
        }
        Command::Choose { rev, expected } => v.choose(rev, expected),
        Command::Access {
            table,
            identifier,
            state,
        } => v.access(table, identifier, matches!(state, State::Enable)),
        Command::Audit => vault::rows(&v.db, "SELECT * FROM audit ORDER BY id", []),
        Command::Edit(edit) => edits::run(v, edit),
        Command::Policy(action) => policy::run(v, action),
        Command::Costs(action) => costs::run(v, action),
        Command::Pull(options) => transfer::pull(v, options),
        Command::Media(action) => media::run(v, action),
    }
}

/// Execute a single operator command.
///
/// # Errors
/// Returns validation, storage and permission failures before reporting success.
pub fn run() -> Result<ExitCode> {
    let args = Cli::parse();
    let v = Vault::open(&args.vault)?;
    let result = execute(&v, &args.command)?;
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(
        if matches!(
            args.command,
            Command::Edit(edits::Edit::Recover { .. } | edits::Edit::Save { .. })
                | Command::Sync(sync::Command::Push { .. })
        ) && result["state"] == "conflict"
        {
            ExitCode::from(3)
        } else if (matches!(args.command, Command::PinStatus { .. }) && result["pinned"] == false)
            || result["failed"]
                .as_array()
                .is_some_and(|items| !items.is_empty())
        {
            ExitCode::from(2)
        } else {
            ExitCode::SUCCESS
        },
    )
}
