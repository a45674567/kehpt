# Review two branches offline

**Use an existing history system and add media-specific review.** A local creator can start with ordinary named snapshots. A team can retain exactly those bytes in Git, Mercurial or another history system. [Options and references](OPTIONS.md) compares workflows and licence constraints. [Git LFS experiment](lfs/README.md) tests deferred checkout.

## Run without Git

From the kit root, give the reviewer three authentic lists from the same project. The left and right lists must be distinct direct children of the supplied base, each with exactly one parent.

```sh
d=versioning/evidence/two-cuts
python3 -B -S versioning/review.py "$d/base.ml" "$d/left.ml" "$d/right.ml" --select data/cut.otio
```

Expected exit 2 for these competing cuts. Use `separate-fields` in place of `two-cuts` for a pair with no detected structural clash. Omit `--select` to compare whole-inventory summaries.

| Exit | Meaning |
|---|---|
| 0 | No detected structural conflict under these checks. The report makes no editorial approval or merge decision. |
| 1 | A file, parent link or identity constraint failed. Resolve that failure first. |
| 2 | Inspect `reviewFlags` alongside the original snapshots and the before/after plans. |

The command matches records by UUID, ignores field order and revision bookkeeping, and lists changed field names. It checks direct ancestry, retained identities and extension preservation. It flags delete-versus-change, different changes to one record, competing file paths and competing replacements for one edit asset. If those checks pass, it evaluates the combined changes in memory to detect graph violations. It neither writes a merge nor updates a repository. The plan covers declarations only. A changed locator or a timeline still needs separate retrieval, verification and editorial review.

This prototype intentionally flags some compatible changes to one record. It cannot infer intent from identical names, choose a preferred take, find a missing common ancestor, validate a multi-parent history or detect every conflict spanning multiple records. Supply only trusted snapshots. Parent UUIDs and self-contained seals do not authenticate ancestry. The optional report contains private IDs and paths.

## Measured comparison

We created three synthetic pairs of direct children. The two cut revisions describe a changed active video and a differently named cut. They are list fixtures with computed digests. The comparison never opens the media. Each tool received the same three list files per case. In both Git 2.56.1 and Mercurial 7.2.6 we committed the base, committed one child, checked out the base again, committed the other child and read all three snapshots back exactly. No remote was involved.

| Branch pair | Git merge-file conflict regions | Offline review |
|---|---:|---|
| Different asset labels | 2 | No structural conflict detected |
| Different cut replacements at one path | 3 | Same edit asset and same destination claimed by competing IDs |
| Separate requirements that create a cycle together | 2 | Combined dependency cycle detected |

The line merge sees changing revision and seal lines even for unrelated edits. Git's reported regions are text conflicts. They do not count editorial problems. We tested the unconfigured Git line merge only. A custom merge driver could invoke the same checks. Mercurial was tested for exact history, not for merge performance. Neither history tool validated the contents.

Reproduce in a trusted Python environment with Git and Mercurial available. The experiment uses disposable local repositories and a new output directory. Its review subprocess runs with an empty executable search path. Compare [recorded cases](evidence/results.json).

```sh
python3 -B -S versioning/test_review.py -v
python3 -B versioning/check.py new-comparison
```

The history test used a separately installed Mercurial 7.2.6. See [Mercurial](https://www.mercurial-scm.org/) and [Git merge-file](https://git-scm.com/docs/git-merge-file). Both tools remain optional.
