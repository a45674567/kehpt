# Application guide

Open Media List v0.5  ·  Implementation notes  ·  17 December 2026

## 1  Read your first list

The two-card example is a 9,486-byte standalone list describing 168,780 bytes of synthetic media. You can open the list without installing an editor or connecting to a store. Run these commands from the kit root on a trusted POSIX system with Python 3.10 or newer. No Python package installation is required for the native tools.

```sh
python tools/oml.py validate examples/Two-Cards.ml
python tools/oml.py plan examples/Two-Cards.ml --select data/cut.otio
python tools/oml.py recover examples/Two-Cards.ml \
  --select data/cut.otio --store media=examples/complete/data \
  --audit --paired-xml --out restored
```

Both cards contain a clip called C0001.MP4. The edit on card B references the external sound and card B’s clip. The clip requires its XML. The correct result is four files totalling 114,265 bytes.

```text
restored/data/
  cut.otio
  B/C0001.MP4
  B/C0001.XML
  sound/tone.wav
```

### What a record looks like

This exact excerpt from `examples/Single.ml` shows the representation ID and the associated asset. The layout below displays tabs as spaces. Use the supplied file for tests.

```text
file    urn:uuid:1d34d3f2-f105-4402-87e2-e919d85149a7
asset   urn:uuid:0ca1bf7f-293e-4ff4-98ba-aadce843ac06
name    tone.wav
path    data/tone.wav
mime    application/octet-stream
size    96078
sha256  29064efa631f7dcaa1e429ecb662939c8528d85e5c066205b80bcf021e393adc
role    original
end
```

The local mapping simulates a separate store. Never rely on two folders on a single disk as independent backups. Use a new output. The optional audit checks the saved edit and XML policy before the folder is released.

<!-- page -->

## 2  Write and update a project

### Create from an edit

```sh
python tools/discover.py examples/complete/data/cut.otio discovered \
  --paired-xml
python tools/oml.py plan discovered/offline/Project.ml
node node/read.mjs discovered/offline/Project.ml data/cut.otio
```

The scanner emits two linked native revisions. The complete tree includes the media. The offline tree contains the edit and its list. Map `shelf` to `discovered/complete/data` for recovery. Pairing requires a same-stem uppercase XML for every supported video. It is an archive rule. The editor itself need not read that file.

An explicit active OTIO reference becomes a requirement. A distinct available inactive reference can be recorded as an alternative. If an optional reference cannot be catalogued, the export receipt reports its position. If the active key is ambiguous, show a gap and do not promote an alternate. Review the copied files before sharing.

### Create an inventory or rebuild a complete package

The combined Kehpt repository includes a standalone Rust implementation of these operations. See `docs/oml/OML-PACKAGES.md` in that repository. The examples below use the Python reference in this kit.

```sh
python tools/pack.py inventory examples/complete/data inventory
python tools/pack.py detach examples/complete/Project.ml detached
python tools/pack.py embed detached/Project.ml rebuilt \
  --store media=examples/complete/data
python tools/oml.py validate rebuilt/Project.ml \
  --parent detached/Project.ml
```

Inventory copies every regular file in the authorised tree as a generic document. It preserves the spelling of remapped names, including Unicode and case collisions. It assigns no editorial dependencies. Detach checks the existing package copies and creates a child list pointing to their original media root. Embed verifies the entire listed inventory and issues new package copies. Use selective recovery for one edit.

### Integrate the native codec

In Python, use `oml.load(path)`, `oml.inventory(graph, path)` and `oml.encode(records)`. Each record has `kind`, `id` and named string fields. Repeating fields use lists. In Node 18+, import `plan` from `node/read.mjs` with a byte buffer and an optional portable path. Both readers return inspection results as JSON for automation. The .ml bytes use the grammar in Section 2.

<!-- page -->

## 3  Convert a handover

Use a new, private destination outside the source tree for each command. Keep the source snapshot. Converters support specific subsets. A format name alone cannot establish a lossless round trip.

### Earlier Open Media List releases

The reader also accepts 0.3 and 0.4 directly. To send a 0.5 list to a 0.3 reader, use the first command. For lists with package copies, keep the result beside its source. Only the second and later commands concern the older directory formats.

```sh
python tools/reframe.py examples/Two-Cards.ml cut-03.ml --version 0.3
python -m pip install -r legacy/requirements.txt
python legacy/export.py examples/complete/Project.ml old02 --version 0.2
python legacy/convert.py old02 upgraded
python tools/oml.py verify upgraded/Project.ml
```

Select `--version 0.1` for a first-draft recipient. The exporter preserves absent edit fields through the reserved legacy extension `oml:x-org.example.oml03-edit`. Version 0.1 uses it for discovery and method. Both versions use it for inactive choices. Older readers can ignore those details without selecting the wrong file. Third-party rewrites must preserve the extension to recover them later.

### Other exchange formats

```sh
python bagit/bridge.py export examples/complete/Project.ml bag
python bagit/bridge.py import bag from-bag

python rocrate/bridge.py export examples/complete/Project.ml crate \
  --allow-loss
python rocrate/bridge.py import crate from-crate --allow-loss

python mhl/convert.py export examples/complete/Project.ml history \
  --allow-loss
python mhl/convert.py import history/data from-history --allow-loss
```

| Receiver | What survives |
|---|---|
| BagIt 1.0 | Local SHA-256 manifest and media. Preserve the checksummed Source.ml tag for identities and edit links. Plain bags produce fresh inventories. |
| Generic RO-Crate 1.3 | Flat local inventory, sizes, SHA-256, basic descriptions and accepted project/file UUIDs. Grouping, edit roles and relationships are lost. |
| ASC MHL 2.0 | Local first-generation C4-only inventory. Import rehashes the bytes and creates fresh identities. It cannot rebuild editorial structure or earlier history. |

