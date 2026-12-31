# Studio in Rust

The Linux `kehpt-studio` executable can keep, restore and edit an Open Media List package offline. It implements **all 65 Studio operator command paths**, including the sync client and coordinator. The inventory compares command names. Workflow tests assess compatibility separately. A second binary, `kehpt-verify-delivery`, checks an exported package without a vault.

## Try a round trip

Use the repository root and a recent stable Rust toolchain. The locked dependencies require Rust 1.88 or newer. For a prebuilt bundle, skip the build and set `studio_bin="$PWD/kehpt-studio"`.

```sh
cargo build --locked --release -p kehpt-studio
studio_bin="$PWD/target/release/kehpt-studio"
```

Make a disposable private directory on a supported Linux filesystem. The vault and checkout must be separate directories.

```sh
work=$(mktemp -d)
studio() { "$studio_bin" --vault "$work/vault" "$@"; }
rev=urn:uuid:011f079f-36a8-438f-a5e0-e56b057600c3
studio publish examples/oml-review/Project.ml --dry-run
studio publish examples/oml-review/Project.ml --budget 224136
studio verify "$rev"
studio history
studio checkout "$rev" "$work/restored"
cmp examples/oml-review/Project.ml "$work/restored/Project.ml"
cmp examples/oml-review/data/Sequence.mp4 "$work/restored/data/Sequence.mp4"
cmp examples/oml-review/data/Captions.srt "$work/restored/data/Captions.srt"
studio backup "$work/recovery"
"$studio_bin" --vault "$work/recovery" pin-status "$rev"
```

For an edit, run `studio access person alice enable` and then
`studio edit begin "$rev" data/Captions.srt --editor alice`. Change the restored captions with a text editor. Use the returned ID in `studio edit save ID "$work/restored/data/Captions.srt"`. Run `studio compare "$rev" NEW_REVISION` using the returned revision to inspect the replacement and updated dependencies. The original remains available.

A prepared save survives loss of the working copy. Check `studio edit status ID` and run `studio edit recover ID` to finish a prepared save or retrieve a receipt. An open edit still needs the working copy. A late save can leave a conflict. Compare the revisions before using `studio choose NEW_REVISION EXPECTED_HEAD`. The expected head prevents replacing someone else's more recent work. See [local editing](oml/OML-EDITS.md).

## Work with an offline editor

