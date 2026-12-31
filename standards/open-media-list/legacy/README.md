# Convert between Open Media List releases 0.1 through 0.5

The standalone Rust tool in the combined Kehpt repository supports `oml-convert legacy import`, `oml-convert legacy export` and `oml-convert reframe` offline. See `docs/oml/OML-CONVERSION.md` in that repository for examples.

For the independent Python implementation below, use Python 3.10 or newer on POSIX. Run these commands from the 0.5 release directory. Keep your original snapshot as the historical record.

## Switch between native 0.3, 0.4 and 0.5 files

The 0.5 reader accepts all three native versions. Use the standard-library converter when another tool needs a particular version. The default target is 0.5. Supply `--version 0.3`, `--version 0.4` or `--version 0.5` to choose explicitly. Any of the three versions can be the input.

```sh
python3 tools/reframe.py examples/Single.ml Single-03.ml --version 0.3
python3 tools/reframe.py Single-03.ml Single-04.ml --version 0.4
python3 tools/reframe.py Single-04.ml Single-05.ml
cmp examples/Single.ml Single-05.ml
python3 -B -S tests/test_reframe.py -v
```

Only the exact header line and final SHA-256 seal change when switching versions. A same-version conversion produces an identical copy under a new name. The converter validates the original seal and graph before writing, then reads back the staged file and validates it. Every byte between the two lines is preserved, including interleaved fields, spaces, Unicode, extension values, dates, revision, ancestry and all identifiers. Converting back to the original version yields the original bytes. This encodes the same snapshot and creates no new revision.

If any copy uses the `package` store, write the new manifest in the same directory as the original, under a fresh name. The directory is the base of every embedded path. Moving this base would silently reinterpret the same copy identifiers. For example, for `project/Project.ml` use `project/Project-03.ml` as the destination. A manifest with only external references may be written in another trusted directory. External store mappings stay outside the file.

The command reads and writes only manifests. It neither moves nor checks media. The receipt reports `media` as `unchecked` even when an embedded file is unavailable. To verify bytes separately, use `python3 tools/oml.py verify FILE.ml` with appropriate store mappings. A valid seal does not authenticate the author.

Supply a regular, singly linked source and a new target name under a trusted existing directory. The output filesystem must support hard links for exclusive publication. Existing targets, including dangling symlinks, remain untouched. The 16 MiB native manifest limit applies. The command returns 0 on success and 1 for a failed conversion.

## Convert legacy packages

These optional converters use the bundled older schemas and validator. Install the extra dependency only for conversion involving 0.1 or 0.2 and the associated tests. A virtual environment is optional.

```sh
python3 -m pip install -r legacy/requirements.txt
python3 legacy/convert.py /path/to/old-package /path/to/new-directory
python3 legacy/export.py examples/complete/Project.ml /path/to/exported-01 --version 0.1
python3 legacy/export.py examples/Two-Cards.ml /path/to/exported-02 --version 0.2
python3 legacy/test_convert.py -v
```

### Import 0.1 or 0.2 into 0.5

Pass an existing 0.1 or 0.2 package directory and an unused destination name under an existing trusted parent outside the source. Supply stable directories with no concurrent writers. The old package must include its original metadata, a nonempty profile and every declared embedded file. The converter never executes the profile or fetches a context, store or URL. It rejects symlinks at package and file boundaries, hard-linked files, nonregular inputs, invalid references, unsafe declared paths and duplicate metadata keys. The metadata limit is 16 MiB per manifest.

**Result.** The converter writes a 0.5 `Project.ml` and only the embedded data it describes. To supply a native 0.3 or 0.4 reader, use `tools/reframe.py` on this file as described above. Both package converters report `sourceVersion` and `targetVersion`. A successful exit (0) means conversion succeeded. It can still describe missing or external media, partial edits or unresolved references. Read the JSON receipt on stdout, particularly `externalUnchecked` (copy IDs), `externalOnlyFiles` (paths) and `unresolved`. A conversion failure exits 1 and writes a diagnostic to stderr. As with any interrupted copy, a crash during publication can leave an incomplete directory. The converter reserves the destination exclusively and places the manifest last. Never reuse a partial destination.

### What changes on import

