# Studio in Rust

The Linux `kehpt-studio` executable can keep, restore and edit an Open Media List package offline. It implements **29 of the 65 command paths** in the Studio operator CLI. This measures command coverage only. The web server, media pipeline and sync protocol account for much of the remaining work.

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

A prepared save survives loss of the working copy. Check `studio edit status ID` and run `studio edit recover ID` to finish a prepared save or retrieve a receipt. An open edit still needs the working copy. A late save can leave a conflict. Compare the revisions before using `studio choose NEW_REVISION EXPECTED_HEAD`. The expected head prevents replacing someone else's more recent work. See [local editing](OML-EDITS.md).

## What runs where

| Area | Rust commands | Dependencies and limits |
| --- | --- | --- |
| Local packages | publish, history, verify, pin-status, compare, choose, checkout, backup | Uses the independent Rust OML reader and bundled SQLite. No Git, network or interpreter is needed. |
| Local edits | edit begin, status, renew, release, save, recover | Sidecars, documents and edits. Confirm dependencies for edits. Local operations reject remote tickets. |
| Access and auditing | access, audit | Operators manage people and existing review grants. |
| Review restrictions | policy list, drives, assign, unassign, deny, remove, explain | Rules narrow invitations. The existing Python review service enforces them when serving browser requests. |
| Storage costs | costs set, status, forecast | USD decimal strings, integer accounting and a UTC monthly ceiling for modeled pull charges. |
| Remote storage | pull, mount, remote-mount | Requires rclone for pulls and executing mounts. Mount plans work offline. Mount execution needs FUSE. |

Commands write JSON on success. A failed pin check exits 2. An edit save or recovery with a retained conflict exits 3. Inspect the JSON on these exits. Ordinary operational errors go to stderr and exit 1. Invalid CLI arguments can also exit 2 with usage text on stderr.

### Portability and trust

- The `.ml` file and media are ordinary portable files. The operator database, permissions, leases and credentials stay outside the package. There is no wire format change. Use the [standalone reader](../standards/open-media-list/rust) for recovery without Studio.
- Use one trusted local operator environment per vault. The vault root must belong to the operator, with no group or other access. Edits require one local Linux mount with ext4, XFS, Btrfs, ZFS or overlay and readable mount data in /proc. Test on a disposable copy first.
- Rust embeds [schema.sql](../services/studio/schema.sql). The Python implementation reads that file alongside its modules. Both use the same publication lock, SQLite transactions, package seals and edit receipts. Keep schema.sql with any separately copied Python installation.
- Backup copies verified revisions and selected metadata. It excludes active grants, credentials, sessions, unfinished edits, private appearance records and sync queues. Keep the backup private. Use the completion marker and verify the copy before relying on it. Reindex previews after restore.
- Remote reads are explicit. A pull dry run reads the manifest and can incur charges. Configure rates before the first read to enforce a modeled limit. Failed operations retain their reservations. The byte budget covers declared media. Provider bills, local scratch space and mount traffic require separate controls. A mount is a streaming view. Use pin-status for offline assurance. See [storage](OML-STORAGE.md).

## Reproduce the checks

```sh
cargo fmt -p kehpt-studio --check
cargo clippy --locked -p kehpt-studio --all-targets -- -D warnings
cargo test --locked -p kehpt-studio
```

The offline CLI tests clear PATH. They exercise lost working files, rollback after a package rename, revoked and racing leases, corruption, backup filtering, read-only mount plans, policy inheritance and cost calculations. A separate unit test opens twelve database connections competing for three reservations.

To include cross-implementation checks, install rclone and the [Studio reference environment](../services/studio/README.md). Activate its Python environment on PATH and run the following from the repository root.

```sh
cargo test --locked -p kehpt-studio -- --include-ignored
```

The rclone test uses a temporary local alias and the synthetic clip. Two reference tests compare JSON results, switch writers after a failed publish in both directions and check policy and rate sharing. These checks simulate transaction failure. They do not establish physical power-loss safety, real provider behavior, FUSE operation or performance parity.

## Remaining migration

| Work | Current owner | Acceptance check |
| --- | --- | --- |
| Frame lookup, indexing, annotation, metadata, field sharing, search and similarity | Python media and catalogue modules | Compare variable-rate timestamps, approved field values, private data exclusion, search results and original-frame exports. |
| Three tag commands and seven appearance commands | Python tagging module | Preserve review evidence and expiry, withdrawal and erasure across implementations. |
| Drive mapping, streaming and warming | Python drive service | Verify byte ranges, cache bounds and recovery from interrupted reads. |
| Eleven sync commands | Python sync client and server | Cross-connect each client and server, verify ticket revocation and certificate checks, then repeat the network and storage failure drills. |
| Invitations, browser review, feedback, notifications and handover | Python web service and browser client | Verify identity, scoped access, private feedback and exported files with existing browser tests. |

After Studio reaches parity, check the remaining application entry points, packaging and conversion tools for runtime dependencies. Keep the independent format implementations as interoperability checks. Follow the [release gates](../GOALS.md) before retiring reference code or declaring a full Rust release.
