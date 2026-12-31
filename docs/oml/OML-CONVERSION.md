# Exchange Open Media List packages with archives

Use the **tagged BagIt** profile when the archive needs to preserve the exact list, its editing relationships and the original recovery instructions. Use **flat RO-Crate** when a recipient needs an inventory and understands that the edit graph will be lost. Use **ASC MHL** to exchange verified file inventories with offload tools. Retain the original package and governing agreements in all three cases.

The Rust converter works on local, uncompressed directories. It needs no Python, Git repository, account, media decoder or network connection. The standalone executable and `kehpt oml convert` call the same code. The archive files are optional exchange formats. The native list still uses the Open Media List 0.5 wire format.

To copy a folder, detach its media or restore from a list, see [offline packages](OML-PACKAGES.md). For saved edits, see [timeline discovery and audit](OML-TIMELINES.md).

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

Both receipts say `samePayload: true`. Check `recordsParent`, `retainedFileIdsWithChangedRole`, `removed` and `added` before treating an import as the next project revision. These counts overlap. A changed role contributes to both removed and added values. The [BagIt report](../../standards/open-media-list/report/sdk-bagit.json) and [RO-Crate report](../../standards/open-media-list/report/sdk-rocrate.json) match the reference SDK on this example.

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

- [BagIt 1.0 subset](../../standards/open-media-list/bagit/README.md) uses one SHA-256 payload manifest. A tagged import validates the original list against the bag, preserves external claims and gives each new local copy a fresh ID and verification event. Repeated dependency values retain their presentation order. Missing coverage for a present tag, altered tags, unknown tags, extra payloads or digest mismatches prevent publication. An ordinary bag without a native tag receives new IDs and one document asset per file. Its relationships are unknown.
- [Attached RO-Crate 1.3 profile](../../standards/open-media-list/rocrate/README.md) requires `--allow-loss` for either transfer direction. Every returned file has a separate asset and the role `document`. There is no parent. The importer accepts only the documented flat graph, never fetches JSON-LD contexts and lists identifiers it had to generate. Unlisted disk files stay out of the result.
- Export needs a package copy of every file. The round-trip checker and RO-Crate exporter also require complete declared coverage. BagIt can carry an embedded list that declares incomplete coverage. Matching checksums cannot establish sender identity, editing completeness, playback or permission to share. The exact native tag can expose private metadata. Review it before distribution.

## Exchange offload checksums with ASC MHL

Use the same sample and scratch directory. Export creates a new `offload/data/` directory. **Pass that data directory to import.** Its `ascmhl/` subdirectory contains the manifest and chain.

```sh
"$convert_bin" mhl plan "$list"
"$convert_bin" mhl round-trip "$list" --budget 337560 --work "$work" --allow-loss
"$convert_bin" mhl export "$list" "$work/offload" --allow-loss
"$convert_bin" mhl import "$work/offload/data" "$work/imported" --allow-loss
diff -r "$(dirname "$list")/data" "$work/imported/data"
```

The [measured round trip](OML-MHL-CHECKS.json) kept the paths, sizes and verified bytes of all nine files. It retained zero original identifiers. A role change count of zero here means no original file IDs survived for comparison. The imported list assigns new identifiers, a separate asset per file, the role `document` and the media type `application/octet-stream`. The import recalculates SHA-256 and SHA-512 from each file. It cannot reconstruct the original edit graph, rights, descriptions, storage references or observation history. Keep the original ASC history as well as the original list.

This [ASC MHL 2.0 subset](../../standards/open-media-list/mhl/README.md) supports a single in-place C4 generation. Export requires the complete local `data/` tree to match the list exactly. It redacts the hostname and records the new copies' modification times. Import checks the chain against the exact manifest bytes, compares the declared inventory with the local tree, then checks the size and C4 of each file. Both directions read back staged bytes before publication. The controls reject extra files, empty directories, nested histories, directory digests, additional generations and custom ignore rules. Each XML file is limited to 16 MiB and one million nodes. The payload tree is limited to 200,000 entries. No remote references, DTDs or entity references are resolved.

## Switch native list versions

Use `reframe` when a recipient requires native 0.3, 0.4 or 0.5. The example below copies only the manifest into a private folder to demonstrate the byte check. No media are accessed. For a working package, leave the new file beside the real input.

```sh
mkdir "$work/versions"
cp "$list" "$work/versions/source.ml"
"$convert_bin" reframe "$work/versions/source.ml" "$work/versions/older.ml" --version 0.3
"$convert_bin" reframe "$work/versions/older.ml" "$work/versions/back.ml" --version 0.5
cmp "$work/versions/source.ml" "$work/versions/back.ml"
```

The converter checks the seal and graph and rewrites only the header and final seal. Every byte between them survives, including field order, whitespace, opaque extensions and identifiers. The default target is 0.5. The receipt reports `media` as `unchecked`. When the list declares package copies, changing the containing directory would change their meaning, so the tool refuses that move. Use a new file name.

## Convert 0.1 and 0.2 packages

Use `legacy` for the original Open Media List RO-Crate profiles. The separate `rocrate` commands flatten the graph and would discard edit relationships. Keep the source snapshot for its revision history and evidence about the original copies.

From the example above, export both early versions, restore each one and compare the media bytes.