- The old document's context selects a schema. Full legacy graph validation precedes conversion. An ordinary 0.1 edit without preserved discovery metadata becomes `unspecified`. A malformed 0.2 edit fails validation.
- A new revision names the source revision as its immediate parent. Earlier parents remain in that source snapshot, and the receipt repeats them in `sourceParents`. Project, asset and file UUIDs stay stable. Typed links to path and fragment IDs become references to file UUIDs. Edit bytes, source paths, coverage and opaque text stay unchanged.
- The converter checks size, SHA-256 and any declared SHA-512 while copying. The native verifier reopens each staged file. Each new package instance gets a fresh copy ID and a new event timestamped at that successful read-back. No original package verification or failure-domain claim transfers. The receipt lists retired local copies and events, including any with extensions. Keep those records in the original snapshot.
- External copies retain their IDs, keys, versions, domains, observation history and extensions. No external bytes are inspected. Review recovery instructions against the new location before relying on them.
- Extension keys lose the old `oml:` prefix and their string values stay verbatim on retained records. Extensions on the old descriptor or profile cannot be represented and stop conversion. Undeclared files and the former profile and descriptor are excluded.
- The new manifest must pass native encoding and reloading. This does not test editorial behavior, provider access or operation in a specific editing application.

### Export 0.3, 0.4 or 0.5 to 0.1 or 0.2

Provide the native manifest path, an unused destination outside its containing directory and either `--version 0.1` or `--version 0.2`. The exporter validates the seal and native graph. It copies and checks the declared embedded bytes, then runs the legacy verifier over the staged destinations. It writes the original offline profile HTML for the chosen release and validates the completed legacy graph. The result is a new directory containing `ro-crate-metadata.json`, `open-media-list.html`, and `data/` when there is embedded content. It never includes the native manifest as a media payload.

- The output revision points to the source revision. Stable project, asset and representation IDs persist. Embedded file links use their data paths. External-only file links use `#file-` followed by the representation UUID without its URN prefix.
- New package copies receive fresh identities and verified observations. The converter never assigns the old package's failure domain or event history to its replacement. Preserve the source snapshot for the retired local records. External instances remain unchanged. The receipt has the same verification limits as for import.
- A lossless rewrite of retained fields is required. On collisions, malformed metadata, unrepresentable values or failed integrity checks the exporter refuses publication. Original revision dates and the histories of replaced instances stay in the parent. The output is a new snapshot, so conversion back cannot yield a byte-identical manifest.

### Reversible edit metadata

Releases 0.1 and 0.2 have no inactive candidate field. Release 0.1 also lacks discovery and method. For these fields only, the converters reserve the legacy extension `oml:x-org.example.oml03-edit` on edit files. All three native releases use the same extension name for backward compatibility. It contains a single UTF-8 JSON object encoded as a text value. Older readers can ignore this extension without changing the required files or the stated completeness. A later writer must preserve the extension to enable full reimport.

| Target | Object members |
| --- | --- |
| 0.1 | Required `discovery`, optional `method` as dictated by discovery, optional `alternative` array of file UUID URNs |
| 0.2 | Required `alternative` array of file UUID URNs when the extension is present. Discovery and method use the ordinary 0.2 fields. |

The exporter skips an empty extension and reports the affected edit IDs in `extendedEdits`. Alternative references never become required dependencies. An older application cannot display their relationship unless it understands this convention. Reimport consumes this reserved value, validates the reconstructed fields against native rules and preserves all other extension values on retained nodes. Export rejects a pre-existing native `x-org.example.oml03-edit` key. Import rejects malformed, duplicated, mislocated or unexpected members of the reserved payload.

## Cross-version checks

The legacy regression tests use generated sample packages and require only Python plus the converter dependency. A separate integration test also runs Node.js and original release code. Only provide trusted release directories because this command executes their code.

```sh
python3 -B legacy/check_kits.py ../Open-Media-List-v0.1 ../Open-Media-List-v0.2 ../Open-Media-List-v0.3 ../Open-Media-List-v0.4
```

The command accepts the original 0.1 and 0.2 release directories, followed optionally by the 0.3 and 0.4 directories in order. It reports four counts.

- `legacyImports` counts original legacy example packages imported into 0.5.
- `importedPayloads` counts the embedded files in those packages checked byte for byte after import.
- `legacyRoundTrips` counts each 0.5 example exported to each legacy format and imported back. Each export runs through the target release’s Python validator, byte verifier and Node reader. Reimport must preserve the logical records.
- `nativeRoundTrips` counts each native example converted to another supplied native release and then back to the source version. With all release directories supplied, the test covers all six directed pairs of 0.3, 0.4 and 0.5. The destination’s Python and Node readers must accept each converted manifest, and the final manifest must match the original bytes exactly.

The test copies fixtures into temporary directories to preserve relative media bindings. External-only media and unresolved edits remain reported. No external provider is contacted.

The copies in `tools/oml.py` and `schema/` below this directory come from release 0.2, which included the 0.1 schema and a compatibility validation mode. The converter uses those local copies. The two files in `profiles/` are the original releases’ offline HTML profiles. The native parser does not load any of these compatibility files.
