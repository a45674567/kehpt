# Exchange offline edits between Studio workspaces

A caption editor can fetch one subtitle file, work without a connection and submit the change later. The coordinator already holds the movie. It verifies the submitted bytes, creates the new package locally and keeps competing versions for review. The editor never needs access to the entire project.

The default mode supports **one sidecar or document per ticket**, up to 16 MiB. For original media, larger files and interrupted transfers, use [resumable media tickets](OML-MEDIA-SYNC.md). A ticket is permission to submit one version. It does not reserve a file. An existing local lease takes priority. For timelines or changes to dependencies use the [local editing workflow](OML-EDITS.md) or publish an updated package.

## Run both reconnect orders

On Linux with the [Studio dependencies](../../services/studio/README.md) installed, run from the repository root. Use a new output folder.

```sh
cargo build --locked --release -p kehpt-studio
KEHPT_SYNC_SERVER="$PWD/target/release/kehpt-studio" \
KEHPT_SYNC_CLIENT="$PWD/target/release/kehpt-studio" \
  python3 services/studio/rehearse_sync.py OfflineTrial
python3 -B -S standards/open-media-list/tools/oml.py verify OfflineTrial/AB/Current/Project.ml \
  --parent OfflineTrial/AB/Original/Project.ml
python3 -B -S standards/open-media-list/tools/oml.py verify OfflineTrial/AB/Conflict/Project.ml \
  --parent OfflineTrial/AB/Original/Project.ml
```

The exercise uses three client vaults and a separate coordinator process on the same Linux computer. It stops the coordinator while the clients queue edits, moves the working files aside and restarts the coordinator on a new port. The test revokes C's permission during the outage. It repeats both successful submissions to check that retries leave exactly three revisions including the original.

| Trial | Current version | Competing version | Editor C |
|---|---|---|---|
| AB | A changed “motion” to “movement” | B changed “sound and timing” to “audio sync” | Submission denied, draft recovered locally |
| BA | B changed “sound and timing” to “audio sync” | A changed “motion” to “movement” | Submission denied, draft recovered locally |

Each client fetched 143 bytes of captions. The two accepted files totaled 282 bytes per trial. The 223,993-byte movie stayed on the coordinator. These are file payload sizes. HTTP overhead, status requests and local copies are excluded. Studio still verifies and copies a full local package for each new revision. See [recorded results](OML-SYNC-CHECKS.json) and the [test harness](../../services/studio/rehearse_sync.py).

## Try a manual exchange

Build with `cargo build --locked --release -p kehpt-studio` from the repository root. In a prebuilt bundle, run from the extracted directory and replace `target/release/kehpt-studio` with `./kehpt-studio` in both terminals. Use a trusted private directory. On the coordinator, create the sample workspace and a short-lived ticket. The service listens by default on 127.0.0.1 and uses a separate port from browser review.

```sh
WORK=$(mktemp -d)
printf 'Private trial directory %s\n' "$WORK"
hub() {
  target/release/kehpt-studio --vault "$WORK/hub" "$@"
}
REV=urn:uuid:011f079f-36a8-438f-a5e0-e56b057600c3
hub publish examples/oml-review/Project.ml
hub access person editor-a enable
hub sync issue "$REV" data/Captions.srt --editor editor-a "$WORK/assignment.json" --ttl 3600
hub sync serve --port 8766
```

For a same-computer exercise, open a second terminal in the same starting directory. Set `WORK` to the private directory printed above. The editor uses a separate vault.

```sh
editor() {
  target/release/kehpt-studio --vault "$WORK/client" sync "$@"
}
TICKET="$WORK/assignment.json"
editor fetch "$TICKET" "$WORK/Captions.srt"
sed 's/colour and motion/colour and movement/' "$WORK/Captions.srt" > "$WORK/revised.srt"
editor queue "$TICKET" "$WORK/revised.srt"
editor list
editor push "$TICKET"
editor status "$TICKET"
```

Only fetch, push and status need a connection. Queue copies the exact bytes to the local SQLite database. Repeating queue with different bytes is rejected. Obtain a fresh ticket if you want to submit another version. `editor list` shows local records and any receipts. `editor export TICKET_ID NEW_FILE` recovers a queued draft even if authorization has ended. Keep the original or an independent export. Ordinary Studio backups omit queues and usable tickets.

