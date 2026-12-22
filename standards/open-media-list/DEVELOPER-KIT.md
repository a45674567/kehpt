# Open Media List v0.5

**Fifth working draft · 17 December 2026**

Start with the [one-page recovery guide](Recovery.pdf). Python 3.10+ on POSIX is enough to validate, plan, recover and audit the example. No Git, git-annex, DataLad, credentials or extra Python packages are required on the receiving side.

Read the [specification and guide](Open-Media-List-v0.5.pdf) or the [offline HTML](open-media-list.html). For editable sources see [specification](SPECIFICATION.md), [wire reference](docs/WIRE.md) and [application guide](IMPLEMENTATION.md).

One native file contains the project inventory, dependency links, storage claims and verification history. The original media remain separate. The format uses its own record grammar, versioned header and SHA-256 seal. It has no required metadata wrapper, network lookup or account. The HTML and converters are optional.

**Open lists as data.** OCaml and other tools also use the proposed [shared .ml suffix](docs/EXTENSION.md). Use an explicit import action and check the content. Avoid changing system file associations. Preserve literal tabs and LF line endings. If storing the kit in Git, preserve the original bytes of .ml files, for example with `*.ml -text` in the relevant .gitattributes.

## What changed in 0.5

Read the [five-page engineering review](Engineering-review.pdf) or its [editable source](docs/TRIALS.md) for the results and design recommendation. This draft clarifies repeated gap labels and case-insensitive path conflicts. It adds no repository fields.

| Roadmap item | Evidence supplied | Still required |
|---|---|---|
| 07 · Independent exchange | Separate [C++20](cpp/README.md) and [Rust](rust/README.md) implementations. [Four-reader tests](exchange/README.md) cover 95 cases, 40 two-way routes and four new lists. | Implementation by an outside team. |
| 08 · Three handovers | [Photography, editorial and archive rehearsals](rehearsals/README.md) plus an isolated [large-file check](report/large-stream.json). | Authorised production projects at three teams, a real mixed 50–100 GB project and a second OS outside Linux. |
| 09 · Compare with current practice | [27 trials](comparison/README.md) with git-annex, DataLad and audited selection. [Git LFS checkout](versioning/lfs/README.md) measured separately. | Operator time, interventions, independent answer keys and acceptance by each team. |

### Revision history

Run the [three-way reviewer](versioning/README.md) on plain snapshots. See the [version control comparison](versioning/OPTIONS.md) for Git-free workflows, locks, object stores and backup. Retain existing tools for repository operations. The reviewer reports structural conflicts and leaves all inputs unchanged.

### Portable recovery and optional adapters

- [git-annex adapter](annex/README.md) for trusted Linux repositories. Check the pinned tree and index, then request missing SHA256E objects only with an authorised local remote. The optional metadata hints do not change the repository.
- [DataLad investigation](DataLad.pdf), [sources and experiment](datalad/README.md) and [combined handover test](tests/handover.py). Use dataset history for trusted, repeatable operations. Never replay an untrusted command.
- [OTIO reference audit](docs/AUDIT.md) compares a staged edit against the selected paths. The explicit XML policy covers required companions outside the edit. Without an audit a successful recovery establishes only the selected bytes.
- [Conformance suite](conformance/README.md) with machine-readable manifest cases, fault scenarios and a clause map. Files under conformance/invalid are deliberately malformed. Preserve their exact bytes.
- The default header is now `Open Media List 0.5`. Readers accept exact 0.3 and 0.4 frames too. No version depends on repository-specific fields.

## First recovery

Use Python 3.10+ on a trusted POSIX system from the kit root. The native commands need only the standard library.

```sh
python tools/oml.py validate examples/Two-Cards.ml
python tools/oml.py plan examples/Two-Cards.ml --select data/cut.otio
python tools/oml.py recover examples/Two-Cards.ml --select data/cut.otio \
  --store media=examples/complete/data --audit --paired-xml --out restored
```

