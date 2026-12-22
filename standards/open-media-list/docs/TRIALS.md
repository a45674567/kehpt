# Open Media List 0.5

Engineering review  ·  Independent code paths and version control  ·  17 December 2026

**Build the media-aware comparison tool. Keep existing systems for history and storage.** The same list travelled through Git and Mercurial and remained useful after the sender’s repositories became unavailable in a separate handover test.

## 1  What the format contributes

An editor receives a project with two files called C0001.MP4. The filename alone cannot identify the right card. The saved edit points to card B’s clip and a separate WAV. The archive also requires an XML sidecar. A useful delivery includes the edit and exactly those three dependencies.

| Decision | Evidence in this draft |
|---|---|
| Keep .ml independent | The core ran with no Git on its executable search path. A recipient recovered all 114,265 selected bytes from ordinary files. |
| Keep git-annex optional | Prepared tags, a DataLad checklist and the audited Open Media List adapter each recovered the correct four files in all three baseline runs. |
| Audit before release | On six deliberately faulty selections, the audited adapter withheld all six folders. A separate check found every corresponding error in the control outputs. |
| Compare media records | Git and Mercurial preserved exact snapshots. The prototype identified two competing replacements for one edit and a cycle spanning two otherwise valid branches. |

### Limits on the conclusion

The tests establish a practical way to exchange selections. They do not show that a custom format is always necessary. A team that already maintains a correct checklist and checks the delivered cut may gain little from another parser. The stronger case is a handover between tools or organisations that cannot rely on the same repository.

The release remains an experimental working draft. No external maintainer or real pilot team has signed off. All measured results come from synthetic materials on one Linux system. The complete kit includes source, fixtures, per-trial data and reproduction instructions.

<!-- page -->

## 2  Can two implementations exchange a list?

Two separate coding agents implemented C++20 and Rust readers, planners and writers from written rules and published cases. They used separate parsers, graph traversal, serializers and build tools. Another agent designed ten previously unseen cases without inspecting any implementation. This is engineering independence within a single project.

| Exercise | Result |
|---|---|
| Shared cases | All four readers agreed on 85 public and 10 holdout cases. There were 20 valid inputs, including incomplete declarations, and 75 expected rejections. |
| Two-way rewrites | Each of the 20 valid inputs travelled in both directions. All 40 routes preserved the records, including extension values and significant spaces. Each peer wrote a return list. |
| New lists | Each compiled writer created fresh PNG and WAV inventories. The other writer read and rewrote them. Python recovered all four payloads byte for byte. |
| Deliberate gaps | A valid incomplete plan returned status 2. The recovery suite refused incomplete output. A parser rejection returned status 1. |

### The discrepancy the test design exposed

The original 83 public cases and ten holdouts agreed. A reviewer then asked how to report the same unresolved label on two files. The first C++ and Rust implementations returned two copies of the label. Python and Node.js returned one.

Section 4.2 now requires a distinct-label summary. Each underlying record retains its original value. A second regression case covers a filename that would become a directory prefix on a case-insensitive filesystem. Both cases are included in the final 85.

### Language choice

C++20 with OpenSSL is a practical option for native editor plug-ins. Rust is a candidate for a reusable command-line reader. Both use iterative graph traversal and exact totals wider than 64 bits. Neither compiled tool recovers media. Use the Python reference tool for recovery and the Node reader for applications already using JavaScript. The experiments did not rank language speed or safety.

The kit records the build versions, input hashes, per-route plans and output files under `exchange/`. Fresh creation covers one file at a time. The multi-file tests use validated rewrites. Independent implementation by a separate organisation remains open.

<!-- page -->

## 3  Does the list improve recovery?

The benchmark used a checked local DataLad clone with no annex payloads for each run. A fixed answer key defined the correct paths and SHA-256 values before retrieval. Three methods ran in rotating order, three times per scenario. Only the Open Media List workflow included an edit check before publication.

| Workflow | Correct handovers | Faulty folders released | Median for correct recovery |
|---|---|---|---|
| git-annex, prepared tags | 3 of 3 | 6 of 6 | 191 ms |
| DataLad, explicit paths | 3 of 3 | 6 of 6 | 549 ms |
| Open Media List, annex and audit | 3 of 3 | 0 of 6 | 1,029 ms |

All correct runs retrieved four files totalling 114,265 bytes. The audited path took longest on this small local example. It issued several per-file commands and checked extra digests. The two controls batched their requests. The timing includes command startup, staging and verification, excludes setup and cloning, and cannot isolate the cost of the audit.

### Two controlled mistakes