```sh
for version in 0.1 0.2; do
  "$convert_bin" legacy export "$list" "$work/old-$version" --version "$version"
  "$convert_bin" legacy import "$work/old-$version" "$work/from-$version"
  diff -r "$(dirname "$list")/data" "$work/from-$version/data"
done
```

Export accepts native 0.3, 0.4 and 0.5 lists. It writes the original profile HTML, `ro-crate-metadata.json` and the declared embedded files. Import detects the legacy version from the metadata and requires a nonempty `open-media-list.html`. It writes a 0.5 `Project.ml` with the embedded files. Use `reframe` on that list if a recipient needs 0.3 or 0.4. Both operations require a new output directory under an existing trusted parent outside the source. They never run the HTML or fetch a URL.

Each conversion creates a child revision. Project, asset and file identifiers survive. Each new local copy gets a fresh identifier and verification event after readback. The original package's failure domain and observations stay with that package. Remote copy identifiers, version pins and history survive unchanged. **Success can still mean some media are offline.** Check the JSON receipt before retiring any storage.

| Receipt field | What to check |
| --- | --- |
| `verified` | New local copies checked against the declared size and digests |
| `externalUnchecked`, `externalOnlyFiles` | External copy IDs whose bytes were never checked, and paths with no embedded copy |
| `unresolved` | Unresolved references and edits with partial or unknown coverage |
| `retired`, `retiredWithExtensions` | Old local copies and events, including the subset whose extensions remain in the source |
| `sourceRevision`, `sourceParents`, `revision` | The source revision, its earlier parents and the new child revision |
| `extendedEdits` | Exported edit IDs carrying information the earlier profile cannot express directly |

The nine-file sample produced nine verified copies, five unchecked external copies and 18 retired records per conversion. Version 0.1 needed the reserved extension `oml:x-org.example.oml03-edit` for two edits. It stores discovery and method in 0.1 and can preserve alternatives in either profile. Old readers may ignore it. Conversion rejects conflicting uses, duplicate keys, malformed references and unknown properties outside the supported extension rules. It checks the projected graph on export. Editing software behavior remains untested.

## Operating limits and checks

Keep inputs stable and the output parent under exclusive control. Metadata is limited to 16 MiB per file. BagIt allows 10,000 payload files and 20,000 entries including directories. The converter rejects linked payload files, verifies declared SHA-256 and optional SHA-512 while copying, reopens the staged files and publishes with a no-replace rename. Use a local filesystem supporting that operation. Power-loss durability and concurrent changes to the source tree have not been qualified.

Linux x86-64 was tested. The code also targets macOS, which remains unverified. The Windows CLI does not expose this converter yet. The [native tests](../../crates/lib/oml-convert/tests/archives.rs) include 0.3 and 0.4 frames, loss consent, budget limits, bad metadata and mismatched SHA-512. The [comparison suite](../../integrations/oml/test_conversion.py) runs the existing bridge cases against Rust and exchanges directories with Python in both directions.

```sh
cargo build --locked -p kehpt -p oml-convert
cargo test --locked -p oml-convert
python3 -B -S integrations/oml/test_conversion.py -v
OML_CONVERT_BIN="$PWD/target/debug/oml-convert" python3 -B -S standards/open-media-list/legacy/test_convert.py -v
```

The Linux release build produced a bag accepted by bagit-python 1.9.0. ROCrate Validator 0.14.0 passed 65 required checks on its attached crate with availability checks enabled, failed zero and skipped detached-crate check 21.1. These results cover the supplied example and the documented subsets. The ASC reference tool 1.2 verified all nine C4 values and accepted the Rust manifest and chain against their respective schemas. Rust also imported a new inventory from `ascmhl create -h c4 -n`. The independent Python OML reader verified all nine resulting files. The linked profile guides include the independent validation commands.

The optional [cross-version check](../../integrations/oml/check_versions.py) exercises trusted, unpacked original kits with Python and Node.js. It executes those kits' reader code, so use copies you trust. On Linux, all 40 native trials across the six directed version pairs passed. Each target reader accepted the converted snapshot, including expected partial and external-only states, and converting back restored the original bytes.

```sh
python3 -B -S integrations/oml/check_versions.py target/release/oml-convert \
  ../Open-Media-List-v0.3 ../Open-Media-List-v0.4 ../Open-Media-List-v0.5
```

To include the original 0.1 and 0.2 release kits, install the Python validator dependency in a virtual environment and run the extended check with Node.js on PATH.

```sh
python3 -m venv "$work/check-env"
"$work/check-env/bin/python" -m pip install -r standards/open-media-list/legacy/requirements.txt
"$work/check-env/bin/python" -B integrations/oml/check_versions.py "$convert_bin" \
  ../Open-Media-List-v0.3 ../Open-Media-List-v0.4 ../Open-Media-List-v0.5 \
  --kit01 ../Open-Media-List-v0.1 --kit02 ../Open-Media-List-v0.2
```

The [Linux results](OML-VERSION-CHECKS.json) count fixtures by release kit. The 0.2 kit includes an earlier example. Across both kits, Rust imported eight packages and the independent reader verified 28 embedded file instances. Each of seven current examples went through both historical profiles. All 14 Rust round trips and all 28 mixed Python/Rust exchanges preserved the logical records after excluding revision changes and retired local instances. The original Python and Node.js readers checked the intermediate packages. These counts reuse the same media.
