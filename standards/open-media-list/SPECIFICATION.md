# Open Media List

Version 0.5  ·  Fifth working draft  ·  17 December 2026

A single `.ml` file describes a media project, the files an edit needs, where to look for copies and how to verify recovered bytes. It can travel alone, with a few local files or alongside an entire project.

## 1  Scope and status

The unit of exchange is a standalone text document. Reading, validation and planning MUST work without Git, git-annex, DataLad, a catalogue, a network connection or a directory wrapper. A local-files reader MUST be able to verify ordinary files without repository software. Media are separate files. A folder called `data` beside the list is needed only when the list declares local package copies.

The native format replaces the RO-Crate profile used in 0.1 and 0.2. Older snapshots remain readable through explicit converters. The core defines no compression, playback engine, storage provider, synchronization protocol or permission to share media.

### 1.1  Recognition

Use the full name **Open Media List** in application menus. The proposed suffix is `.ml`. OCaml and other software already use it. A reader MUST check the exact versioned header and parse the file as data. It MUST NOT run the file, invoke a compiler, infer validity from its suffix or claim all files using that suffix.

The literal format name and version provide the offline identifier for this draft. No exclusive extension, registered media type, permanent URL, legal clearance, independent adoption or standards-body approval is claimed.

### 1.2  Separate conclusions

| Question | Evidence |
|---|---|
| Is the list valid? | Framing, seal, field and graph checks passed. |
| Is the declaration complete? | The dependency closure contains no unresolved label or uncertain edit within its stated scope. |
| Are the bytes verified? | Named copies were read and matched size and every supplied digest at the stated time. |
| Are references present? | A separate check resolved the saved edit’s active targets and any stated companion rules in the delivered folder. |
| Does the edit work? | A named application opened the intended cut with documented references and results. |

Sections 1–7 define the proposed rules. MUST and MUST NOT express requirements, SHOULD a recommendation and MAY an option. Examples and implementation notes are informative. An untested outcome MUST remain unknown.

<!-- page -->

## 2  Wire format

Encode the list as UTF-8 without a byte order mark. Use LF (hex 0A) for every line, including the last. TAB means one byte 09. No blank lines, CR, indentation, comments, quoting, escape processing or line continuations are permitted.

```text
list    = header, one or more records, seal
header  = "Open Media List 0.5", LF
record  = kind, TAB, id, LF, one or more fields, "end", LF
field   = key, TAB, value, LF
seal    = "seal", TAB, 64 lowercase hexadecimal digits, LF
```

Terms in quotation marks denote literal text. The first byte is the O in Open. All keys, kinds, IDs and keywords are case-sensitive. The same kind may appear in multiple records where cardinality permits. The seal occurs only once, at the end.

### 2.1  Integrity

SHA-256 covers the bytes from offset zero through the LF of the last `end` line, inclusive. The final 70 bytes contain the seal line. Verify the digest over the received bytes before interpreting relationships. Never trim values, translate newline sequences or normalise Unicode. A change of record order requires a new seal even if meaning is unchanged.

The seal detects accidental damage. Anyone able to alter the document can also replace the seal. Authenticate the source separately when trust matters.

### 2.2  Values and identity

Every value is one nonblank Unicode string. Reject invalid UTF-8, surrogates, U+0000–001F and U+007F inside values. A string composed only of Unicode White_Space characters or U+FEFF is blank. Leading and trailing spaces in other strings are significant.

Use lowercase UUID URNs for record IDs, revisions and links. The exact shape is `urn:uuid:xxxxxxxx-xxxx-Vxxx-Wxxx-xxxxxxxxxxxx`, where x is lowercase hexadecimal, V is 1–8 and W is 8, 9, a or b. Generate fresh random v4 IDs for new objects where possible. All record IDs, the current revision and the parent revisions MUST be mutually distinct.

A parser MUST reject duplicate single fields, repeated identical list values, unknown record kinds, dangling links, unsupported versions, bad seals and trailing bytes. If a resource limit prevents parsing, report the limit and withhold a validity claim.

<!-- page -->

## 3  Record dictionary

Each line in the following table names fields within one kind of record. The first line of each record already supplies its kind and ID. Do not add separate `kind` or `id` fields.

| Kind | Fields |
|---|---|
| `project` | `name description license published revision parent* recovery` |
| `asset` | `name` |
| `file` | `asset name path mime size sha256 sha512? role sourcePath? requires* alternative* derivedFrom* coverage? discovery? method? unresolved*` |
| `copy` | `file store key version? domain?` |
| `event` | `copy at outcome agent` |

Unmarked fields occur once. A question mark permits zero or one. An asterisk permits zero or more distinct occurrences, one line per value. These marks are notation only. Section 4 adds role-specific requirements. Record order and field order carry no meaning. Forward references are allowed.

### 3.1  Project and asset

Exactly one project owns every asset. At least one asset is required. Each asset represents a logical creative item and MUST own one or more files through the file’s `asset` link. Do not merge assets solely because their bytes match.

