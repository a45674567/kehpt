"""Run Studio's existing scenarios against real Rust and reference peers."""

import argparse
import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from rehearse_sync import run
from studio import command_parser

# In-process clock, disk and crash injection tests remain in the reference
# suite. Native tests use SQLite page caps and triggers at journal boundaries.
SERVER = [
    "test_sync.Sync.test_scope_and_private_ticket",
    "test_sync.Sync.test_competing_submitters_and_replays",
    "test_sync.Sync.test_restrictions_and_account_revocation",
    "test_sync.Sync.test_live_editor_lock_has_priority",
    "test_sync.Sync.test_restoring_head_does_not_resurrect_authority",
    "test_sync.Sync.test_backups_contain_no_tickets_or_queues",
    "test_sync.Sync.test_lost_acknowledgement_and_coordinator_restart",
    "test_media_sync.MediaSync.test_scope_and_modes",
    "test_media_sync.MediaSync.test_invalid_plan_rebinding_and_wrong_bytes",
    "test_media_sync.MediaSync.test_full_digest_required",
    "test_media_sync.MediaSync.test_corrupt_staging_repaired_and_ticket_isolation",
    "test_media_sync.MediaSync.test_trim_protects_queued_drafts_and_remote_staging",
]
EXCHANGE = [
    "test_sync_transport.Transport.test_cli_transfer_and_replay",
    "test_sync_transport.Transport.test_server_address_must_match",
    "test_media_sync.MediaSync.test_restarts_and_standalone_readers",
]


def reference_commands(parser, path=()):
    for action in parser._actions:
        if isinstance(action, argparse._SubParsersAction):
            for name, child in action.choices.items():
                yield from reference_commands(child, (*path, name))
            return
    yield " ".join(path)


def native_commands(binary, path=()):
    help_text = subprocess.check_output(
        [binary, *path, "--help"], text=True, timeout=10
    )
    _, marker, commands = help_text.partition("\nCommands:\n")
    if not marker:
        yield " ".join(path)
        return
    for name in re.findall(r"^  ([\w-]+)\s", commands.split("\n\n")[0], re.MULTILINE):
        if name != "help":
            yield from native_commands(binary, (*path, name))


def check(binary):
    rust = str(binary.resolve(strict=True))
    expected = set(reference_commands(command_parser()))
    actual = set(native_commands(rust))
    if not expected or actual != expected:
        raise SystemExit(
            f"Command mismatch. Missing {expected - actual}, extra {actual - expected}"
        )
    print(f"Matched {len(expected)} Studio command paths", flush=True)
    for client, server in [(rust, rust), (rust, ""), ("", rust)]:
        print(
            "Client",
            "Rust" if client else "Python",
            "coordinator",
            "Rust" if server else "Python",
            flush=True,
        )
        names = EXCHANGE.copy()
        if client and server:
            names.extend(SERVER)
            names.append(
                "test_sync_transport.Transport.test_client_certificate_and_ticket_both_required"
            )
        with patch.dict(os.environ, KEHPT_SYNC_CLIENT=client, KEHPT_SYNC_SERVER=server):
            suite = unittest.defaultTestLoader.loadTestsFromNames(names)
            if not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful():
                raise SystemExit(1)
            with tempfile.TemporaryDirectory() as root:
                run(Path(root) / "trial")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    check(parser.parse_args().binary)
