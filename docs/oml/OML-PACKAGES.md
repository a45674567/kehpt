# Create and recover Open Media List packages offline

A recipient needs the Rust `oml-convert` executable, a list and access to the selected media. The executable reads native 0.3, 0.4 and 0.5 lists and writes 0.5 packages. It needs no Git repository, Studio vault, Python installation or network service. The same commands are available under `kehpt oml convert` on Linux and macOS. Linux x86-64 is the tested platform.

## Recover one edit from the sample

In the extracted Linux bundle, set the tool and example paths.

```sh
tool="$PWD/oml-convert"
sample="$PWD/examples/complete"
```

For a source build, use these commands at the repository root instead.

```sh
cargo build --locked --release -p oml-convert
tool="$PWD/target/release/oml-convert"
sample="$PWD/standards/open-media-list/examples/complete"
```

Create a private working area on a local filesystem. Detach verifies the embedded files, leaves the original folder intact and writes a small child list. It records a storage alias called `media`. Keep the original media available until you have a separately verified copy.

```sh
work=$(mktemp -d)
"$tool" pack detach "$sample/Project.ml" "$work/offline"
list="$work/offline/Project.ml"
"$tool" validate "$list" --parent "$sample/Project.ml"
"$tool" plan "$list" --select data/cut.otio
```

The plan requests **114,265 bytes** for the OTIO edit, the movie on card B, its XML companion and a separate WAV. Card A contains a movie with the same basename. Recovery uses exact storage keys and verifies size, SHA-256 and any declared SHA-512.

```sh
"$tool" verify "$list" --select data/cut.otio --store "media=$sample/data"
"$tool" recover "$list" --select data/cut.otio --store "media=$sample/data" \
  --out "$work/restored" --audit --paired-xml
```

The result is a usable four-file tree under `restored/data/`. The audit checks that active OTIO paths are covered by the verified selection before publication. It can catch a missing relationship even when the list has a valid seal. See [timeline limits](OML-TIMELINES.md) before relying on the result. Opening the edit in the recipient's application is a separate check.

For a full package with its own list and all nine files, including inactive and unrelated representations, run the following.

```sh
"$tool" pack embed "$list" "$work/full" --store "media=$sample/data"
"$tool" validate "$work/full/Project.ml" --parent "$list"
"$tool" verify "$work/full/Project.ml"
diff -r "$sample/data" "$work/full/data"
```

## Inventory a folder without an edit

```sh
"$tool" pack inventory "$sample/data" "$work/inventory" --terms "Synthetic test material only"
"$tool" verify "$work/inventory/Project.ml"
```

