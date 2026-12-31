# Export a gathered Kehpt album

For the embedded package, use the [new native workflow](../../docs/oml/OML-HANDOVER.md). This developer prototype reads the [native gather receipt](../../crates/desktop/kehpt/src/transfer.rs) produced by [the album command](../../crates/desktop/kehpt/src/library.rs). It exports a detached **file inventory**. Media stay where Kehpt gathered them. Run on Linux with Python 3.10+ from the repository root. Use a trusted local receipt and stable directories. Never accept a receipt from a remote client.

## Sender

Build the CLI with `cargo build --locked -p kehpt`. Use an existing, reviewed, checksum-pinned album. Choose a new, empty destination outside the indexed drives. The example assumes a default Cargo target directory.

```sh
target/debug/kehpt library gather ClientA OUTPUT --dry-run
target/debug/kehpt library gather ClientA OUTPUT
python3 -B -S integrations/oml/gather.py OUTPUT/kehpt-gather-*.json ClientA.ml
```

The wildcard is for a fresh directory with exactly one receipt. With several receipts, supply the exact path returned by the intended gather. Export before relocating the gathered data. The tool checks completion, totals, relative location, every byte count and SHA-256. A new list is published by hard link only after successful checks. Use a local filesystem supporting hard links. The tool rejects existing targets, linked inputs, unsupported paths and output inside the gather. Receipt and encoded list limits are 16 MiB each.

**Share the list and only the listed files, preserving their drive-relative paths.** Inspect names and media metadata before sending. The relative names and numeric drive folders are visible. The JSON receipt contains private paths. Keep it local. Do not send the whole output folder or expose an entire drive through a share. Keep approvals, catalogue data and storage credentials private. A digest detects a mismatch with a trusted receipt. It does not authenticate the sender.

## Recipient

Copy the standalone `standards/open-media-list` tree for local review, or use another conforming reader. Let `MEDIA` be the directory immediately above the transferred `drive-1`, `drive-2` etc. Use an unused destination outside the source.

```sh
python3 -B -S standards/open-media-list/tools/oml.py validate ClientA.ml
python3 -B -S standards/open-media-list/tools/oml.py verify ClientA.ml --store gathered=MEDIA
python3 -B -S standards/open-media-list/tools/oml.py recover ClientA.ml --store gathered=MEDIA --out RESTORED
```

The reader accepts another authorized root after a move. The list alone cannot fetch absent bytes. Output paths start at `RESTORED/data/`. No log, catalogue or Git checkout is needed to verify.

## Scope and test

This is a separate Python command. The separate native integration can also export packages containing their media. Each export creates fresh snapshot and asset IDs. The report lacks lineage and dependency information, so records use the generic document role. This first adapter requires portable names, including no spaces or non-ASCII characters. It refuses unsupported names instead of renaming source files. It does not infer sidecars, recover edits or guarantee that a selection meets a client's brief.

Run `python3 -B -S integrations/oml/test_gather.py -v` after building. Set `KEHPT_BIN` to the CLI path for custom builds. Node 18+ reads the export independently. The tests use an isolated catalogue, temporary synthetic PNGs and the real Rust CLI. They cover dry run, reuse, movement, restoration, privacy, damage, missing and linked files, invalid receipts and overwrite refusal.
