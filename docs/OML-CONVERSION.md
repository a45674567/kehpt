# Exchange Open Media List packages with archives

Use the **tagged BagIt** profile when the archive needs to preserve the exact list, its editing relationships and the original recovery instructions. Use **flat RO-Crate** when a recipient needs an inventory and understands that the edit graph will be lost. Retain the original package and governing agreements in either case.

The Rust converter works on local, uncompressed directories. It needs no Python, Git repository, account, media decoder or network connection. The standalone executable and `kehpt oml convert` call the same code. The archive files are optional exchange formats. The native list still uses the Open Media List 0.5 wire format.

## Inspect the cost before making a copy

From the source root, build the standalone tool and select the supplied nine-file example.

```sh
cargo build --locked --release -p oml-convert
convert_bin="$PWD/target/release/oml-convert"
list="$PWD/standards/open-media-list/examples/complete/Project.ml"
```

For the Linux binary bundle, start in the extracted directory and use these paths instead.

```sh
convert_bin="$PWD/oml-convert"
list="$PWD/examples/complete/Project.ml"
```

The first two commands below inspect declarations only. The next two perform real transfers in disposable storage and report measured differences. Use a private scratch parent outside the input tree.

```sh
"$convert_bin" bagit plan "$list"
"$convert_bin" rocrate plan "$list"
work=$(mktemp -d)
"$convert_bin" bagit round-trip "$list" --budget 337560 --work "$work"
"$convert_bin" rocrate round-trip "$list" --budget 337560 --work "$work" --allow-loss
```

The sample contains 168,780 payload bytes. A round trip needs space for two copies plus metadata and filesystem overhead. The required budget covers those payload copies only. A lower number stops the operation before copying. A successful run reads back the imported package, checks the original list again, prints a JSON comparison and removes the temporary copies.

| What came back in the sample | Tagged BagIt | Flat RO-Crate |
| --- | ---: | ---: |
| Verified files with matching path, size and SHA-256 | 9 | 9 |
| Original file IDs | 9 | 9 |
| File IDs with a changed role | 0 | 9 |
| Original asset IDs | 5 | 0 |
| Required dependency links | 6 | 0 |
| Derivation links | 2 | 0 |
| SHA-512 declarations | 9 | 0 |
| Retained external copy claims | 5 | 0 |
| Verified immediate parent | Yes | No |

Both receipts say `samePayload: true`. Check `recordsParent`, `retainedFileIdsWithChangedRole`, `removed` and `added` before treating an import as the next project revision. These counts overlap. A changed role contributes to both removed and added values. The [BagIt report](../standards/open-media-list/report/sdk-bagit.json) and [RO-Crate report](../standards/open-media-list/report/sdk-rocrate.json) match the reference SDK on this example.

## Keep a deliverable

Use new output directory names. Run the following after setting the three variables above.

```sh
"$convert_bin" bagit export "$list" "$work/bag"
cmp "$list" "$work/bag/Source.ml"
"$convert_bin" bagit import "$work/bag" "$work/recovered"
"$convert_bin" rocrate export "$list" "$work/crate" --allow-loss
"$convert_bin" rocrate import "$work/crate" "$work/inventory" --allow-loss
```

Each import writes a sealed `Project.ml` and its declared files under `data/`. The same operations are available through the full CLI, for example `kehpt oml convert bagit plan Project.ml`. Success prints a JSON receipt and exits 0. Errors exit nonzero. Keep receipts private if their output paths or generated identifier lists are sensitive.

- [BagIt 1.0 subset](../standards/open-media-list/bagit/README.md) uses one SHA-256 payload manifest. A tagged import validates the original list against the bag, preserves external claims and gives each new local copy a fresh ID and verification event. Repeated dependency values retain their presentation order. Missing coverage for a present tag, altered tags, unknown tags, extra payloads or digest mismatches prevent publication. An ordinary bag without a native tag receives new IDs and one document asset per file. Its relationships are unknown.
- [Attached RO-Crate 1.3 profile](../standards/open-media-list/rocrate/README.md) requires `--allow-loss` for either transfer direction. Every returned file has a separate asset and the role `document`. There is no parent. The importer accepts only the documented flat graph, never fetches JSON-LD contexts and lists identifiers it had to generate. Unlisted disk files stay out of the result.
- Export needs a package copy of every file. The round-trip checker and RO-Crate exporter also require complete declared coverage. BagIt can carry an embedded list that declares incomplete coverage. Matching checksums cannot establish sender identity, editing completeness, playback or permission to share. The exact native tag can expose private metadata. Review it before distribution.

## Operating limits and checks

Keep inputs stable and the output parent under exclusive control. Metadata is limited to 16 MiB per file. BagIt allows 10,000 payload files and 20,000 entries including directories. The converter rejects linked payload files, verifies declared SHA-256 and optional SHA-512 while copying, reopens the staged files and publishes with a no-replace rename. Use a local filesystem supporting that operation. Power-loss durability and concurrent changes to the source tree have not been qualified.

Linux x86-64 was tested. The code also targets macOS, which remains unverified. The Windows CLI does not expose this converter yet. The [native tests](../crates/oml-convert/tests/archives.rs) include 0.3 and 0.4 frames, loss consent, budget limits, bad metadata and mismatched SHA-512. The [comparison suite](../integrations/oml/test_conversion.py) runs the existing bridge cases against Rust and exchanges directories with Python in both directions.

```sh
cargo build --locked -p kehpt -p oml-convert
cargo test --locked -p oml-convert
python3 -B -S integrations/oml/test_conversion.py -v
```

The Linux release build produced a bag accepted by bagit-python 1.9.0. ROCrate Validator 0.14.0 passed 65 required checks on its attached crate with availability checks enabled, failed zero and skipped detached-crate check 21.1. These results cover the supplied example and the documented subsets. The two linked profile guides include the independent validation commands.