Expected result under restored/data is the OTIO edit, card B’s movie, its XML and a WAV. The 114,265 selected bytes exclude the same-named movie on card A. The stores in this exercise are local simulations. The kit is not itself a project. Do not execute native projects or unknown source files.

| Native example | Check |
|---|---|
| [One still](examples/still/Project.ml) | Self-contained 96 × 54 PNG. No store mapping needed. |
| [Single.ml](examples/Single.ml) | Minimal external WAV list. Map shelf to examples/complete/data/sound. |
| [Two-Cards.ml](examples/Two-Cards.ml) | Nine external representations on media. This list travels alone. |
| [Complete](examples/complete/Project.ml) | Embedded copies for all nine files. Verify with no external mapping. |
| [OTIO cut](examples/otio-offline/Project.ml) and [MLT cut](examples/mlt-offline/Project.ml) | Embedded edit. Map shelf to examples/complete/data. |
| [Partial edit](examples/partial-offline/Project.ml) | Missing audio prevents a complete restore even if the list is valid. |

### Create a handover

```sh
python tools/discover.py examples/complete/data/cut.otio discovered --paired-xml
python tools/pack.py inventory examples/complete/data inventory
python tools/pack.py embed examples/Two-Cards.ml rebuilt --store media=examples/complete/data
node node/read.mjs rebuilt/Project.ml data/cut.otio
```

Use a fresh output name for every operation. The first command scans an edit, the second copies an entire folder as an unclassified inventory, and the third makes a fully local child revision. The last uses the separate [Node 18+ implementation](node/README.md). Keep the source until you have verified the result. The [media adapters](adapters/README.md) cover selected OTIO, MLT and Blender cases.

## Compatibility routes

| Need | Guide | Limits |
|---|---|---|
| Exchange native 0.3, 0.4 and 0.5 | [Reframe](legacy/README.md) | Header and seal only. Preserve embedded paths and all record bytes. |
| Read or produce a v0.1 or v0.2 package | [Earlier versions](legacy/README.md) | Explicit conversion. Requires jsonschema. Original applications need the older package form. Preserve the reserved extension for newer edit fields. |
| Transfer payloads with project structure | [BagIt 1.0](bagit/README.md) | SHA-256 subset. Keep the checksummed Source.ml tag. A plain bag yields an inventory. |
| Publish a simple research inventory | [RO-Crate 1.3](rocrate/README.md) | Restricted flat local profile. Requires --allow-loss. |
| Exchange media checksums | [ASC MHL 2.0](mhl/README.md) | Single-generation C4-only local subset. Requires --allow-loss. |

[Results and reproduction](report/RESULTS.md) separate verified bytes from editorial meaning. External libraries for optional conversion tests do not define the native format.

## Roadmap items 04–06

- **04 · Capability claims.** [Clause map](conformance/README.md), [manifest expectations](conformance/cases.json) and [fault expectations](conformance/faults.json). Python and Node share test data. Each implementation runs its own reader.
- **05 · Safe failure.** A wrong card, interrupted write or corrupted readback must block publication. Preserve prior evidence. Run `python3 -B -S conformance/run.py` for the core and `node node/conformance.mjs` for the second reader.
- **06 · Portable release.** [Offline steps](RECOVERY.md), examples, standalone validator, output receipts and [external validation](report/validators.txt). Linux only was tested. Manual review, an outside implementer and outside handovers remain open.

## Earlier work and open decisions

- **01 · Governance.** [Charter and rights checklist](governance/CHARTER.md) and [issue register](governance/ISSUES.md). All appointments and formal rights decisions are open.
- **02 · Format.** [Decision record](docs/DECISIONS.md) covers the changed architecture, alternatives, copy versions, path mapping and stable identification.
- **03 · Outside pilots.** [Pilot protocol](governance/PILOT.md), [unsent invitations](governance/OUTREACH.md), [recruitment tracker](governance/PILOTS.csv) and [run log](governance/RUNS.csv). No participants have been recruited.

Verify the extracted kit with `sha256sum -c SHA256SUMS` on Linux. Authenticate the distribution separately. No external adoption or formal publication is claimed.
