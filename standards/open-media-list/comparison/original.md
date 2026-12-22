# Recovering a cut from a fresh local clone

**The practical gain was checking the cut before handing over files.** With a correct selection, all three methods delivered exactly the same four files. With a faulty selection, each method fetched the requested bytes. The adapter caught the missing dependencies before releasing a folder. A separate check of the edit alone also found every missed dependency in the control outputs. Either control could apply that check before release.

[Reproducible benchmark](benchmark.py) · [Per-trial results and fixed answers](original.json)

## Design

On 17 December 2026 UTC we used three synthetic cases, three workflows and three cycles. Each cycle rotates the execution order within each case so every method runs first, second and last once. Each of the 27 trials starts with a new DataLad clone of a local dataset at a checked Git commit. `git annex find --in=here` must show zero local payloads. Cold here means an empty receiving annex. The source and operating system caches can remain warm.

Each source has the same nine files from [the complete example](../examples/complete/data/), with one targeted change in the third case. The answer key at the top of the script fixes paths and SHA-256 values independently of the selection mechanisms. The task requires an ordinary, byte-exact folder containing the edit, the referenced camera clip, its same-stem uppercase XML companion and the separate WAV. Pairing XML is an explicit policy. Both cards have a clip named C0001.MP4.

| Case | Selection prepared for all three methods | Correct answer |
|---|---|---|
| Correct | OTIO, B clip, B XML and WAV | All four, 114,265 bytes |
| Omitted WAV | Same selection with the WAV left out. The file is still available. | Original four, 114,265 bytes |
| Stale B | Revised OTIO now points to A. All three still select B, B XML and WAV alongside the revised edit. | Revised edit, A clip, A XML and WAV, 142,060 bytes |

The revision changes only the active video target from `B/C0001.MP4` to `A/C0001.MP4`. We refresh the stored edit, its tag, file hashes and applicable identities. The selectors deliberately retain the old dependency choice. The omission case removes the WAV dependency from the declared complete graph. Neither fault simulates a failed download.

- **Audited** runs [the annex adapter](../annex/recover.py) with [Two-Cards.ml](../examples/Two-Cards.ml) or an amended test copy, `--select data/cut.otio --alias media --from origin --audit --paired-xml` and the source commit pin. It checks pointers, retrieves by key and checks both source and staged bytes. An independent scan of the staged OTIO and the XML rule gates publication.
- **Tags** uses `git annex metadata --set selection=job` on the prepared files at the source and a single `git annex get --from=origin --metadata selection=job` on the receiver.
- **Checklist** reads a prepared plain list of paths and supplies them to a single `datalad get -s origin` call. Neither control reads Open Media List to create its selection, fetch or check bytes.

The control harness checks the retrieved bytes against the SHA256E key and rereads each ordinary destination before renaming the stage to a new folder. The adapter also checks the declared SHA-512 where supplied. The controls contain no pre-release editorial validation. Their successful exit means they satisfied their own requests. An untimed referee compares the actual cached and published file sets and digests against the fixed answers. It also reads active Clip.2 references from the two flat tracks in each published OTIO, pairs XML and reports missing paths without reading any selection source. This small diagnostic assumes the supplied edit structure.

## Results

Each row below includes three fresh runs. Exit 0 counts successful workflow commands. Exact counts require a published folder matching the complete answer key. A blocked handover leaves no folder and cannot count as an exact recovery.

| Case | Method | Exit 0 | Published | Exact | Median recovery ms | Payload bytes per run |
|---|---|---:|---:|---:|---:|---:|
| Correct | Audited | 3 | 3 | 3 | 1,028.89 | 114,265 |
| Correct | Tags | 3 | 3 | 3 | 191.02 | 114,265 |
| Correct | Checklist | 3 | 3 | 3 | 549.29 | 114,265 |
| Omitted WAV | Audited | 0 | 0 | 0 | 879.34 | 18,187 |
| Omitted WAV | Tags | 3 | 3 | 0 | 151.30 | 18,187 |
| Omitted WAV | Checklist | 3 | 3 | 0 | 539.67 | 18,187 |
| Stale B | Audited | 0 | 0 | 0 | 1,035.73 | 114,265 |
| Stale B | Tags | 3 | 3 | 0 | 157.80 | 114,265 |
| Stale B | Checklist | 3 | 3 | 0 | 547.41 | 114,265 |

Every omission trial lacked the WAV with zero extras. Every stale trial lacked both A paths and included both B paths as extras. No bytes differed at paths shared with the answer key. The adapter withheld six incomplete outputs after retrieval. Its cache still held the selected bytes. The separate OTIO diagnostic identified the misses in all 12 faulty control folders and reported none in the nine correct folders. No method repaired an incorrect selection.

### Accounting and limits

- `fetchedPayloadBytes` sums reported sizes of newly present annex payloads. Every clone started empty and these files had distinct keys. Local filesystem copying, caching or deduplication may change physical I/O. This metric excludes metadata and protocol overhead. No network traffic or cloud costs were measured.
- `stagingReadBytes` counts logical application reads derived from verified sizes. Copying plus destination verification reads each payload twice, so the correct runs account for 228,530 bytes. `auditReadBytes` counts the OTIO read plus one byte per available required companion in the audit, 5,377 bytes on a correct run. These counts exclude internal tooling, operating system read-ahead and metadata. The independent referee reads all fetched content and any published copies once more. `refereeReadBytes` reports its separate total. `null` means a check did not run or there was no output to inspect.
- `recoveryMs` starts after cloning and empty-cache checks. It covers selection, command startup, retrieval, staging, verification, any configured audit and publication or refusal. Clone time is separate, with a median of 851.25 ms across 27 runs. Fixture construction, tag assignment, checklist preparation and referee scoring are excluded. This was a tiny local trial. The adapter makes several per-file calls while the controls batch requests. Timings do not isolate the price of auditing or predict production performance.
- Human preparation, authoring errors, editor reopening, playback, rendered quality and remote reliability remain unmeasured. Faults were imposed deliberately. Frequencies describe this test design. They cannot estimate failure rates in the field.

## Reproduce

Use a trusted Linux system with Python 3.10+, Git, git-annex and DataLad on PATH. The recorded run used Python 3.12.14, Git 2.56.1, git-annex 10.20261215 (full build ID in the JSON) and DataLad 1.8.0. Run from the kit root in a dedicated Python environment.

```sh
python -m pip install datalad==1.8.0
python -B comparison/benchmark.py > my-results.json
```

The script uses disposable local repositories, a private home, local Git author identities and local Git file transport. Local identities matter because the adapter ignores global Git configuration. It removes trial directories on exit. Progress goes to standard error. A shorter diagnostic run accepts `--cycles 1`. The reported run used the default three cycles. All results concern this fixture and toolchain.
