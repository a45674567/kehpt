# Companion profiles for review

**Candidate guidance for 0.6.** This is an implementation experiment using existing 0.5 records. It changes no grammar, header or mandatory field. Compatible 0.3–0.5 readers already understand the file edges. A reader that only sees the list cannot detect an omitted edge on its own.

## Two inputs and separate results

The sender makes a list. Before opening it, the receiver records the intended job, exact logical paths and roles, expected companion edges, and any independently known SHA-256 values. Keep this brief separate from the package and under the recipient's control. A brief generated from the received list is only an inventory check. The binding is an application convention. No JSON document is required for OML conformance.

1. Read the list as data. Retain its seal, original bytes and all opaque extension fields on retained records. Evaluate the requested selection and its transitive requirements.
2. Match brief names against `sourcePath` if present or the portable path below `data/` otherwise. Use exact comparison and reject ambiguity. Use only validated portable paths for file access. Flag missing or unexpected files, wrong roles, different pinned bytes and required edges absent from the graph. Check lineage independently of retrieval.
3. Read every selected representation from authorized sources. Report unknown coverage, missing bytes, mismatches, unmapped stores and unchecked editor behavior separately. A passed brief provides evidence only for its author’s stated scope.
4. Reopen the intended representation in the named editor and compare with the agreed baseline when the job demands it. Do not infer editability, licensing, human approval, replication or authenticity from a matching digest.

| Job | Positive fixture | Negative control |
|---|---|---|
| Retouch | Selected RAW requires the reviewed same-card XMP. Keep catalogue, masks and other app files when needed | Remove the edge but keep both files and reseal. The checklist must fail |
| Conform | Edit needs picture, separately recorded audio, caption and colour transform. A proxy points to its source through lineage | Remove a requirement or substitute the wrong camera bytes. A playable proxy cannot satisfy a missing original |
| Archive | A master requires the supplied contextual notes. Pin agreed digests and record copy locations separately | Omit the notes, reuse the wrong version or supply corrupt bytes. Block publication of the requested restore |
| Review | A review render and its required captions travel together. Public feedback can be exported separately | Any change of revision requires fresh approval. A previous sign-off never transfers automatically |

Use the existing converters only for their declared scope. The [BagIt exchange](../bagit/README.md) can preserve the graph using its checksummed source list. [RO-Crate](../rocrate/README.md) and [ASC MHL](../mhl/README.md) inventory projections can lose edges. Retain originals and conversion receipts. [Legacy migration](../legacy/README.md) remains explicit. No claim of adoption is made.
