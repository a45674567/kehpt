# Exchange an inventory with RO-Crate 1.3

Use this bridge to share local files with a reader of [RO-Crate 1.3](https://www.researchobject.org/ro-crate/specification/1.3/). A recipient gets the bytes and a basic catalogue. Keep the original snapshot and its agreements. **A round trip loses the editing and recovery instructions.** For earlier Open Media List profiles, use the [legacy converter](../legacy/README.md).

Run from the release directory using Python 3.10+ on POSIX. No packages are required. Both directions require explicit consent to the losses listed below.

```sh
python3 rocrate/bridge.py export examples/complete/Project.ml exchange --allow-loss
python3 rocrate/bridge.py import exchange imported --allow-loss
python3 tools/oml.py verify imported/Project.ml
python3 rocrate/test_bridge.py -v
```

Use a fresh output directory name under an existing trusted parent outside the input. Keep both trees stable and exclude concurrent writers. The bridge checks the source bytes as it copies them, reopens and checks each staged copy, and publishes the directory after validation. Exit 0 returns a JSON receipt. An error exits nonzero. Use sufficient space for the entire payload. No remote resources or JSON-LD contexts are fetched.

## What crosses the boundary

- The output is an attached directory with `ro-crate-metadata.json` and local files. A single `@context` string must equal `https://w3id.org/ro/crate/1.3/context`. The flat `@graph` includes only the metadata descriptor, root and files. The descriptor is a `CreativeWork` about `./` with `conformsTo` referring to `https://w3id.org/ro/crate/1.3`.
- The root `./` is a `Dataset`. Its literal name, description, license and datePublished map to project name, description, license and published. Timestamps must use UTC to whole seconds, for example `2026-12-17T01:00:31Z`. The nonempty hasPart array references each File exactly once by relative `@id`. Each link contains only `@id`.
- Paths start with `data/`. Nested folders on disk are allowed. Each file is a direct part of the root. Native portable path and collision rules apply. No encoded paths, symlinks, hard links, remote IDs, nested Dataset entities, extra properties, contextual entities or duplicate keys. Files absent from the graph are excluded. Each listed file needs lowercase hexadecimal sha256 and contentSize in bytes as a canonical decimal string or integer. Import defaults missing name to the basename and missing encodingFormat to `application/octet-stream`. Native text and media type restrictions apply. Each manifest is capped at 16 MiB.
- Project and file IDs map to literal identifier values. Import retains unique UUID URNs accepted by the native reader. Absent or non-UUID text identifiers receive fresh UUIDs. The receipt lists the affected entity paths. Duplicate retained UUIDs fail.
- Export requires an embedded package copy for every file and rejects pending dependencies. Additional stores are ignored. Import creates a fresh revision without parents, one new asset and package copy per file, and no events. All files receive the neutral inventory placeholder `document`. An edit remains unchanged on disk but will have no declared edit dependencies or coverage. Never infer edit completeness from a successful inventory check. Treat this as an independent snapshot even when UUIDs match.

## What must stay with the source

Asset identities and grouping, roles, dependencies, alternative files, lineage, source paths, revision ancestry, copy identities, external storage references, verification history, SHA-512 declarations, extensions and recovery policy are omitted. The license text travels with the inventory. Additional restrictions, releases, obligations and permissions require separate review. The bridge neither authorizes sharing nor proves that an editor will reopen a project.

## Independent check

On 17 December 2026, the nine-file export from `examples/complete` passed 65 of the 66 required checks in ROCrate Validator 0.14.0. Zero failed. With availability enforced, checks 9.1 and 22.1 ran. The validator skipped 21.1 because it requires a detached crate. This export is attached, uses no cite-as property and has only local payload paths. No remote availability was demonstrated. Recommended and optional checks were outside the run. This result covers the tested export only. With that external validator installed, rerun the check using

```sh
rocrate-validator validate --enforce-availability -v --show-skipped-checks --no-paging -p ro-crate-1.3 -np -l required exchange
```
