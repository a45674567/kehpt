# Selective recovery from git-annex

This optional adapter reads v0.3, v0.4 and v0.5 lists. It maps one user-selected external alias to the `data/` tree of a trusted local annex repository. It can recover a single file or the selected file and its declared requirements. It never calls `drop`, `sync`, `push` or a metadata setter.

## Reproduce a cold clone

Run from the kit root on Linux with Python 3.10+, Git and [git-annex](https://git-annex.branchable.com/install/) on PATH. No third-party Python modules are needed. The tests use disposable synthetic repositories, per-repository Git identities and local transfers only. A skipped test means the required environment was unavailable.

```sh
python -B -m unittest discover -s annex -v
```

The first test creates a nine-file archive and clones it without local object sharing. The list travels as ordinary Git data. The receiver starts with zero media objects. Planning and an attempted offline recovery leave that count unchanged. An explicit local retrieval then brings back **four files, 114,265 bytes**. The test compares every output to the fixture, verifies again using the ordinary directory reader and repeats without a remote. The rest of the suite checks incomplete lists, changed keys, earlier list syntax, unsupported versions, unavailable content, missing dependencies and output protection.

## Operate an existing trusted receiver

Use a normal initialized worktree with an ordinary `.git` directory. Obtain the full expected commit ID and authenticate the list independently. The pin identifies the Git tree used for key lookup. It does not authenticate the list. The adapter ignores global Git configuration. Configure the identity locally in the test repository before fetching if needed. Confirm that the named remote resolves to exactly one authorised absolute local path to a second initialized Git worktree. The example assumes the receiver contains the two-card fixture, that the sender supplied `$PIN`, and that `restored` does not exist.

```sh
python annex/recover.py plan receiver/Project.ml \
  --repo receiver --alias media --commit "$PIN" --select data/cut.otio --hints

python annex/recover.py recover receiver/Project.ml \
  --repo receiver --alias media --commit "$PIN" --select data/cut.otio \
  --from origin --audit --paired-xml --out restored

python tools/oml.py verify receiver/Project.ml \
  --select data/cut.otio --store media=restored/data
```

- **Preflight.** Every selected representation must have exactly one copy under the named alias. Each path must equal `data/` plus its unversioned key. HEAD must match the full pin. The selected index and committed annex keys must agree. Each supported SHA256E key must match declared length and SHA-256. Planning checks local presence without retrieving or hashing content.
- **Retrieval.** Omit `--from` for local objects only. Supplying it authorises the named local remote for missing keys during recovery. The adapter batches distinct missing keys in one [git annex get --batch-keys](https://git-annex.branchable.com/git-annex-get/) and opens each expected object again even when the command reports success. Use `--jobs 1` to limit concurrency or choose 1–32 jobs. The default is four, capped by the number of missing keys. A batch failure can leave partial cache contents. Transfer status and source verification are separate. It reads only regular objects under `.git/annex/objects/` using no-follow opens. Annex worktree links never become recovery inputs.
- **Publication.** The adapter verifies length, SHA-256 and optional SHA-512 while staging, then rereads the staged bytes. `--audit` requires an independent active-reference check for a supported OTIO cut. Add `--paired-xml` to require the same-stem XML policy. Without an audit, omitted dependencies can remain undetected. No editor is launched. The private staging directory becomes the new output using Linux no-replace rename only after checks pass.
- **Receipts.** JSON goes to stdout on success or stderr on a blocked run. Read `published`, per-file transfer and verification outcomes and the audit separately. Earlier checks survive a later failure. The source check concerns the receiving annex object. The original external copy remains unconfirmed. Previously fetched objects can remain cached after a failed attempt. The output contains selected regular files only.
- **Hints.** `plan --hints` emits optional `omlrole` and edit-specific `omlcut` suggestions in the receipt. No tags are written. [Annex metadata](https://git-annex.branchable.com/git-annex-metadata/) follows content keys, so identical files can share hints across different roles. Always resolve the selection from the list.

## How the faster paths work

The [Git batch reader](https://git-scm.com/docs/git-cat-file) compares the exact mode, blob ID, type and size for each selected path in the pinned commit and the receiving index. Locked pointers must have the expected relative depth, object layout, repeated key, declared size and digest. The adapter opens validated paths beneath the annex root without following worktree links. For unlocked files it delegates key interpretation and object resolution to the upstream batch commands. Nonstandard layouts can fail closed. Content already present requires no annex process on the locked path.

`--direct` requires recover and an explicit `--from`. The adapter uses the receiving cache first and resolves any remaining keys with [contentlocation](https://git-annex.branchable.com/git-annex-contentlocation/) in the named local source. It opens those regular files directly, without calling get or recording a new replica. Receipt entries marked `direct read` identify this choice. The per-file source and destination checks establish integrity, independent of the transfer status. This mode requires direct filesystem permission and a stable source. Use ordinary cached delivery when the receiving repository should retain the objects.

For files of at least 4 MiB declaring both digests, a worker computes SHA-512 in order while the main thread computes SHA-256 and copies the current block. At most one secondary block is pending. Verification waits for the last digest before acceptance. The same procedure checks the staged copy. No checksum, audit or final HEAD check is skipped.

## Limits

Use trusted, stable repositories and configurations, trusted binaries and a private output parent. Git and git-annex can maintain local logs and caches. Local paths may be mounted storage. Check permissions and costs separately. Keep receipts private because they include identifiers and paths.

The adapter excludes bare and linked worktrees, untrusted or concurrently changing repositories, custom remote helpers, special remotes, network URLs, encrypted stores, hard-linked objects, ambiguous aliases, remapped keys and versioned locators. It uses a 5,000-file selection limit and a default 120-second timeout per Git invocation. Set `--timeout SECONDS` for the whole get batch when retrieving large data. No automatic retry, deletion, metadata publication, retention decision or proof of redundant backup is provided.