The project record ID survives revisions. Provide a name, description, honest licence or use statement, UTC publication time, revision ID and instructions for obtaining authorised access separately. Each `parent` is an immediate predecessor revision ID. Predecessors need not be present. A licence statement does not establish ownership.

### 3.2  File

The file ID identifies a representation in one role. It survives a move or a change between local and external storage. New bytes or a new role require a fresh file identity. The required name is descriptive. Use a relative recovery `path` under `data/`. The optional `sourcePath` records the original relative spelling for human review.

Use a lowercase MIME type without parameters. Each side of the single slash matches `[a-z0-9][a-z0-9!#$&^_.+-]*`. Use `application/octet-stream` if unknown. The byte count is unsigned decimal from 0 through 18446744073709551615 with no leading zero except 0. SHA-256 is required and SHA-512 optional. Use 64 and 128 lowercase hexadecimal digits respectively.

<!-- page -->

## 4  What an edit needs

The permitted file roles are `original`, `proxy`, `preview`, `derivative`, `sidecar`, `edit` and `document`. Give proxies and previews distinct identities. Never infer an original from a basename, timestamp or preview.

| Link | Meaning and selection rule |
|---|---|
| `requires` | Each target file is necessary. Follow recursively. A clip can require a sidecar. Use a coordinating record for inseparable siblings. |
| `alternative` | Only edits may declare inactive candidates. Never follow this link automatically. A direct requirement cannot also be an alternative on that edit. |
| `derivedFrom` | Lineage only. Required for proxies, previews and derivatives. Forbidden otherwise. A proxy or preview has one source, an original or derivative of the same asset. |

Every link here names a file ID. Reject self-links and cycles in the union of requirements and lineage. An alternate that becomes active elsewhere in the selected closure is retrieved through its actual requirement. Each `unresolved` value describes a gap without disclosing secrets. Never invent a missing file’s hash.

### 4.1  Edit declarations

Only edit files carry `coverage` and `discovery`, both required. Coverage `complete` requires at least one direct requirement, all direct needs identified and no unresolved label on the edit. Use `partial` with at least one label for known gaps. Use `unknown` when completeness is uncertain, even without labels.

Discovery is `manual` for a person’s inventory, `scan` for software inspection, `mixed` for a reviewed and amended scan, or `unspecified` where evidence is unavailable. A single `method` is required for scan and mixed and forbidden otherwise. Describe the tool, scope and pairing rules. Bind separate scan reports to the saved bytes. An ambiguous active reference or unsupported construct that could hide a dependency MUST prevent a complete claim.

### 4.2  Planning

Start with the requested file IDs. With no selection include every file. Follow only requirements. Count each selected ID once and add sizes with exact integers. External bytes count only files with no package copy. Surface every selected unresolved label and every partial or unknown edit. Any gap prevents a complete recovery claim. An inactive candidate may remain offline when the selected edit does not require it.

A summary MUST report each distinct unresolved string once, with exact Unicode comparison. Retain the individual labels on their records. Identify each selected uncertain edit by path and coverage even when it has no labels. Summary order is immaterial.

<!-- page -->

## 5  Copies, time and safe recovery

Every file has at least one `copy` record. Its `file` field identifies the representation. The store alias and optional failure-domain label each match `[a-z][a-z0-9-]{0,62}`. A domain label cannot establish that two backups are independent.

### 5.1  Locators and observations

The alias `package` means the directory containing this list. At most one such copy may exist per file. Its key MUST equal the file path. It has no version. An external copy uses a separate mapping supplied outside the list. Its key is relative to the mapped root. A version, if present, matches `[a-zA-Z0-9._~+-]{1,256}`. Retrieve that exact version or report it as unsupported.

For the same store, key and version, sizes and all supplied digests for the same algorithm MUST agree. Omission of an optional digest makes no claim. Historical observations apply only to the copy they identify.

An event links one copy with a non-secret agent label, a UTC `at` time and one outcome. Use `verified` for a full match, `mismatch` for conflicting bytes, `missing` for an authoritative absence and `unreachable` for failed access. All times, including `published`, use real Gregorian dates in UTC, years 0001–9999 and the exact shape `YYYY-MM-DDTHH:mm:ssZ` with seconds 00–59. Events MUST NOT postdate publication. Retain conflicting evidence.

### 5.2  Retrieval and verification

1. Require an authorised store mapping. Never fetch a URL, execute a file, contact a service or start a billable transfer just because a list was opened. Keep credentials outside the list.
2. Resolve each path beneath the authorised root. Block links, traversal, special files and redirection. Use exclusive creation and a private staging directory. Leave existing data untouched.
3. Read each chosen copy completely. Compare size and every supplied digest on the raw bytes. Report the copy ID, check time and outcome. Keep prior successes after failure. Distinguish unattempted copies and output failures.
4. Recheck staged destination bytes before release. Never present a failed stage as recovered. A successful byte check grants no authority to delete originals, share content or claim that an editor can reopen it.

### 5.3  Optional reference audit