All three require media on disk. Embed external material first. For example commands, accepted layouts and unsupported features consult the individual bridge guides.

<!-- page -->

## 4  Interpret the evidence

### Tested on this draft

The Python and Node readers agreed on seven examples and 85 shared manifest cases. Python passed 21 further recovery and verification scenarios. The v0.1 and v0.2 readers accepted 14 exports. Forty conversions between 0.3, 0.4 and 0.5 round-tripped exactly. Reimporting the project through each of the five conversion paths preserved the nine payload files byte for byte.

| Test | What was established |
|---|---|
| OpenTimelineIO 0.18.1 | Both active-key choices agreed with the library. It reopened the restored references and timing. No OTIO render was claimed. |
| MLT 7.30.0 | All 24 decoded frames and 48,000 sound samples matched before and after restoration. |
| Blender 4.3.2 | After removing source and package trees, 24 frames and full mixes matched. Both mixes included 896 samples beyond the 48,000-sample edit. |
| Exchange tools | BagIt validation passed. The ASC MHL reference tool verified nine C4 hashes. RO-Crate validation passed 65 required checks. One detached-only check was inapplicable. |

### Limits that affect adoption

The reference readers cap lists at 16 MiB. The Node parser also caps the body at 250,000 lines. The example scanners cover a subset of OTIO JSON, flat aligned MLT XML and controlled Blender movie and sound strips. The core uses local, unversioned stores and stable POSIX directory roots. It does not test cloud access, arbitrary plug-ins or commercial editor compatibility.

An exit status of 2 from discovery or planning indicates gaps. Verification can also return 2 for unchecked required files. Recovery refuses incomplete selections. A malformed list or failed operation exits 1. Status 0 has the scope of the command performed. A list can pass validation while one or more referenced originals are unavailable.

### Roadmap status

Roadmap items 07–09 have internal results for two-way exchange, handover rehearsals and workflow comparisons. Manual review is still required. The outside maintainer and three pilot teams are unfilled. No public release, legal grant or permanent namespace has been established. The next step is to review these proposals with an independently organised implementer and test a real 50–100 GB handover across operating systems.

<!-- page -->

## 5  Connect an optional git-annex store

Keep the standalone list under ordinary version control if useful. No repository metadata belongs in its required fields. The external-only example maps `media` to the repository’s `data/` tree. Store the full commit ID and authorisation separately.

### Local Linux example

Use a trusted, initialised, non-bare clone with a regular .git directory. Set PIN to the independently confirmed full HEAD commit ID. The local repository may need a repository-specific Git identity. The origin must resolve to one authorised absolute local worktree path. Use this layout for the two-card example.

```sh
python3 annex/recover.py plan receiver/Project.ml \\
  --repo receiver --commit "$PIN" --alias media \\
  --select data/cut.otio --hints

python3 annex/recover.py recover receiver/Project.ml \\
  --repo receiver --commit "$PIN" --alias media \\
  --select data/cut.otio --from origin \\
  --audit --paired-xml --out restored
```

Planning checks the index against the pinned tree and the SHA256E keys against the list. It requests no payloads. Hints are optional suggestions for tags. They never change the store. Identical content can share tags across different creative roles.

Omit `--from` to require cached objects. With a named origin, the adapter retrieves absent keys and checks the resulting local objects. It stages ordinary files, checks all supplied hashes and reads each destination back. A failed operation may leave useful objects in the cache. It must not release a partial destination.

### Boundaries

This adapter supports at most 5,000 selected files, one unversioned external copy per file under the chosen alias, a direct path mapping and 120 seconds per Git invocation. Trusted stable trees are required. It excludes remote URLs, special remotes, linked worktrees, hard-linked objects and versioned copies. The receipt verifies local bytes. The original remote copy stays unconfirmed.

For a reproducible run without supplying any repository, use the synthetic dataset exercise on the next page. Optional tools are installed separately.

<!-- page -->

## 6  Hand over ordinary files

The integration test creates a disposable DataLad dataset. It stores the external-only list as an ordinary Git file and all nine media and edit files in git-annex. It then clones the dataset and invokes the same adapter offered to applications.

| Stage | Check in the bundled trial |
|---|---|
| Before transfer | Zero local media. Preflight fetched none. The selected paths and pinned SHA256E keys agreed. |
| Local git-annex | Four files arrived. The adapter checked the bytes, active references and XML policy before publishing. |
| Disconnect | Both repository paths were moved out of reach. A fresh recipient folder held the list, ordinary files and three Python modules. |
| Portable reader | With an empty executable search path and Python site packages disabled, all four files verified and recovered again. Every byte matched its original. |

### Reproduce

Use Linux with Git, git-annex, Python 3.10+, DataLad 1.8.0 and GNU sha256sum on the sender. The scripts create only local trial repositories. They require no hosted account. The second script executes a preselected checksum command in the test dataset.

```sh
python3 tests/handover.py
python3 datalad/check.py
python3 -B -S tests/test_offline.py
```

The final command works without any sender tools. The output folder for a selected cut is a subset. Keep the external list and map only the delivered store for that selection. Five files in the full inventory remain external. For a newly published embedded package, mint fresh copy IDs and a child revision.

### Limits of the trial

This is a process-level isolation check on one Linux system with synthetic media. The recipient had no Git command on its search path. It was not an independently developed implementation or another physical machine. No evidence here estimates network speed, cloud charges or failure rates. The archive rule for uppercase XML must be agreed separately.