Follow the [two-terminal example](oml/OML-SYNC.md#try-a-manual-exchange) with a fresh project. The coordinator issues a private ticket for one sidecar or document up to 16 MiB. The editor fetches it, queues a change offline and pushes after reconnecting. If another editor has already advanced the project, compare the competing revisions. The coordinator preserves both.

For larger files or originals, the coordinator can specify [a media limit](oml/OML-MEDIA-SYNC.md) up to 64 GiB. The largest test used 1 GiB of audio. Two changes required an 8 MiB upload and a repeated push sent zero file bytes. Each new revision still needs space for a complete local package.

Keep the ticket outside the project and protect it like a password. Use [mutual TLS](oml/OML-SECURE-SYNC.md) on a private network. Backups omit queued drafts, so keep a separate working copy or use `sync export` to recover one.

## Index the example and find a frame

Continue in the disposable vault above. Install FFmpeg and FFprobe with libx264 and AAC support. ExifTool is optional. No model, Python runtime or external service is needed for this sequence.

```sh
clip=urn:uuid:16c27a45-bb89-48f0-8e4c-3efb8b2bb55b
studio index "$rev"
studio annotate "$rev" "$clip" examples/oml-source/metadata.json
studio search "$rev" --query sound
studio locate "$rev" "$clip" 1333 --png "$work/frame.png"
studio similar "$rev" examples/oml-review/data/Sequence.mp4 --at 1 --limit 3
studio tags suggest "$rev" "$clip"
studio tags list "$rev"
studio metadata "$rev" "$clip"
studio share-fields "$rev" "$clip" --fields custom.project width height
```

The example has two captions. The sound query finds the caption from 3,200 to 5,800 ms. A lookup at 1,333 ms selects frame 31 at 31/24 seconds. The tag queue contains four suggestions. A suggestion becomes searchable after an operator approves it with `studio tags decide ID approve`. Changing its supporting text invalidates the decision.

The last command previews the exact fields that a shared view could show. Inspect the values, then repeat it with `--expect TOKEN` using the returned `planToken` to record local approval. Inspect the projection with `studio search "$rev" --shared`. Clear approval with `studio share-fields "$rev" "$clip" --clear`. Local search and CSV exports may contain private information. Keep them separate from shared output.

### Media behavior

- Indexing commits each completed asset separately. A failed decoder leaves successful siblings available. A retry checks the recipe and hashes of the generated files before reusing them. Cached media and the SQLite catalogue remain local. Rebuilding a video with a different frame map removes its appearance permissions.
- Each frame record holds the original and proxy presentation timestamps. The reader verifies the frame map and proxy, then searches the timestamp pairs using exact fractional clocks. The PNG export decodes the original in presentation order and only accepts a new external filename.
- Search includes local metadata, transcript text, shot boundaries and approved tags. Visual comparison ranks 8×8 RGB samples from up to 120 shot starts. See [media and search](oml/OML-MEDIA.md) for limits.
- Appearance search requires documented permission for a specific revision, clip and pseudonym, followed by manual review of each interval. It stores no biometric template. Withdrawal removes the dependent marks. Expiry is enforced on the next appearance command. See [video permissions](oml/OML-VIDEO-TAGS.md).
- Work on trusted media in this pilot. External codecs run with the operator's local privileges. Long recordings need temporary disk space for timestamp streams. Extracted metadata depends on the installed version of ExifTool.

## Review a clip in a browser

Continue with the indexed clip above. These commands create a local invitation for one file and start the Rust review server. They do not send the invitation anywhere.

```sh
studio invite "$rev" --files "$clip" --role approver --hours 2 --title "Timing review"
studio serve --port 0
```

The first command prints a secret `fragment` beginning with `#`. Append that whole value to the local `url` printed by the second command. Open the combined address on the same computer and choose **Open review**. To try approval, pause on a frame, post a comment, then approve the cut. Press Ctrl+C in the terminal to stop serving. Port zero selects an available port. The default is 8765.

The executable includes the current HTML and JavaScript client. The server runs without Python or a separate web directory. It binds to IPv4 loopback only. Keep the fragment private and use separate browser profiles for separate reviewers. To invalidate the link and its sessions, run `studio access grant INVITATION_ID disable` with the ID returned by `invite`. Stopping the server alone preserves unexpired sessions.

- Browser access is tied to a revision. The server checks the account, session, current policy and requested file. Denying one reference leaves the remaining comparison slots in place. Metadata changes require renewed approval for sharing.
- Each event ID can be submitted repeatedly with the same content. A changed retry returns HTTP 409. Approval checks both the current preview and original. A damaged file blocks new approval with HTTP 412. Internal threads stay out of public exports and notification queues.
- Invitations support a password prompt and optional named accounts. The [identity guide](../services/studio/README.md) describes the pinned issuer key and SCIM user subset. Keep the service local to a trusted workstation. No public hosting or single sign-on redirect is included.

## Read media and verify a handover

The [drive guide](oml/OML-DRIVE.md) shows how to read part of a remote clip. To try the same commands offline, use the pinned example from the first section. The map stores a copy of the list and hashes of the media blocks. Keep it separate from the package. The `.ml` bytes stay unchanged.

```sh
studio drive-map examples/oml-review/Project.ml "$work/map.json" --block-bytes 65536
seal=$(sha256sum "$work/map.json" | cut -d' ' -f1)
studio drive-warm example clips "$work/map.json" data/Sequence.mp4 \
  --expect "$seal" --cache-bytes 65536 --offline
```

Here the entire movie comes from a verified pin. Without a pin, offline reads need the requested blocks in the cache. Obtain the expected digest for a remote map from a trusted sender.

A handover includes **all files in the revision**, even when a reviewer could only see a preview. It omits internal threads. The optional `--attachments` switch includes public comment files with their original bytes and any embedded metadata. Review the contents before sharing.

```sh
studio handover "$rev" "$work/delivery" --attachments
sha256sum "$work/delivery/Receipt.json"
"$(dirname "$studio_bin")/kehpt-verify-delivery" "$work/delivery"
```

This checks internal consistency. For a delivery you receive, pass `--receipt-sha256 "$EXPECTED"` with the sender's digest obtained through an independent trusted channel. Check `attachmentsOmitted` in the result. See [feedback and handover](oml/OML-FEEDBACK.md) for the review workflow.

## What runs where

| Area | Rust commands | Dependencies and limits |
| --- | --- | --- |
| Local packages | publish, history, verify, pin-status, compare, choose, checkout, backup | Uses the independent Rust OML reader and bundled SQLite. No Git, network or interpreter is needed. |
| Local edits | edit begin, status, renew, release, save, recover | Sidecars, documents and edits. Confirm dependencies for edits. Local operations reject remote tickets. |
| Sync coordinator | sync issue, revoke, prune, serve | One authorized file per ticket. Default loopback HTTP. Private IPv4 requires mutual TLS. |
| Sync editor | sync fetch, queue, list, export, trim-cache, status, push | Work offline between fetch and push. Media mode resumes verified 4 MiB blocks. |
| Access and auditing | access, audit | Operators manage people and existing review grants. |
| Media | index, locate, similar | FFmpeg and FFprobe for indexing, FFmpeg for visual search and PNG extraction. Existing frame maps can be queried without a decoder. |
| Catalogue | annotate, metadata, share-fields, search | Local SQLite, scoped approvals and CSV export. |
| Tag review | tags suggest, list, decide | Uses operator-provided speech and captions. |
| Private appearances | people grant, list, mark, find, unmark, withdraw, forget | Uses consent records and manually reviewed intervals. |
| Review restrictions | policy list, drives, assign, unassign, deny, remove, explain | Rules narrow invitations. The review server reapplies them on each request. |
| Browser review | serve | Loopback only. Includes the browser client, verification of signed account tokens and optional SCIM user provisioning. |
| Drive | drive-map, drive-warm, drive | Private loopback streaming with verified blocks. Requires rclone for origin reads and FUSE for an actual filesystem mount. |
| Review operations | invite, feedback, handover, notify | Creating an invitation is local. Keep the returned token private. Only an explicit notify command posts queued events to an operator-configured HTTPS endpoint. |
| Storage costs | costs set, status, forecast | USD decimal strings, integer accounting and a UTC monthly ceiling for modeled pull charges. |
| Remote storage | pull, mount, remote-mount | Requires rclone for pulls and executing mounts. Mount plans work offline. Mount execution needs FUSE. |

Commands write JSON on success. A failed pin check or an index with failed files exits 2. An edit save, recovery or sync push with a retained conflict exits 3. Inspect the JSON on these exits. Ordinary operational errors go to stderr and exit 1. Invalid CLI arguments can also exit 2 with usage text on stderr.

### Portability and trust

- The `.ml` file and media are ordinary portable files. The operator database, permissions, leases and credentials stay outside the package. There is no wire format change. Use the [standalone reader](../standards/open-media-list/rust) for recovery without Studio.
- Use one trusted local operator environment per vault. The vault root must belong to the operator, with no group or other access. Edits require one local Linux mount with ext4, XFS, Btrfs, ZFS or overlay and readable mount data in /proc. Test on a disposable copy first.
- Rust embeds [schema.sql](../services/studio/schema.sql). The Python implementation reads that file alongside its modules. Both use the same publication lock, SQLite transactions, package seals and edit receipts. Keep schema.sql with any separately copied Python installation.
- Backup copies verified revisions and selected metadata. It excludes active grants, credentials, sessions, unfinished edits, private appearance records and sync queues. Keep the backup private. Use the completion marker and verify the copy before relying on it. Reindex previews after restore.
- Remote reads are explicit. A pull dry run reads the manifest and can incur charges. Configure rates before the first read to enforce a modeled limit. Failed operations retain their reservations. The byte budget covers declared media. Provider bills, local scratch space and mount traffic require separate controls. A mount is a streaming view. Use pin-status for offline assurance. See [storage](oml/OML-STORAGE.md).

## Reproduce the checks

```sh
cargo fmt -p kehpt-studio --check
cargo clippy --locked -p kehpt-studio --all-targets -- -D warnings
cargo test --locked -p kehpt-studio
```

The offline CLI tests clear PATH. They exercise lost working files, rollback after a package rename, revoked and racing leases, corruption, backup filtering, read-only mount plans, policy inheritance and cost calculations. A separate unit test opens twelve database connections competing for three reservations.

To include cross-implementation checks, install FFmpeg, FFprobe, ExifTool, rclone, MLT (`melt`) and the [Studio reference environment](../services/studio/README.md). Activate its Python environment on PATH and run the following from the repository root.

```sh
cargo build --locked -p kehpt
cargo test --locked -p kehpt-studio -- --include-ignored
```

Drive tests use a temporary rclone alias. They cover concurrent reads, truncation, eviction, corrupt blocks, an offline restart and an MLT render compared with local video and audio. Each delivery verifier reads the other implementation's output. Notification tests use a simulated receiver and check signatures and retries. Reference tests compare JSON results, switch writers after a failed publish in both directions and check shared policy, rates, media caches and review records. Media tests cover 82 boundaries on a 41-frame variable-rate clip, delayed audio, frame export, a damaged sibling, Unicode approval tokens, private photo tags and permission expiry. These checks simulate transaction failure. They do not establish physical power-loss safety, real provider behavior, FUSE operation or performance parity.

### Compare browser implementations

The same scenarios can exercise the Rust process or the Python reference. Install the identity requirements for the synthetic issuer test. The last command also requires Playwright and Chromium. Set `KEHPT_BIN` and `KEHPT_REVIEW_BIN` to absolute paths if your Cargo target directory differs.

```sh
python3 -m pip install -r services/studio/identity-requirements.txt
cargo build --locked -p kehpt-studio
export KEHPT_REVIEW_BIN="$PWD/target/debug/kehpt-studio"
(
  cd services/studio
  python3 -m unittest -v test_compare test_delivery test_feedback test_identity \
    test_studio.Studio.test_scoped_review test_studio.Studio.test_offboarding \
    test_timing.Timeline.test_corruption_repair_and_no_unverified_playback \
    test_tagging.VideoReview.test_no_identity_in_views_grants_delivery_or_backup
  python3 test_browser.py
)
unset KEHPT_REVIEW_BIN
```

The fixture starts the Rust server with an empty executable search path. The test driver generates disposable packages and accounts. One test switches servers in both directions between signing in, posting a comment with an attachment, retrying and signing out. Without `KEHPT_REVIEW_BIN`, the scenarios use the reference server and skip the two-server exchange.

### Compare sync implementations

Use the reference environment above and OpenSSL 3 for disposable certificates.

```sh
cargo build --locked --release -p kehpt-studio
python3 services/studio/check_sync.py "$PWD/target/release/kehpt-studio"
```

This compares the command inventory, then runs 16 scenarios with the Rust coordinator and three with each mixed pairing. They include TLS identity checks, interrupted media transfers, replay and independent package verification. Each pairing also runs both caption reconnect orders and checks that a revoked editor can recover a draft locally. Python drives the scenarios and creates fixtures. The native CLI tests separately run both peers with an empty PATH and simulate a full database and failures during publication.

## Recover with a standalone executable

Use [the offline guide](oml/OML-PACKAGES.md) to inventory a folder, detach a list, inspect its graph or recover a verified selection. The bundled Rust executable also accepts a parent list and can rebuild a fully embedded package. Linux checks cover all 85 manifest cases and 21 fault scenarios from the kit.

## Prepare a timeline for handover

The [Rust timeline guide](oml/OML-TIMELINES.md) covers OTIO and MLT discovery, trusted Blender scan reports, offline package creation and an independent OTIO audit during restore. The standalone tool can inspect and gather edits with an empty PATH.

## Convert a package for an archive

Use [the archive guide](oml/OML-CONVERSION.md) for the standalone Rust converter and `kehpt oml convert`. BagIt, RO-Crate and ASC MHL each support plan, export, import and round-trip reports. The reframe command switches between native versions 0.3, 0.4 and 0.5 without rewriting records. The legacy commands import and export 0.1 and 0.2 packages. They preserve file identities and create fresh verification evidence for each new local copy. All conversions work without the Studio vault, Python or Git. The Python bridges remain independent interoperability checks.

## Remaining migration

- Check the remaining optional git-annex and DataLad storage adapters against the independent kit. Blender still supplies its own scan report through the host adapter.
- The review page still uses HTML and JavaScript. Studio's vault and filesystem checks target Linux. The Windows and macOS distributions require their own verification.
- Repeat the storage and network recovery trials on independent machines. Follow the [release gates](feature-coverage.md) for installer upgrades, rollback, representative camera files and offline recovery before retiring reference code or declaring a full Rust release.
