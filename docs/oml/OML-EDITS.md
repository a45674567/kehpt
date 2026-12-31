# Recoverable edits in Studio

Two editors start from the same caption file. One lease expires and a second editor takes over. The first editor can still submit a version for review. Only the current lease can move the project forward automatically. Both results are complete, independently verifiable packages.

This pilot runs on one local Linux workspace. A trusted operator controls the CLI, attributes saves to active accounts and decides which revision is current. An account name or edit ID does not authenticate a user. Browser invitations grant no edit commands. Remote drives stay read-only.

## Try the recovery drill

From the repository root with the [Studio dependencies](../../services/studio/README.md) installed, run the following commands in a new directory for the results.

```sh
python3 services/studio/rehearse_edits.py CaptionTrial
python3 -B -S standards/open-media-list/tools/oml.py verify CaptionTrial/Current/Project.ml \
  --parent CaptionTrial/Original/Project.ml
python3 -B -S standards/open-media-list/tools/oml.py verify CaptionTrial/Conflict/Project.ml \
  --parent CaptionTrial/Original/Project.ml
```

The drill uses the bundled synthetic clip and real lease expiry. Inspect `data/Captions.srt` in each exported folder. The current version changes the second caption to “Confirm audio sync.” The competing version changes the first caption to “Check colour and movement.” Neither overwrites the other's bytes. Choose the desired text in a fresh checkout if you need both changes.

## Save one file

Use a new, private workspace for this exercise. It uses a disposable local operator account and creates a working copy outside the vault.

```sh
WORK=$(mktemp -d)
studio() {
  python3 services/studio/studio.py --vault "$WORK/vault" "$@"
}
REV=urn:uuid:011f079f-36a8-438f-a5e0-e56b057600c3
studio publish examples/oml-review/Project.ml
studio access person editor-one enable
studio checkout "$REV" "$WORK/cut"
JOB=$(studio edit begin "$REV" data/Captions.srt --editor editor-one --ttl 1800 |
  python3 -c 'import json,sys; print(json.load(sys.stdin)["id"])')
studio edit status "$JOB"
sed 's/sound and timing/audio sync/' "$WORK/cut/data/Captions.srt" > "$WORK/update.srt"
mv "$WORK/update.srt" "$WORK/cut/data/Captions.srt"
studio edit save "$JOB" "$WORK/cut/data/Captions.srt"
studio history
```

The editor works on an ordinary external file. Its old working list no longer describes the modified bytes. Use `studio checkout NEW_REV NEW_FOLDER` to obtain the updated list and all media. Retain your working file until you have checked the receipt. Studio creates one revision per successful submission. A subsequent save requires a new lease against the current revision.

- **Scope.** Use a declared sidecar, document or edit with unchanged format and role. One lease covers one path. Originals, generated media and files with dependent derivatives require a freshly exported package. Files outside the list are excluded.
- **Timelines.** Only pass `--confirm-dependencies` to `edit begin` after confirming that the edit keeps the same media dependencies, alternatives and coverage. Studio records manual discovery. Export a complete new package if any of those relationships change.
- **Lock duration.** The default is 1,800 seconds, with 1–86,400 supported. `studio edit renew "$JOB" --ttl 3600` resets an active lease to one hour from now. `studio edit release "$JOB"` cancels an open lease. Keep the system clock reliable.
- **Identity.** A replacement keeps its asset identity and gains a fresh file and package copy identity. The list updates references and digests. Previous locations and verification events for the replaced bytes remain in the parent. Earlier approvals do not carry forward. No lock, username or journal is written into the standard.

## Interpret and recover a save

Run `studio edit status` to see all entries, or supply an edit ID. The receipt's `state` records the original outcome. Its `head` gives the project's current revision when queried.

| State | What to do |
|---|---|
| `open` | No durable candidate has been recorded. Save the working file. Check `holdsLock` and `fence` to see whether a submission can advance the project. |
| `ready` | Run `studio edit recover "$JOB"`. The journal identifies the flushed package. Recovery needs no working file. |
| `current` | The save advanced the project at commit. Repeating recovery verifies and returns that receipt without creating another revision. |
| `conflict` | The candidate is stored. Save and recover exit with code 3. Compare the two revisions before choosing or combining them. |
| `released` or `revoked` | This job cannot publish. Disabling an account invalidates its open and prepared work. Re-enabling the account requires a fresh lease. |

Use `studio compare HEAD_REV CANDIDATE_REV` and check out each version to a different directory. For an explicit whole-project switch use `studio choose CANDIDATE_REV HEAD_REV`. Studio rejects the switch if the head changed. Choosing retains both versions and invalidates pending leases on the old head. To combine edits manually, begin from the current head and submit the reconciled file under a new lease.

A normal package import that changes a locked file is retained as a conflict. An unrelated head change also prevents an older lease from advancing the project automatically. Returning to the old head cannot revive that lease.

## Failure boundaries

1. The operator submits a stable regular file. Studio rejects a symlink, a multiply linked input or a file observed changing during capture. A completed temporary-file rename before capture is accepted.
2. Studio verifies the base and builds an entire immutable candidate. It flushes files and directories before recording `ready` in SQLite. An interruption before commit can leave scratch data named for the open edit. Retain the input for retry. A retry rebuilds only that job’s uncommitted candidate. Earlier prepared packages named by manifest hash remain recoverable.
3. A single publication lock serializes saves. After the package rename, Studio syncs both parent directories. In one SQLite transaction it checks the lease and account, records the result, registers the revision and conditionally moves the head.
4. A crash after rename can be recovered by checking the candidate's exact list and media. A lost response after commit returns the existing receipt. Reusing an ID with different bytes fails. Corrupt bytes fail verification.
5. Backups contain committed revisions and completed receipts. Open leases, pending packages, live accounts, sessions and grants stay out of a restore. Back up working files independently. Protect staging, failed or revoked candidates and backups as private media.

The edit workflow requires the vault root, database, staging and packages to share one recognized Linux mount. The guard accepts ext4, XFS, Btrfs, ZFS and overlay mounts. The drill used overlay storage. A filesystem type alone cannot guarantee durability. Do not place a vault on remote or volatile backing storage. Allow at least one additional full project copy per revision. This implementation copies unchanged media and serializes publication across the workspace.

## Evidence and remaining tests

[Recorded recovery drill](OML-EDIT-CHECKS.json) · [Automated failure tests](../../services/studio/test_edits.py)

The single synthetic run took 45.551 ms to back up and 9.652 ms to copy, reopen and verify the backup locally. It restored all three revisions, six files and both committed receipts at the snapshot. One deliberate post-backup save was outside the recovery point. Export time was excluded. These timings do not predict recovery for a production library.

```sh
python3 -m unittest discover -s services/studio -p test_edits.py -v
```

Tests terminated writer processes after preparation, after rename and after commit. They injected disk-full errors and exercised competing submissions, stale ownership, account withdrawal, corrupted staging and standalone verification. The [two-guest recovery drill](OML-RECOVERY.md) additionally filled an ext4 test disk and cut both virtual machines at four points during media publication. Physical power loss, long-running editor sessions, multi-host locks, remote writeback, production retention and independent assessment remain open.
