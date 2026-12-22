# ASC MHL 2.0 file inventory exchange

Use this bridge to transfer the **file paths, sizes and verified bytes** of a local project. Both directions require `--allow-loss`. Keep the source list and the source ASC MHL history. Neither can be recreated from the converted inventory.

## Try it

Run from the developer kit root with Python 3.10+ on a POSIX system supporting the native reader’s file checks. No external libraries or network access are needed for conversion. Use trusted, quiet input trees and trusted output parents. Supply new destinations outside the input. Each conversion stages a fresh copy of the media, so allow disk space for the whole tree per output.

```sh
python -B mhl/convert.py export examples/complete/Project.ml exchange --allow-loss
python -B mhl/convert.py import exchange/data imported --allow-loss
python -B tools/oml.py verify imported/Project.ml
python -B mhl/test_convert.py
```

**Export** requires every file to have a package copy and the entire local `data/` inventory to match. The converter checks size, SHA-256 and any supplied SHA-512 against the copied bytes. It writes a new first generation beneath `exchange/data/ascmhl/` with per-file C4 IDs and a C4 link from `ascmhl_chain.xml` to the manifest. File paths are relative to `exchange/data/`. The new history describes these copies. Dates reflect conversion, and the hostname is redacted.

**Import** checks the manifest C4, enumerates the local tree independently, requires exact directory and file membership, compares every size and C4, and computes SHA-256 and SHA-512 from the bytes. Both directions reread staged files before publishing. Import assigns fresh identities, one asset per file, one package copy each, role `document` and MIME `application/octet-stream`. These are neutral placeholders. No edit dependencies, proxy lineage, earlier IDs, descriptive fields, rights, observations, storage references, file timestamps or history are reconstructed. The imported list supports byte recovery only. Authenticate the source separately. An attacker could replace both files and checksums.

## Deliberately narrow scope

This bridge targets the ASC working group’s [reference tool 1.2](https://pypi.org/project/ascmhl/1.2/) and its `create -h c4 -n` output. The [manifest schema](https://github.com/ascmitc/mhl/blob/0fb61f1e4c7c1c3ff422449aa6f091ce0d3b7687/xsd/ASCMHL.xsd) offers C4 and several other file hashes. It has no SHA-256 element. The [reference C4 implementation](https://github.com/ascmitc/mhl/blob/0fb61f1e4c7c1c3ff422449aa6f091ce0d3b7687/ascmhl/hasher.py) encodes SHA-512 as 88 Base58 digits prefixed by `c4`. No digest can substitute for reading the original bytes when computing a different algorithm.

The importer accepts one in-place, sequence-1, C4-only generation with the reference naming pattern and [directory chain](https://github.com/ascmitc/mhl/blob/0fb61f1e4c7c1c3ff422449aa6f091ce0d3b7687/xsd/ASCMHLDirectory.xsd). It expects original hash actions, empty directory hash containers, basic creator fields and no ignore rules beyond the reference defaults. Extra payloads are rejected even when ignored by other tools. No legacy MHL 1.x, nested histories, directory digests, renames, incomplete trees, empty folders, links, special files or remote stores. Native portable path limits apply. XML input is limited to 16 MiB per file, UTF-8 with the reference declaration or no declaration. DTDs, entity references, comments and processing instructions are excluded. Structural checks target the supported inventory. They do not validate all XML metadata or prove general ASC MHL conformance.

## Independent checks on 17 December 2026 UTC

On Linux with Python 3.12.14, seven regression tests passed. The complete example exported nine files totalling 168,780 bytes. The reference checker verified all nine C4 IDs. Its XSD checker accepted the manifest and chain. A separate inventory created by the reference tool from the same media also imported and passed native verification. To reproduce these optional checks, install `ascmhl==1.2` in an isolated environment. Put the three files from the [tested XSD directory](https://github.com/ascmitc/mhl/tree/0fb61f1e4c7c1c3ff422449aa6f091ce0d3b7687/xsd) together in `xsd/` (ASCMHL.xsd, ASCMHLDirectory.xsd and ASCMHLDirectory__combined.xsd). Use a new reference folder.

```sh
ascmhl-debug verify -v exchange/data
ascmhl-debug xsd-schema-check -xsd xsd/ASCMHL.xsd exchange/data/ascmhl/*.mhl
ascmhl-debug xsd-schema-check -df -xsd xsd/ASCMHLDirectory__combined.xsd exchange/data/ascmhl/ascmhl_chain.xml
mkdir reference
cp -R examples/complete/data reference/data
ascmhl create -h c4 -n reference/data
python -B mhl/convert.py import reference/data from-reference --allow-loss
python -B tools/oml.py verify from-reference/Project.ml
```
