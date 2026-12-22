# Send a selection and verify it on another machine

This development branch adds Open Media List to **Library** and to the Rust CLI. The public RC 8 downloads predate these controls. Use the local build. From the source root with stable Rust, run the following commands. The first build needs Cargo's dependencies.

```sh
cargo build --locked -p kehpt -p kehpt-desktop
target/debug/kehpt-desktop --check-install
target/debug/kehpt oml plan examples/oml-review/Project.ml
target/debug/kehpt oml verify examples/oml-review/Project.ml --brief examples/oml-source/brief.json
target/debug/kehpt oml restore examples/oml-review/Project.ml Received --brief examples/oml-source/brief.json
```

Expect two files and 224,136 bytes in the provided review fixture. The two-shot FFmpeg test pattern has a separate caption file. The example brief illustrates a contract. In an actual trial agree the brief independently. All output directories must be new unless restoring with explicit `--resume`.

## In the desktop

Open **Library → Open Media List**. Choose **Open Media List…** for a received file or **Choose Export Job…** for a trusted local brief or completed album receipt. Inspect the plan before verifying bytes. The optional search directory authorizes scanning local files by size and digest. Choose a new destination. Verification and copying run outside the desktop event loop.

## On the sender's machine

Start from a reviewed, pinned album and a new output path. The shell wildcard below assumes a single receipt in that directory.

```sh
target/debug/kehpt library gather ClientA Gathered --dry-run
target/debug/kehpt library gather ClientA Gathered
target/debug/kehpt oml export Gathered/kehpt-gather-*.json Delivery
```

A gather receipt produces an **inventory** only. A typed handover uses an operator-created JSON brief beside the authorized sources. Start with the [retouch](../integrations/oml/jobs/retouch.json), [conform](../integrations/oml/jobs/conform.json), [archive](../integrations/oml/jobs/archive.json) or [review](../examples/oml-source/brief.json) example. Use forward-slash relative names. A file accepts `path`, `role`, optional `sha256`, `requires`, `derived_from` and `previous`. Review names and embedded metadata for privacy. Keep receipts, briefs and databases private. Only the approved files and Project.ml belong in the delivery.

```sh
target/debug/kehpt oml export examples/oml-source/brief.json First --dry-run
target/debug/kehpt oml export examples/oml-source/brief.json First
target/debug/kehpt oml export examples/oml-source/brief.json Second --parent First/Project.ml
```

Use `--parent` to carry IDs across exports. The previous name defaults to the current spelling. Set `previous` when renaming. Changed bytes or role get a new file ID. Every newly materialized copy gets a fresh copy ID. Two equal hashes alone never merge records. No previous snapshot means a new project. The implementation does not keep an automatic catalogue crosswalk.

## On the receiving machine

A recipient can use the [standalone Python reader](../standards/open-media-list/README.md), the [independent Rust reader](../standards/open-media-list/rust/README.md) or Kehpt. Package locations are relative to the list. For external lists, assign aliases explicitly.

```sh
target/debug/kehpt oml verify standards/open-media-list/examples/Two-Cards.ml --select data/cut.otio --store media=standards/open-media-list/examples/complete/data
target/debug/kehpt oml restore First/Project.ml Recovered --relink AuthorizedCopies
target/debug/kehpt oml restore First/Project.ml Recovered --resume
```

Use the same selection and checklist for verification and restore. The expected set for a selected cut is only its closure. An extra file also fails an exact checklist. The command returns 2 for a completed verification with missing or changed content, undisclosed gaps identified by the brief or incomplete coverage. See `attempts`, `issues`, `changed`, `missing`, `unavailable` and `readyForCopy`. Invalid input or an unsuccessful restore returns a failure. A plan alone reports gaps without reading media. An explicit relink matches content, with no assertion that it came from a particular remote version.

Use stable, private folders on a local filesystem with hard links. The native writer stages and hashes copies, publishes the manifest last and refuses replacement. A failed final publication can leave partial files. Inspect before retrying. Resume reuses only exact files, refuses conflicts and does not remove unrelated files. It is file-level, with no resumption of partially written local files. A checksum is separate from sender authentication and permission to share. A portable rename is recorded for human relinking. No native project files are rewritten. The original detached [Python gather bridge](../integrations/oml/README.md) remains available.

See [companion profiles](../standards/open-media-list/docs/COMPANIONS.md) and the [optional review workspace](../services/studio/README.md).