**Omitted sound.** All selectors left out a required WAV. Each workflow retrieved the three requested files totalling 18,187 bytes. Every selected file matched its digest. The audit found the unresolved audio reference and withheld the folder.

**Stale camera selection.** The saved edit now referred to card A. All selectors still requested card B. Each retrieved 114,265 bytes. The correct result would have been 142,060 bytes. Two files were missing and two were extra. A name-only check would have missed the substitution.

### What can be reused

An independent scan of active OTIO paths plus the XML rule identified all 12 faulty control folders and flagged none of the nine correct folders. Either control could run a comparable check before publication. No workflow automatically repaired a bad selection.

These are deliberately imposed faults. They measure detection in this fixture. Human setup effort, network traffic, cloud costs and time to an editor-approved cut remain unmeasured. See `comparison/results.json` for the full 27 runs and `comparison/README.md` for accounting rules.

<!-- page -->

## 4  Should we write our own version control?

**Build a read-only three-way reviewer first.** A custom repository would also need durable transactions, replica coordination, permission checks, locking, retention, migration and recovery tooling. The measured gap concerns editorial meaning.

### What changed on two branches?

We committed a base and two direct children in both Git 2.56.1 and Mercurial 7.2.6. Each system retrieved all nine stored snapshots exactly across three cases. We then ran Git’s ordinary line merge and a separate comparison by record identity. The latter works offline on three .ml files.

| Pair of changes | Git text conflicts | Media-aware review |
|---|---|---|
| Rename two different assets | 2 regions | No structural conflict detected. |
| Replace the same cut twice | 3 regions | Competing file IDs claim one edit asset and the same recovery path. |
| Add different dependencies | 2 regions | Each branch is valid. Together the requirements form a cycle. |

Changing the revision and seal produces line differences even when two editors change unrelated labels. The prototype compares fields, checks ancestry and tests the combined graph in memory. It writes no merged list. A person must choose between competing cuts. Mercurial was tested for exact history only.

### Git LFS as another storage option

Ordinary Git and default Git LFS both materialised nine files in the local test. With automatic LFS downloads disabled, the clone held nine pointers. A selective fetch and checkout recovered the four needed files, leaving 54,515 bytes deferred. A clean Git status alone did not prove that media was available. The local cache shared inodes with the source, so these figures establish neither network savings nor an independent backup.

Run `versioning/review.py` with a base, left and right snapshot. The kit includes all three branch pairs and the [Git merge-file documentation](https://git-scm.com/docs/git-merge-file) describes the comparison baseline. Further evidence is in `versioning/evidence/` and `versioning/lfs/`.

<!-- page -->

## 5  Which approach fits each team?

| Setting | Suggested starting point |
|---|---|
| One editor, intermittent connectivity | Keep dated, validated .ml snapshots and redundant media. Add Mercurial or Fossil for distributed history without Git. |
| Multiple drives and archives | Use git-annex for locations and selective transfer. DataLad adds saved datasets and trusted replay. Keep an ordinary-file exit route. |
| Existing Git hosting | Consider Git LFS where the host permits the file sizes. Test deferred checkout, restore and recurring charges. |
| Facility editing binary projects | Evaluate Perforce P4 exclusive opens or Subversion locks. Rehearse recovery of a lock when an editor is unavailable. |
| Automated processing | Evaluate DVC for inputs and pipeline outputs. For object-store branches, examine lakeFS deployment terms. |
| Long-term preservation | Consider OCFL for preservation structure and a separate backup tool such as restic. Rehearse recovery with another operator. |

### What still blocks a release decision

The photography rehearsal recovered B’s original and XMP, retrieved the preview independently and rejected a same-size substitution. An editorial rehearsal reproduced 24 pictures, 48,000 sound samples and an additional look and caption pass. A migration rehearsal rejected a truncated transfer, then restarted from zero against the second authorised store.

A separate sparse-file check read 50 billion logical bytes twice and caught a changed final byte. The initial allocation was only 8,192 bytes. It tests length handling and streaming verification. It cannot stand in for a real 50–100 GB project.

Before freezing the format, recruit an outside maintainer and three authorised production teams, and test on a non-Linux host. Alternate the established workflow and the list-based workflow. Record operator interventions, omissions, excess bytes, silent substitutions and time to an approved result. Require three complete handovers with no false success.

### Sources

Halchenko et al. (2021), [DataLad](https://doi.org/10.21105/joss.03262), JOSS 6(63), 3262. See also [git-annex](https://git-annex.branchable.com/git-annex-get/), [Git LFS](https://git-lfs.com/) and [Mercurial](https://www.mercurial-scm.org/). The decision matrix in `versioning/OPTIONS.md` links the upstream manuals and licence terms for each option. Only the named local trials supplied measurements.
