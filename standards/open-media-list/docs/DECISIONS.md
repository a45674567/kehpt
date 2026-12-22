# Technical decision record · v0.5

These are implemented proposals for review under the [draft charter](../governance/CHARTER.md). A reader can reproduce the examples with [test_native.py](../tests/test_native.py). The older roadmap’s RO-Crate architecture is superseded for the core. Its independent recovery objectives remain.

| Decision | Passing case | Refusal or limitation |
|---|---|---|
| D01 · Use an independent, versioned UTF-8 grammar with a SHA-256 seal. Use .ml as a shared suffix. | A valid list still parses after a filename change. | A program in an .ml file or a resealed unsupported version fails. No automatic OS takeover. |
| D02 · Distinguish inactive alternatives from required media. | Remove the unused A movie and restore the active B cut. | An ambiguous target produces an incomplete plan. No automatic substitution. |
| D03 · Bind a storage instance to the store, key and exact version. | A new version with a fresh copy ID is a separate instance. | A reused ID with a changed version fails the parent comparison. Local-only adapters leave pinned objects unchecked. |
| D04 · Use safe, reversible name mapping in inventories. | Unicode, Windows-reserved and case-colliding names retain sourcePath alongside unique portable paths. | Traversal and prefix collisions are rejected. Original labels are never automatic write destinations. Native edits may need manual relinking. |
| D05 · Use the literal header as the format and version identifier offline. | Two independent code paths recognise the same bytes without a URL. | Future unknown versions are rejected. A permanent public identifier, backup custodian and transfer procedure remain open under FMT-01. |
| D06 · Keep old packages usable through adapters. | Both previous readers open new exports and agree on the selection. | Reject an unmappable extension collision. A generic projection requires acknowledgement of documented losses. |

The core uses the full name in the header. Extension authors should use a stable reverse-domain key they control. The legacy bridge reserves an example key only for this draft. Before v1.0 the maintainers must document its durable replacement or retention, resolve namespace custody and demonstrate transfer without breaking archived readers.

## Fourth draft

- D07 preserves the record grammar. Both exact native versions parse offline. A nonsemantic conversion rewrites only the header and seal. See [native conversion](../legacy/README.md).
- D08 confines the [git-annex adapter](../annex/README.md) to an operator-selected store mapping. A commit identifies a tree. An annex key identifies content under its backend. Neither replaces a creative file ID or a copy observation.
- D09 leaves [DataLad](../datalad/README.md) optional for histories and trusted replay. The reproducible [handover](../tests/handover.py) exercises a receiver without Git on its search path.
- D10 adds an independent [reference audit](AUDIT.md) for a supported OTIO edit. An omitted active WAV fails even when the manifest has a matching seal. The uppercase XML archive rule is explicit.

## Fifth draft

- Keep the native records and preserve the incoming version during validation. Exact framing conversion changes only the header and seal. Interoperability tests exposed a repeated gap label. Keep each declaration and deduplicate the plan summary by exact value.
- Use the independently written [C++ and Rust implementations](../exchange/README.md) to test the specification. Keep recovery in the Python tool pending equal failure tests in other implementations.
- Build a [read-only revision reviewer](../versioning/README.md) for media-specific conflict detection. Leave persistence, remote access and locking to existing systems. Reconsider a custom repository only if repeated production failures survive adapter and workflow changes.
- The [control comparison](../comparison/README.md) supports checking the edit before publication under any storage system. Measure real handover time, operator effort, transfer charges and support costs before making an adoption recommendation.
