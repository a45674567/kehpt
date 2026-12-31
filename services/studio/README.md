# Local review and storage pilot

The [Rust operator CLI](../../docs/RUST-PORT.md) implements all 65 Linux Studio command paths. It includes the browser review server, offline editing, resumable media transfers and a private sync coordinator. The synthetic demo and reference tests use Python. See [how to compare the sync implementations](../../docs/RUST-PORT.md#compare-sync-implementations).

Use one private workspace per trusted team on Linux. The reference environment uses Python 3.11+, SQLite, FFmpeg and FFprobe. Install rclone for remote operations, ExifTool for additional tags, and a compatible FFmpeg encoder for H.264 previews. Build the Rust CLI for the end-to-end tests. From the repository root, start the synthetic demo as follows.

```sh
python3 -m venv .venv
.venv/bin/python -m pip install -r services/studio/requirements.txt
.venv/bin/python services/studio/demo.py
```

Open **@client** for the [branded three-item collection](../../docs/oml/OML-DELIVERY.md). For synchronized video comparison, open the temporary **@director** link printed by the command. Use the @editor link in another profile to [try local mentions and attachments](../../docs/oml/OML-FEEDBACK.md). Choose **Open review** and use **Compare** to see the current monochrome cut beside its colour reference. Play, mark an area, add a time-range comment and approve. The [comparison guide](../../docs/oml/OML-COMPARISON.md) covers invitations, sync limits and restoring an earlier version. Demo data is temporary. `--check` exercises indexing and verification without starting the server. The checked-in example has no real client information.

## Find and deliver media

See the [media guide and measured results](../../docs/oml/OML-MEDIA.md) for reviewed CSV export, metadata precedence, reindexing older workspaces, variable-rate lookup and the search evaluation. Existing saved views remain operator-only unless created with `--shared`. Reindex old workspaces before reviewing media. The new preview checks require integrity records.

## Review production tags and appearances

The [video tagging guide](../../docs/oml/OML-VIDEO-TAGS.md) uses the same sample and workspace. Run `studio tags suggest "$REV" "$FILE"` after annotation and inspect `studio tags list "$REV"`. The tag enters the local index only after approval. Video People search uses manually marked appearances with separately recorded, time-limited permission. It creates no biometric templates or face crops. Studio backups retain production tag decisions and exclude appearance records and permissions.

## Keep a project

Use a private directory outside the checkout. Run the following example from the repository root with the Rust binary. To run the reference instead, activate its virtual environment and replace `target/release/kehpt-studio` with `python services/studio/studio.py` in the helper. The local `publish` operation stores a verified snapshot without uploading it.

```sh
cargo build --release --locked -p kehpt-studio
studio() { target/release/kehpt-studio --vault "$HOME/.kehpt-pilot" "$@"; }
studio publish examples/oml-review/Project.ml --dry-run
studio publish examples/oml-review/Project.ml --budget 1000000
REV=urn:uuid:011f079f-36a8-438f-a5e0-e56b057600c3
FILE=urn:uuid:16c27a45-bb89-48f0-8e4c-3efb8b2bb55b
studio index "$REV"
studio annotate "$REV" "$FILE" examples/oml-source/metadata.json
studio search "$REV" --query timing --save Captions --fields fid start_ms end_ms body
studio search "$REV" --view Captions --csv local-results.csv
studio locate "$REV" "$FILE" 3200 --png Timing.png
studio similar "$REV" examples/oml-source/Sequence.mp4 --at 4
studio invite "$REV" --files "$FILE" --role approver --hours 2 --password --title "Timing review"
studio serve
```

The invitation returns an ID and a secret fragment. Append the fragment, including its hash sign, to `http://127.0.0.1:8765/` on this computer. Use separate browser profiles for simultaneous reviewers. Keep passwords and invitations private. The server accepts loopback only. No public access, remote identity provider or cloud subscription is configured.

- **Index** derives posters, streaming proxies, waveform images for clips with audio, shot times, and technical tags. ExifTool adds local EXIF/IPTC/XMP when installed. Similarity compares 8×8 RGB samples from up to 120 shot starts. Color resemblance is a rough ranking. This pilot does not identify people. Caption and speech spans come from an approved JSON file. The desktop's existing speech and visual model features remain separate.
- **Annotate** replaces local metadata overrides, non-shot spans and typed custom fields for that version. Input times are seconds. Review events use milliseconds. No claim of frame-accurate variable-rate conform is made. Proxies and renders are local derivations. The review page does not display private catalogue fields.
- **Workspace policies** can narrow active review links across drives, projects, folders or files. The [delivery guide](../../docs/oml/OML-DELIVERY.md) explains access checks and sharing explicitly approved metadata.
- **Permissions** cover the selected IDs on one review revision. Each optional `--compare FILE REFERENCE_REV REFERENCE_FILE` adds one read-only preview to that invitation. A viewer plays previews. Reviewers can reply and mark regions. Approvers record decisions. Staff can post internal notes. Original access and an explicit proxy download button require separate options. Anything a recipient can play can also be recorded. Revocation blocks subsequent server requests, with no recall of previously delivered bytes.
- **Review** keeps decision history by revision, file, checksum and invitation. Select **Refresh** to load other comments. `studio access grant ID disable` revokes sessions. Re-enable with `enable`. `studio feedback "$REV" events.json` omits internal conversations. Add `--internal` only for trusted operators or `--markers` for generic CSV timing exchange. Keep the JSON to retain annotations and links. No native Premiere plug-in is bundled.
- **Automation** keeps a private audit history and queues non-internal event references. `studio notify` sends to one operator-configured HTTPS endpoint using `KEHPT_WEBHOOK_URL` and a secret of at least 32 characters in `KEHPT_SIGNING_KEY`. Optional `--slack` changes the payload format. The receiver must check the SHA-256 HMAC of the exact body and deduplicate the event ID. There is one shared queue and delivery is at least once. Do not use this command without permission to send. The automated tests do not send messages.
- **Identity** supports optional signed bearer validation for named accounts and a limited SCIM User interface. Only the Python implementation and the comparison tests need `identity-requirements.txt`. Configure the same HTTPS issuer, audience and pinned RSA public key file in `KEHPT_OIDC_ISSUER`, `KEHPT_OIDC_AUDIENCE` and `KEHPT_OIDC_PUBLIC_KEY` for invite and serve. Use `studio access person SUBJECT enable` before `invite --account SUBJECT`. With identity configured, an API client must supply the matching bearer token at session creation. The demo page supports invitation-only sessions. A separate high-entropy `KEHPT_SCIM_SECRET` enables bearer-authenticated POST, GET and PUT under `/scim/v2/Users`. Deactivating a subject disables their invitations. No SAML login, browser redirect flow, key discovery or complete SCIM implementation is claimed.

## Save a working file

The [edit guide](../../docs/oml/OML-EDITS.md) covers time-limited local leases, offboarding and conflict review. Use `edit begin` on the current revision, then `edit save` for one sidecar, document or timeline. If interrupted, inspect `edit status` and use `edit recover` for a prepared candidate. Exit code 3 means the save was retained as a conflict. Try `python3 services/studio/rehearse_edits.py CaptionTrial` to export both outcomes and their original. Remote mounts remain read-only.

## Exchange a file between workspaces

Use the [offline exchange guide](../../docs/oml/OML-SYNC.md) for one-file tickets and a separate coordinator that defaults to loopback. For [private-network sync](../../docs/oml/OML-SECURE-SYNC.md), use mutual TLS with a separate certificate and key on each endpoint. The ticket still determines file access. An editor can fetch a sidecar or document, queue one revision without a connection and push after reconnecting. A competing submission returns exit code 3 and a retained revision. Tickets and queued drafts stay out of backups. Protect credential files and retain independent copies of drafts. Run `python3 services/studio/rehearse_sync.py OfflineTrial` to try both reconnect orders with synthetic captions.

For a larger file or an original, [enable resumable media transfers](../../docs/oml/OML-MEDIA-SYNC.md) with `--media-limit BYTES`. Run `python3 services/studio/rehearse_media.py` to interrupt a WAV download and upload, recover the queued edit and verify both packages without Git. The editor cache and coordinator can reuse unchanged blocks. Published revisions remain complete independent copies.

For HTTP 507, a lost response or an interrupted publication, follow the [recovery checklist](../../docs/oml/OML-RECOVERY.md). It includes a reproducible two-guest fault drill using isolated virtual disks.

## Storage and recovery

```sh
studio history
studio verify "$REV"
studio checkout "$REV" Recovered
studio handover "$REV" Delivery
studio backup RecoveredWorkspace
studio compare OLD_REV NEW_REV
studio choose SELECTED_REV EXPECTED_CURRENT_REV
studio pull REMOTE PROJECT_PREFIX --budget 5000000000 --dry-run
studio pull REMOTE PROJECT_PREFIX --budget 5000000000 --expect "$TRUSTED_LIST_SHA256"
studio pin-status "$REV"
studio costs status
studio mount "$REV" EMPTY_FOLDER --cache-bytes 1000000000
studio remote-mount REMOTE PROJECT_PREFIX EMPTY_FOLDER --cache-bytes 1000000000
```

An authorized operator can use `handover` to create a full offline delivery, including the exact snapshot under `Package/`, non-internal review history in `Feedback.json` and checksums in `Receipt.json`. Verify the receipt through a trusted channel. It is a full revision export. Never give it to a preview-only guest. The service database and grant tokens stay local. Add `--attachments` to the handover command to include public comment files. Follow the [offline verification guide](../../docs/oml/OML-FEEDBACK.md#deliver-and-verify-offline) to check the delivery against a trusted receipt hash.

The workspace accepts complete packages. Use only authorized and trusted content with local media decoders. Indexed packages use immutable directories and a transactional head pointer. Parallel edits retain both child snapshots and require explicit resolution. Retrying a publication rechecks existing data. Backup writes a separate verified workspace, including private notes and indexes. Wait for `backup.complete`, keep the backup private and rerun `index` after recovery. Reissue access grants. The backup is unencrypted and requires protected storage.

Follow the [storage exercise](../../docs/oml/OML-STORAGE.md) to estimate a delivery, set a monthly USD limit, retry a transfer and check a pin offline. `--budget` caps the declared media bytes. The optional monthly limit covers modeled rclone commands and requested bytes including manifest reads, dry runs and failed attempts. It cannot cap provider invoices. Get the SHA-256 of the complete list from a trusted source for `--expect`. A new pull rechecks the list before publication. Allow space for cached parts, temporary copies and the final package.

For scoped remote reads, follow the [verified drive guide](../../docs/oml/OML-DRIVE.md). A sender creates a detached block map with `drive-map`. Use `drive-warm` to preload a shot and `drive` to serve only the mapped revision on loopback. Use `--offline` for a cache-only check. Protect the private session URL. Only a full pin guarantees a complete local project.

Mount commands return their argument plan by default. Add `--execute` only on a configured rclone/FUSE host. Run a separate process per drive with an empty mount directory. Each gets an isolated cache. Cache targets are soft limits. The older `remote-mount` exposes the whole named prefix read-only and does not verify objects while streaming. Use a least-privilege remote and a prefix containing only intended files. Use `pull` and `verify` for integrity. No writable mount or multi-user writeback is enabled.

**Deployment boundary.** This pilot has trusted local operators and a loopback browser. Harden isolation, proxy delivery, secret storage, throttling, logging, retention, database management and external identity before exposing any service. Review [test coverage and release gaps](../../docs/IMPLEMENTATION-STATUS.md).
