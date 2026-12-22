# BagIt 1.0 exchange

Use this optional converter for local, uncompressed directories. The native list works independently. Run from the v0.5 kit root on POSIX with Python 3.10 or newer. Both output directories must be new and outside the source tree.

```sh
python bagit/bridge.py export examples/complete/Project.ml example-bag
python bagit/bridge.py import example-bag recovered-project
python tools/oml.py verify recovered-project/Project.ml
python -m unittest discover -s bagit -v
```

**Trust the sender separately.** A bag and its checksums can be changed together. Review the list for sensitive metadata before export. Use authorised, stable input directories and an exclusively controlled output parent. Allow enough free space for the payload and metadata. No network, editor or external store is opened.

## What survives

- **Export** requires a package copy for every listed file. The bridge copies only the declared payload under `data/` and checks the source and staged bytes, including optional native SHA-512 digests. It writes `bagit.txt`, `manifest-sha256.txt`, a `bag-info.txt` payload count and size, the exact input bytes as `Source.ml`, and `tagmanifest-sha256.txt`. Source.ml is an archival record of the input snapshot. Its copy IDs and observations describe the original instances.
- **Import with Source.ml** checks the tag manifest, native seal, graph, exact payload inventory, sizes and hashes. It preserves declared project, asset and representation identities and relationships. The new `Project.ml` names its immediate parent revision and assigns fresh package copy IDs with new verification events. Historical local observations remain in the original tag. External claims are retained without contacting those stores. A damaged tag fails the conversion.
- **Import without Source.ml** creates new identities and one asset for each payload file. Each file is an opaque `document` with media type `application/octet-stream`. A name such as `cut.otio` carries no inferred editorial relationships. The receipt reports unknown relationships. Bag metadata, empty directories, permissions, timestamps and access rights are outside this mapping. Retain the bag.

## Accepted subset

The [BagIt specification](https://www.rfc-editor.org/rfc/rfc8493) permits more layouts than this bridge accepts. The bridge supports BagIt 1.0 with the two standard declaration lines, UTF-8, LF or CRLF, a nonempty payload and a single SHA-256 payload manifest. Each manifest line has 64 hexadecimal digits, spaces or tabs, then a literal portable path. The tag manifest is optional for plain bags. When supplied, it must cover every other tag file. A native tag always requires tag coverage. Optional bag-info fields must use simple single-line labels and text. Payload-Oxum is checked when present.

The converter rejects extra tags, fetch instructions, other manifest algorithms, unsupported paths, symbolic links and hard-linked files. Paths follow the native ASCII subset. Limits are 16 MiB per tag, 10,000 files and 20,000 payload entries including directories. A checksum failure leaves the destination unpublished. The code makes no claim of full RFC 8493 tool conformance. In particular, §2.4 requires general-purpose tools to support both SHA-256 and SHA-512 manifests.

## Independent check

The nine-file example export passed the Library of Congress [bagit-python](https://github.com/LibraryOfCongress/bagit-python) 1.9.0 full validation. This optional check needs that package in a separate environment and runs from the kit root after export.

```sh
python -c "import bagit; print(bagit.Bag('example-bag').validate())"
```

The check covers BagIt structure and fixity. It does not authenticate the sender or establish editorial completeness.