Inventory copies every regular file in the supplied folder, including hidden files. Review the source for private material first. By default every file gets a new asset and document record. Add `--dry-run` to preview names and sizes. For photo originals, see [grouping, inspecting and recovering Greycard and XMP edits](../GREYCARD.md#bring-back-a-photo-with-its-edits) with `--photo-sidecars` and `--photo-layout`. For editorial dependencies use [discover](OML-TIMELINES.md). Inventory has no way to infer an edit's intended sources or repair paths inside it.

Portable names keep their relative spelling. Names that conflict under case folding, conflict with another file's directory prefix, use a reserved platform name, contain spaces or Unicode, or occupy the reserved `_mapped` directory move under `data/_mapped/`. Mapping uses the SHA-256 of the exact relative UTF-8 name and retains a simple alphanumeric extension of up to 12 characters. The list records the original spelling in `sourcePath`. Recovery writes the portable paths. A saved edit can still require relinking. Keep source names private when sharing a list.

## Choose the right check

| Command | What a successful result establishes |
| --- | --- |
| `validate` | Header, seal and whole graph passed. Optional `--parent` checks project continuity, immutable identity fields and retained extension values. |
| `plan` | Lists the selected files, store names, byte totals, alternatives and declared gaps without opening media. |
| `verify` | Rechecks one eligible copy for each selected file. The receipt identifies the chosen copy and any unchecked locations. |
| `recover` | Writes only the selected files into a new directory, verifies staged bytes and publishes the tree. With no selection it requests every file. |
| `pack detach` | Every file had an embedded copy that passed verification. The child list uses `media` for that original data folder. An existing `media` alias blocks this operation. |
| `pack embed` | Every listed representation was available and verified. The new child includes embedded copies and retains existing external claims. |

Detach and embed keep project, asset and file identities. Each writes a new revision with the source revision as parent. They replace local copies and observations with fresh identifiers and dated verification results. The receipt lists `retired` records and the subset `retiredWithExtensions`. Keep previous lists for that history and the original recovery instructions. A valid seal alone cannot establish authorship.

### Store selection and receipts

- Map only authorized local directories using `--store alias=/path`. Repeat for multiple aliases. The built-in `package` store is the list's own directory. Duplicate mappings and attempts to override `package` fail.
- Embedded copies have priority. Eligible external copies are ordered by alias, key and copy ID. A digest mismatch stops the check. A local directory cannot establish a remote object version, so pinned copies stay unchecked. The list never supplies credentials or a directory to open on your machine.
- Exit 0 means the requested operation completed. A plan or verification returns 2 for unresolved references, uncertain coverage or a selection lacking eligible copies. An unchecked extra copy does not prevent success when another eligible copy verifies. Recovery and full embedding refuse incomplete selections. Detaching preserves any existing editorial gaps.
- Exit 1 signals failure. The standalone command writes a JSON diagnostic to standard error. For a failed transfer, inspect `copies`, `verified`, `staged` and `outputFailure` when present. A successful source check can precede a failed destination readback. Keep the source and investigate the output device before retrying with a fresh name.

## Operating limits and evidence

Use stable input directories and a private, existing output parent. Keep destinations outside all source media trees. The tool rejects linked inputs, nonregular files, unsafe path components and existing destinations. Inventory accepts at most 10,000 files and 20,000 entries, with 16 MiB for cumulative relative names. Each list has a 16 MiB limit. Publication requires a local filesystem supporting an atomic rename without replacement. These tests do not establish power-loss durability, concurrent-writer safety or physical drive throughput.

From the repository root, the following commands run the [Rust tests](../../crates/lib/oml-convert/tests/pack.rs), the [independent comparison suite](../../integrations/oml/test_pack.py) and a short sparse-file check. The comparison suite uses Python and Node.js as independent readers and runs Rust with an empty PATH.

```sh
cargo build --locked -p kehpt -p oml-convert
cargo test --locked -p oml-convert
python3 -B -S integrations/oml/test_pack.py -v
python3 -B -S integrations/oml/check_pack_stream.py
```

The Linux tests covered all 85 manifest cases and 21 fault scenarios in the [0.5 corpus](../../standards/open-media-list/conformance/README.md). The comparison suite runs 19 of those fault scenarios against the executable. Two Rust tests inject an interrupted write and a corrupted staged file. A separate recovery trial removed the original input tree and used only the standalone executable, detached list and remounted media in the recipient directory. The test recovered exactly the four requested files.

The [synthetic handovers](OML-PACK-MEDIA.json) exercised a photo with XMP, a preview without its original drive, a cut with explicit captions and a colour lookup table, and a migrated archive master. The archive test refused an unsupported object version and a truncated replacement. The [50 GB sparse check](OML-PACK-STREAM.json) used two logical reads of a sparse file. Rust verified the expected bytes and detected a change at the final byte. This measured correctness only.

To repeat the larger checks, the synthetic editorial scenario requires MLT, FFmpeg and FFprobe. The sparse trial requires filesystem support for holes. Use a release build for the large verification.

```sh
cargo build --locked --release -p oml-convert
export OML_CONVERT_BIN="$PWD/target/release/oml-convert"
python3 -B -S integrations/oml/check_pack_media.py
python3 -B -S integrations/oml/check_pack_stream.py --50gb
```
