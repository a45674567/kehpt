# Can an editor retrieve only the files an edit uses?

**Yes, with explicit selection.** A regular Git clone and a default Git LFS clone both checked out all nine files. Disabling automatic LFS downloads left the complete manifest readable. Open Media List then identified four required paths for `data/cut.otio`. Fetching and checking out those four left five payloads deferred, or **54,515 bytes (32.3%)** of this particular fixture.

## Reproduce the local experiment

From the 0.5 release directory, use a POSIX machine with Python 3.10+, Git and Git LFS supporting local file transfers.

```sh
python3 -B -S versioning/lfs/compare.py
```

The script emits JSON. Compare it with [the recorded results](results.json), including the four selected SHA-256 hashes. Optionally pass `--scratch /path/to/existing/directory`. The script uses disposable repositories, private process settings, local Git configuration and bare `file://` remotes. It leaves the source examples and existing Git settings untouched. It uses the release's Python reader and the standard library.

Two consecutive runs on Linux with Git 2.56.1 and Git LFS 3.6.1 produced identical results. Each case starts with one commit containing the same [Two-Cards.ml](../../examples/Two-Cards.ml) and the nine files from [complete/data](../../examples/complete/data/). In the LFS cases, the author tracks `data/**` and commits the resulting `.gitattributes`. The manifest stays in Git as ordinary text. Both bare LFS remotes held the nine expected SHA-256 objects.

| Client state | Working files with verified payloads | Payload bytes | Pointer files | Pointer bytes | Local LFS cache bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Regular Git clone | 9 | 168,780 | 0 | 0 | 0 |
| Default LFS clone | 9 | 168,780 | 0 | 0 | 168,780 |
| LFS clone with automatic downloads disabled | 0 | 0 | 9 | 1,160 | 0 |
| After selective fetch | 0 | 0 | 9 | 1,160 | 114,265 |
| After checkout of those four paths | 4 | 114,265 | 5 | 644 | 114,265 |

The manifest was byte-identical in all three clones at 9,486 bytes. The table excludes it, Git history, metadata and filesystem overhead. The cache and working-tree columns report logical file lengths separately. Adding them would misstate disk allocation. All four selected cache objects shared filesystem inodes with their corresponding local remote objects on this machine. A local clone cannot establish bandwidth savings, backup independence, cloud costs or retrieval time.

## How the selection works

In the LFS case, `GIT_LFS_SKIP_SMUDGE=1` during clone leaves pointer text in the checkout. The script also sets `git lfs install --local --skip-smudge` on that disposable client. All clones reported clean Git status. The OML verifier rejected the pointer text as a media mismatch, even though each pointer named the correct SHA-256 and length.

From a checkout with these same paths, use the release's `tools/oml.py` at the location shown by `$OML`. The test obtains the paths programmatically from the manifest. The commands below show the concrete selection. Fetching against a hosted remote may incur charges.

```sh
python3 "$OML/tools/oml.py" plan Two-Cards.ml --select data/cut.otio
git lfs fetch --include='data/B/C0001.MP4,data/B/C0001.XML,data/cut.otio,data/sound/tone.wav' --exclude='' origin main
git lfs checkout data/B/C0001.MP4 data/B/C0001.XML data/cut.otio data/sound/tone.wav
python3 "$OML/tools/oml.py" verify Two-Cards.ml --select data/cut.otio --store media=data
```

The edit requires card B's clip and the separate sound. The clip also requires its XML sidecar. The same-named card A clip, its sidecar, both proxies and the MLT timeline remained pointers. Fetch populated the cache. Checkout made that content usable. All four selected lengths, SHA-256 and SHA-512 values matched the manifest in all three cases.

After checkout the test disconnected its disposable bare remote. The selected four files still verified. A request for the uncached card A clip failed. Preserve the LFS objects separately from Git history and rehearse retrieval before relying on an archive. For small projects where everyone needs all files, ordinary Git is simpler. LFS adds value here when the team deliberately defers most media and can keep a reliable object store.

The experiment checks declared dependencies in a single synthetic snapshot. Editorial relinking, multi-revision history growth, locking, merge behavior, Git partial clone and sparse checkout were outside this comparison. The comma-separated include list is specific to these paths. LFS interprets entries as patterns.

For the installed version’s exact behavior, run `git lfs help install`, `git lfs help fetch` and `git lfs help checkout`.
