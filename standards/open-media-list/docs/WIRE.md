# Open Media List 0.5 · Wire reference

Each .ml file is an independent UTF-8 manifest without BOM. Use exact LF, no blank lines, no CR. Header is exactly `Open Media List 0.5` followed by LF. Each record begins at column 1 with its lowercase kind, one literal TAB and its ID. Each field occupies a line containing its case-sensitive key, one TAB and a value. No trimming, quoting, escaping, continuation, comments or indentation. Close each record with the line `end`. Final line is `seal`, TAB and 64 lowercase SHA-256 hex digits over every preceding byte including the last end LF. Final LF required, no trailing bytes. The seal detects accidental damage and gives no proof of authorship.

Exactly one project and at least one asset. Record order and field order arbitrary. All IDs, revision and parent values are lowercase urn:uuid:... as in v0.2 (versions 1–8, IETF variant). All record IDs, revision and parents are mutually distinct. Links are the exact IDs. Each field is required once unless ? optional once, + one or more, * zero or more. Repeat a field on separate lines with distinct values. Unknown keys are forbidden except extension keys matching x-[a-z0-9-]+(?:[.][a-z0-9-]+){2,} once each on any record. Values are nonblank Unicode text with no U+0000–001F or U+007F. Blank means entirely Unicode White_Space or U+FEFF. Treat extensions as opaque text.

```text
project  name description license published revision parent* recovery
asset    name
file     asset name path mime size sha256 sha512? role sourcePath?
         requires* alternative* derivedFrom* coverage? discovery? method? unresolved*
copy     file store key version? domain?
event    copy at outcome agent
```

All assets belong to the sole project. Each asset has at least one file and every file at least one copy. Each file.asset, copy.file and event.copy names a record of the indicated kind. All dependency links target file IDs. `alternative` is an optional inactive candidate link permitted only on edits, disjoint from requires, never traversed on restore. An unresolved choice must prevent complete coverage. No self links. The union of requires and derivedFrom is acyclic. Other values, times, canonical decimal size, hashes, portable data/ paths, alias, key, version, coverage, discovery and provenance restrictions follow the full 0.5 specification. An embedded file has exactly one copy with store package and key equal to path. Others are external. Package means the folder containing the .ml. No other metadata or companion document required. File address is always its ID. Any stored key or version change requires a new copy ID. No URLs are fetched.

The 0.3 and 0.4 frames remain readable under their exact headers and original seals. No version defines Git fields. Store mappings, commit IDs and annex keys stay outside the portable record model.
