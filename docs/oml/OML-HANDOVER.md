# Send a selection and verify it on another machine

Desktop RC 9 includes Open Media List in **Library** and the Rust CLI. The following examples use a source build. From the source root with stable Rust, run the following commands. The first build needs Cargo's dependencies.

```sh
cargo build --locked -p kehpt -p kehpt-desktop
target/debug/kehpt-desktop --check-install
target/debug/kehpt oml plan examples/oml-review/Project.ml
target/debug/kehpt oml verify examples/oml-review/Project.ml --brief examples/oml-source/brief.json
target/debug/kehpt oml restore examples/oml-review/Project.ml Received --brief examples/oml-source/brief.json
```

Expect two files and 224,136 bytes in the provided review fixture. The two-shot FFmpeg test pattern has a separate caption file. The example brief illustrates a contract. In an actual trial agree the brief independently. All output directories must be new unless restoring with explicit `--resume`.

For an archive handover, [compare BagIt and RO-Crate](OML-CONVERSION.md) before exporting. To estimate temporary storage without copying the sample, run `target/debug/kehpt oml convert bagit plan examples/oml-review/Project.ml` on Linux.

## In the desktop

Source builds also support [editable photo films](../FILM.md#send-an-editable-film-on-main).

Open **Library → Open Media List**. Choose **Export Album…** to select a saved album, **Choose Export Job…** for your own local brief or completed gather, or **Open Media List…** to receive a package. Use **Inspect** for a file list and **Verify Files** for a byte check. Choosing a search directory authorizes scanning it by size and digest.

Choose a new folder under an existing parent, then preview the transfer. Review the file count, paths, portable renames and any reused files before confirming. Changing the inputs clears the preview. A changed plan on disk requires a new check. Verification and staging run outside the desktop event loop. Stop takes effect at a checkpoint between files. Let publication finish before disconnecting any drive.

## Direct album export

Start with a pinned album. Keep the output separate from the catalogue and every indexed drive. From a terminal, first inspect the saved albums and preview the export.

```sh
target/debug/kehpt library overview
target/debug/kehpt library export-oml ClientA Delivery --dry-run
```

The preview hashes every pinned member and returns a local `planToken`. Review the report and replace `TOKEN` below with its value. The desktop handles this step automatically. The CLI also supports direct export without a preview when you omit `--expect`.

```sh
target/debug/kehpt library export-oml ClientA Delivery --expect TOKEN
target/debug/kehpt oml verify Delivery/Project.ml
target/debug/kehpt library export-oml ClientA Delivery2 --dry-run
```

Each export is an inventory of the exact pinned files. Check visible relative names, numeric drive folders, original spellings and embedded media metadata before sharing. Album names, drive labels and absolute catalogue paths stay local. For required sidecars, audio or edit dependencies use a job brief. The inventory makes no promise about completeness for an editor.

| Change | Effect on the next direct export |
|---|---|
| Same album, same catalogue asset and same bytes | Same project, asset and file IDs. Each package gets a new revision, a parent link after the first export, and fresh copy IDs. |
| Source bytes change | Export stops. Rescan, independently check the replacement and confirm with `library pin ALBUM ASSET --digest SHA256`. The asset retains its ID and the replacement gets a new file ID. |
| Different asset with the same bytes | Separate asset and file IDs. A digest alone never merges selections. |
| Different album name or new catalogue | Separate project and IDs. Reusing a previous album name in the same catalogue continues that project. Back up the catalogue to retain the mapping. |
| Asset renamed and rescanned as a new record | No inferred identity. Use the explicit job workflow with `previous` for planned renames. |

The two mapping tables are private to Kehpt. A preview works before upgrading a catalogue that already supports album pins. A write adds the tables. Hashing and staging run outside the catalogue writer lock. Immediately before publication the engine locks the catalogue and rechecks the selection, pins and prior revision. Competing exports based on the same head cannot both advance it. Publication and database commit are separate operations. A crash between them can leave a valid package whose revision the catalogue has not recorded. Preserve it and inspect the next preview’s parent before distributing another revision.

## Job briefs and previous gathers

For a pre-existing receipt use the original gather directory. This example assumes one receipt.

```sh
target/debug/kehpt library gather ClientA Gathered --dry-run
target/debug/kehpt library gather ClientA Gathered
target/debug/kehpt oml export Gathered/kehpt-gather-*.json Delivery
```

A gather receipt produces an **inventory** only. A typed handover uses an operator-created JSON brief beside the authorized sources. Start with the [retouch](../../integrations/oml/jobs/retouch.json), [conform](../../integrations/oml/jobs/conform.json), [archive](../../integrations/oml/jobs/archive.json) or [review](../../examples/oml-source/brief.json) example. Use forward-slash relative names. A file accepts `path`, `role`, optional `sha256`, `requires`, `derived_from` and `previous`. Review names and embedded metadata for privacy. Keep receipts, briefs and databases private. Only the approved files and Project.ml belong in the delivery.

```sh
target/debug/kehpt oml export examples/oml-source/brief.json First --dry-run
target/debug/kehpt oml export examples/oml-source/brief.json First
target/debug/kehpt oml export examples/oml-source/brief.json Second --parent First/Project.ml
```

Use `--parent` to carry IDs across exports. The previous name defaults to the current spelling. Set `previous` when renaming. Changed bytes or role get a new file ID. Every newly materialized copy gets a fresh copy ID. Two equal hashes alone never merge records. For briefs and receipts, omitting the parent starts a new project. Only direct album exports update the catalogue mapping. Both job exports and restores support the same `--dry-run` and `--expect TOKEN` sequence. Tokens detect changes to a reviewed plan. They grant no permissions.

## On the receiving machine

A recipient can use the [standalone Python reader](../../standards/open-media-list/README.md), the [independent Rust reader](../../standards/open-media-list/rust/README.md) or Kehpt. Package locations are relative to the list. For external lists, assign aliases explicitly.

```sh
target/debug/kehpt oml verify standards/open-media-list/examples/Two-Cards.ml --select data/cut.otio --store media=standards/open-media-list/examples/complete/data
target/debug/kehpt oml restore First/Project.ml Recovered --relink AuthorizedCopies
target/debug/kehpt oml restore First/Project.ml Recovered --resume
```

Use the same selection and checklist for verification and restore. The expected set for a selected cut is only its closure. An extra file also fails an exact checklist. The command returns 2 for a completed verification with missing or changed content, undisclosed gaps identified by the brief or incomplete coverage. See `attempts`, `issues`, `changed`, `missing`, `unavailable` and `readyForCopy`. Invalid input or an unsuccessful restore returns a failure. A plan alone reports gaps without reading media. An explicit relink matches content, with no assertion that it came from a particular remote version.

### Recover after disconnection

Ordinary `--resume` checks the source for every file. If part of the source is offline, explicitly allow complete files already at the destination to satisfy the list. Keep the destination outside package data and mapped source folders.

```sh
target/debug/kehpt oml restore First/Project.ml Recovered --resume --reuse-verified --dry-run
target/debug/kehpt oml restore First/Project.ml Recovered --resume --reuse-verified --expect TOKEN
```

Review `reused` and `toCopy`. A matching destination is checked against the declared size, SHA-256 and any SHA-512. A bad file or link blocks the operation. Missing destination files still require a verified copy. The engine checks retained files again before publishing. This operation leaves the original package untouched. Use `oml verify` separately to assess that package.

Use stable, private folders on a local filesystem with hard links. The native writer stages and hashes copies, publishes the manifest last and refuses replacement. A failed final publication can leave partial files. Inspect before retrying. Resume reuses only exact files, refuses conflicts and does not remove unrelated files. It is file-level, with no resumption of partially written local files. A checksum is separate from sender authentication and permission to share. A portable rename is recorded for human relinking. No native project files are rewritten. The original detached [Python gather bridge](../../integrations/oml/README.md) remains available.

See [companion profiles](../../standards/open-media-list/docs/COMPANIONS.md) and the [optional review workspace](../../services/studio/README.md).