When requested for recovery, a reference audit MUST inspect the actual staged edit independently of the declared links. Require every active target and every companion imposed by the named policy to be selected and present. Reject unsupported or ambiguous references within the declared scope. An unsuccessful requested audit MUST block release. Report what was checked. A byte-only restore MUST NOT imply editorial readiness.

<!-- page -->

## 6  Names, revisions and extensions

### 6.1  Portable paths

Recovery paths and storage keys are literal, case-sensitive and relative. Separate segments with one forward slash. A path starts with `data/`. A key needs no fixed prefix. The full value has at most 1,024 ASCII characters. Each segment has 1–200 characters and matches the following pattern.

```text
[A-Za-z0-9_~-][A-Za-z0-9_~.-]*
```

Reject trailing dots and segments whose stem before the first dot equals CON, PRN, AUX, NUL, COM1–COM9 or LPT1–LPT9 ignoring ASCII case. No empty segment, absolute root, URL decoding or environment expansion is permitted. File paths must be unique after ASCII case folding. Apply that same folding when testing whether a file path prefixes another as a directory. Reject such prefixes.

For a nonportable relative name, preserve the exact original spelling in `sourcePath` and assign an unambiguous safe path. The sample inventory tool reserves `data/_mapped/` and uses the SHA-256 of the original relative name’s UTF-8 bytes, with an optional short ASCII extension. It retains original case and Unicode in the record. Readers MUST NOT pass `sourcePath` directly to filesystem operations. Report names that require manual host relinking. Do not rewrite native edits silently.

### 6.2  Changes

A semantic change, including new observations, requires a new revision. Record all known immediate parents. Keep branch snapshots until reconciliation. Preserve unchanged project, asset and file IDs, relationships and opaque metadata. If the same file ID denotes different bytes, report a conflict. Timestamps do not resolve it.

Create a new copy ID for any newly written package copy or change of file, store, key or object version. Retain the previous history in its original snapshot. Do not move a successful verification event onto a new storage instance.

### 6.3  Extension keys

A record may contain one value per extension key matching `x-[a-z0-9-]+(?:[.][a-z0-9-]+){2,}`. Use a controlled reverse-domain prefix and a local label. Preserve unknown extension strings on retained records or decline a lossless rewrite. Extensions cannot change core meanings, conceal requirements or authorise side effects.

### 6.4  Optional repository adapters

A repository binding belongs outside the list. No record may require a Git commit, annex key or DataLad installation to determine meaning. A repository adapter MUST verify the resolved bytes against the file record. Its receipt MUST distinguish a checked local object from an unobserved remote copy. Never infer a current copy, a deletion right or a complete handover from a tag, location log, retrieval exit code or command history.

<!-- page -->

## 7  Conformance and compatibility

Claim the exact version and only the capabilities exercised. An implementation may support a subset of capabilities. Every claim must identify resource limits, supported stores and any prerequisite validation.

| Capability | Minimum evidence |
|---|---|
| Read | Detect version, decode fields and resolve identities and copies offline. |
| Plan | Compute the exact selection, byte counts and gaps offline. |
| Validate | Check the complete grammar, seal, values, ownership and graph constraints. Separate these results from availability and byte checks. |
| Write | Emit a valid snapshot. Check output, preserve retained identities and extensions and report scope truthfully. |
| Discover | Identify the supported edit subset. Demonstrate a changed active reference, an inactive alternative and a gap that blocks complete recovery. |
| Verify | Identify the observed copy. Detect unchanged-length damage. Report unchecked, unsupported and attempted copies separately. |
| Recover | Stage the intended files, verify readback and withhold failed output. |
| Audit | State the supported edit subset and pairing policy. Catch omitted active references and distinguish reference checks from playback. |
| Convert | State source and target versions, supported features, identity mapping, discarded information and checks performed. Reject unsupported structures or obtain explicit acceptance of a documented lossy projection. |

### 7.1  Earlier drafts

Versions 0.3, 0.4 and 0.5 use the same record grammar. A multi-version reader MUST validate the exact incoming header and seal. A pure reframe between them changes only the header and seal, preserves the revision and keeps package references rooted in the same directory. Older readers may require this export.

Versions 0.1 and 0.2 use directory packages. A native reader MUST reject an older descriptor presented as an .ml file. A converter MUST validate the source version before interpreting its relationships. Changing a filename alone is never conversion.

For a project-preserving conversion, retain project, asset and unchanged representation identities, remap typed links and preserve external records. When migrating the older directory packages, record a new revision and keep the source untouched. Set missing discovery evidence to `unspecified`. A converter may preserve newer metadata in a documented noncritical extension if ignoring it leaves the old version’s selection safe. Reject extension collisions.

### 7.2  Other standards

An inventory projection may preserve media while omitting the original dependency graph. It MUST disclose its limits and MUST NOT claim complete edit recovery on the strength of file checksums. An archived native list can preserve relationships only if its integrity, provenance and correspondence to the payload are checked. A valid checksum alone does not establish trusted authorship.
