# Open Media List

**Format 0.5 · Optional repository integration 0.5.1 · Working draft**

Start with the [format](SPECIFICATION.md), [wire rules](docs/WIRE.md), [implementation guide](IMPLEMENTATION.md) and [recovery example](RECOVERY.md). A list describes files. Access to their bytes is separate. Check the header because other software also uses `.ml`.

Try the [offline Python SDK](SDK.md) for a four-file recovery and measured BagIt and RO-Crate round trips.

Extract this folder anywhere. Run these commands from its root with Python 3.10+ on POSIX.

```sh
python3 -B -S tools/oml.py validate examples/Two-Cards.ml
python3 -B -S tools/oml.py plan examples/Two-Cards.ml --select data/cut.otio
python3 -B -S tools/oml.py recover examples/Two-Cards.ml --select data/cut.otio --store media=examples/complete/data --audit --paired-xml --out restored
```

Use a new destination. Expect four files and 114,265 bytes. No Git, server, account or Kehpt is required. See [conformance](conformance/README.md), [cross-language exchange](exchange/README.md), [older formats](legacy/README.md) and [optional git-annex and DataLad integration](INTEGRATION.md). The Rust package builds separately with its own lockfile. No application database is part of the format.

The [Rust library](rust/README.md#embed-the-reader) and [candidate companion guidance](docs/COMPANIONS.md) are subsequent edits in this development branch. The native file grammar is unchanged.

## Provenance and release boundary

This review tree combines the original [0.5 developer kit](DEVELOPER-KIT.md) with the changed files from the [0.5.1 integration kit](INTEGRATION.md). Both input checksum inventories were verified before import. The later adapter, tests and benchmark files take precedence. The format text is byte-identical across the two kits. The [earlier comparison](comparison/original.md) and [current comparison](comparison/README.md) describe separate experiments. Historical guides, PDFs and evidence describe their respective snapshots. Use the commands above for this tree.

| Source kit | SHA-256 of its original SHA256SUMS file |
|---|---|
| 0.5 | `d111dac4a21ecdd3b9b6db10c5f3f7f5643226fbe2ba587a761660a134881482` |
| 0.5.1 | `c42de96ddf7f370a72d3e2607d9a36b5238db991e1a2c1597665742873859cf1` |

The input inventories apply only to their original archives. Generate fresh checksums for any future standalone release. Local Git attributes preserve exact fixture bytes and apply only to this subtree.

**Distribution pending.** The [proposed charter](governance/CHARTER.md) has open rights and governance questions. This import makes no new licence grant. The development app links the Rust reader. Withhold source and binary publication until all included material is cleared. Track outside implementation and field trials in the [pilot brief](governance/PILOT.md).
