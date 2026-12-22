//! Operator-side review commands. Creating a grant never sends a message.
mod delivery;
mod invite;
mod notify;
use crate::vault::Vault;
use anyhow::Result;
use clap::Subcommand;
pub use delivery::verify_delivery;
use serde_json::Value;
use std::path::PathBuf;

#[derive(Subcommand)]
pub enum Review {
    /// Create a scoped local review invitation.
    Invite(Box<invite::Options>),
    /// Export review history or marker CSV to a new file.
    Feedback {
        rev: String,
        output: PathBuf,
        #[arg(long)]
        internal: bool,
        #[arg(long)]
        markers: bool,
    },
    /// Export an entire revision plus public feedback.
    Handover {
        rev: String,
        output: PathBuf,
        #[arg(long)]
        attachments: bool,
    },
    /// Send queued public events to the configured HTTPS receiver.
    Notify {
        #[arg(long)]
        slack: bool,
    },
}
pub fn run(v: &Vault, action: &Review) -> Result<Value> {
    match action {
        Review::Invite(options) => invite::create(v, options),
        Review::Feedback {
            rev,
            output,
            internal,
            markers,
        } => delivery::export(v, rev, output, *internal, *markers, None),
        Review::Handover {
            rev,
            output,
            attachments,
        } => delivery::handover(v, rev, output, *attachments),
        Review::Notify { slack } => notify::deliver(v, *slack),
    }
}