For a separate machine, use an existing, authenticated private channel to deliver the ticket to the assigned operator. Keep it owned by the editor with mode 0600. For a direct private connection, follow the [mutual TLS guide](OML-SECURE-SYNC.md). The default mode connects to a trusted local port. An operator who already has approved SSH access can forward a local port to the coordinator's loopback listener, for example with the following command.

```sh
ssh -N -o ExitOnForwardFailure=yes -L 127.0.0.1:8766:127.0.0.1:8766 user@coordinator
```

Use the correct host and verify the server identity through your usual SSH procedure. The client vault and ticket path belong on the editor's computer. Never share a SQLite vault over a network filesystem. The [two-guest recovery drill](OML-RECOVERY.md) used mutual TLS over isolated virtual Ethernet on a single host. Independent hardware and SSH remain untested.

## Decide what to do after a push

| Outcome | Action |
|---|---|
| `current`, exit 0 | The coordinator accepted the edit as current at commit time. Later changes may have advanced the project. |
| `conflict`, exit 3 | The coordinator stored the candidate separately. Keep the receipt. Compare both versions before selecting or combining them. |
| Connection interrupted | Run the same push again. It first asks for a receipt. A matching committed digest avoids another upload. A prepared save retries from its journal. |
| HTTP 507 | Retain the local file and [check the save status](OML-RECOVERY.md) after the coordinator has working space. |
| HTTP 403 | Check expiry, account status, restrictions and revocation. Export the local draft if needed. A new assignment should be based on the current file. |
| HTTP 409 or a digest mismatch | Check local and coordinator records. Do not assume that a different submission was saved. Preserve the local draft. |

The coordinator can inspect `hub history`, `hub edit status` and `hub audit`. Use `hub compare CURRENT_REV CANDIDATE_REV` and check out both to inspect their contents. `hub choose CANDIDATE_REV CURRENT_REV` switches the entire project only when the expected head still matches. Neither version is deleted. For a manual merge, edit the current file with a fresh assignment. No automatic text or timeline merge occurs.

## Access and integrity boundaries

- The ticket is a private bearer credential. Possession grants access to its original file, submission and receipt until expiry or revocation. Protect it like a password. Keep it outside shared packages, logs and version control. The pilot attributes activity to an assigned account. It cannot identify who actually used a copied ticket.
- Tickets expire after 24 hours by default. Set `--ttl` to 1–86,400 seconds. Use `hub sync revoke TICKET_ID` to disable one, or `hub access person editor-a disable` to invalidate the account's tickets. Re-enabling the account does not revive them. Previously downloaded bytes cannot be recalled.
- View, original and metadata restrictions on the assigned base file apply at issuance, access, preparation and final publication. A policy denial blocks use while in force. An expired or revoked submission stays off the project head. A conflicting edit from an authorized ticket remains a distinct revision.
- The coordinator accepts a changed, non-empty file and checks its length and SHA-256. The server determines the base and path. Clients cannot provide package paths, revision identities or project graphs to the submission endpoint. The coordinator rechecks the immutable base before writing. File checksums establish byte integrity. They do not validate content safety or caption semantics.
- The default mode has three operations. GET `/v1/source` returns the assigned bytes. GET `/v1/submission` returns a scoped receipt or pending state. PUT `/v1/submission` submits replacement bytes. It adds no fields to the Open Media List format. The exported packages remain readable without the coordinator, a ticket or Git.

## Release boundary

Use the [compatibility checks](../RUST-PORT.md#compare-sync-implementations) for the Rust and mixed pairs. Run `python3 -m unittest discover -s services/studio -p test_sync.py -v` for the [automated checks](../../services/studio/test_sync.py). They cover simultaneous writers, lock priority, a lost response, changes in access during commit, invalid payloads, retries and backup isolation.

The service is for trusted local and private-network trials. Keep it off public interfaces. There is no hosted authentication layer, distributed lock manager, queue retention policy, automatic background transfer or general-purpose network writeback. The next qualification step is a supervised two-machine run with independently provisioned users and realistic assets. Measure interruptions and disk pressure, verify offboarding, and inspect both recovered revisions before enabling any wider deployment.
