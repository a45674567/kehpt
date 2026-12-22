# Open Media List 0.5 · Verification record

**17 December 2026 · Linux · Synthetic media · Working draft**

## Findings for 0.5

- [Four readers and two compiled writers](../exchange/README.md) agreed on the expanded test set. See the [exchange receipts](../exchange/evidence/results.json) for 95 cases, 40 routes and four fresh lists.
- [Twenty-seven local workflow trials](../comparison/README.md) compared selective retrieval and publication. [Three synthetic handovers](../rehearsals/README.md) exercised related production tasks.
- [History and conflict checks](../versioning/README.md) tested Git and Mercurial. [Git LFS](../versioning/lfs/README.md) tested an additional checkout policy.
- The [sparse streaming test](../tests/large_stream.py) recorded [two 50 GB logical reads](large-stream.json). The input used sparse allocation. No sustained physical transfer rate was measured.

## Question and method

Can a recipient restore a selected edit after the sender’s repository becomes unavailable? A disposable DataLad dataset stored a plain external list and nine annexed payloads. The clone began with zero payloads. The git-annex adapter requested only four objects totalling 114,265 bytes. After disconnecting both repository paths, a Python recipient with an empty executable search path and site packages disabled repeated the audit and recovered byte-identical ordinary files. See the [handover receipt](handover.json).

No editor ran during this handover. The audit applies to the supported OTIO subset and optional XML policy. The stock byte-only mode remains available. The [DataLad trial](../datalad/README.md) separately replayed a trusted command in a fresh clone and reproduced a SHA-256 receipt.

## Evidence by capability

| Regression suite | Passed |
|---|---:|
| Python native, offline, reframe, audit, OTIO and MLT | 46 |
| Node reader and writer | 4 |
| Legacy converter | 10 |
| BagIt | 7 |
| RO-Crate | 9 |
| ASC MHL | 7 |
| Live local git-annex adapter | 9 |
| Rehearsals | 4 |
| Offline revision review | 6 |
| **Total regression tests** | **102** |

The [test log](test-run.txt) covers these suites, 14 legacy round trips through the original 0.1 and 0.2 kits, and 40 exact native round trips between the 0.3, 0.4 and 0.5 tools. The two [conformance](../conformance/README.md) runs are separate. Both [Python](python.json) and [Node](node.json) passed the same 85 manifest cases, including 69 expected rejections. Python also passed 21 verification and recovery scenarios for 106 overall. Do not count shared cases twice when comparing coverage. Manual procedures, hardware loss and concurrent modification remain outside this result.

Separate application trials checked both active-key choices with OpenTimelineIO, and 24 frames and the full mixes for MLT and Blender. Both Blender renders still contained an unexplained 896 extra samples. Matching outputs do not establish correct timing. These tests used synthetic one-second projects.

## Other standards

Nine payloads totalling 168,780 bytes matched on the tested exchanges. Keep the original when accepting lossy projections. Generic RO-Crate and ASC MHL omit edit relationships. A plain bag loses them too. BagIt with its protected Source.ml tag retains the declared graph.

[Independent format tools](validators.txt) included bagit-python 1.9.0, ascmhl 1.2 and ROCrate Validator 0.14.0. BagIt validation succeeded. The ASC MHL reference checker verified nine C4 IDs and accepted both XML schemas. Enforcing availability enabled the previously excluded 9.1 and 22.1 checks. Of 66 required RO-Crate 1.3 checks, 65 passed, zero failed and 21.1 alone was skipped because the crate is attached. No remote file availability claim follows. The installed validator's recommended and optional checks were outside this run.

## Reproduce

From the kit root with Python 3.10+, Node 18+ and an isolated Python environment, run the following. Use the separate media dependencies described in the adapter guides for the last two commands. The optional old-kit comparison executes software from the four supplied directories. Use trusted, unchanged earlier releases only.

```sh
python -B -S conformance/run.py
node node/conformance.mjs
python -m unittest discover -s tests -v
node --test node/wire.test.mjs
python -m pip install -r legacy/requirements.txt
python legacy/test_convert.py -v
python -m unittest discover -s bagit -v
python rocrate/test_bridge.py -v
python mhl/test_convert.py -v
python legacy/check_kits.py ../Open-Media-List-v0.1 ../Open-Media-List-v0.2 ../Open-Media-List-v0.3 ../Open-Media-List-v0.4
python -B -m unittest discover -s rehearsals -v
python -B -S versioning/test_review.py -v
python -m pip install opentimelineio==0.18.1
python tests/check_media.py
python adapters/blender/check.py
```

See the [adapter instructions](../annex/README.md) and [DataLad setup](../datalad/README.md) before these optional Linux trials. Run from the kit root with Git, git-annex, DataLad and GNU sha256sum available.

```sh
python -B -m unittest discover -s annex -v
python -B datalad/check.py
python -B tests/handover.py
```

The standalone trial requires only Python on POSIX. Run `python3 -B -S tests/test_offline.py`. The integrated run needs writable local test storage and a Linux filesystem supporting no-replace rename and regular annex objects. The adapter ignores global Git configuration, so the test explicitly sets identities in its private trial repositories.

The check used Git 2.56.1, git-annex 10.20261215, DataLad 1.8.0, Python 3.12.14, Node 24.22.3, OpenTimelineIO 0.18.1, MLT 7.30.0, FFmpeg 7.1.5 and Blender 4.3.2. The implementations were developed within the same project using coding agents. A separate organisation has yet to implement the core independently. No production footage, live provider, vendor endorsement or commercial editor trial was involved.
