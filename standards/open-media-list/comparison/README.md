# Can an audited handover match git-annex?

**On the two local fixtures, a running Open Media List session delivered four verified files in about the same time as a prepared git-annex batch followed by ordinary-file staging.** A fresh process for every request was slower. The results establish feasibility for local use. They cannot establish general speed parity across storage providers, repositories or DataLad operations.

## Compare the same delivered files

Medians in milliseconds across six fresh receivers per method and size. A persistent worker accepted requests through pipes. Each receiver began with no annexed payloads. We rotated order so each method occupied each position twice. The small selection totalled 114,265 bytes. Replacing the WAV with seeded synthetic PCM produced a 33,572,663-byte selection. No editor playback was measured.

| Operation | Small | Larger | Receiver after success |
|---|---:|---:|---|
| Native git-annex get only | 130.6 | 218.0 | Cache only |
| Native git-annex get and SHA-256 checked delivery | 133.1 | 311.7 | Cache and output |
| Open Media List session with both hashes and edit audit | 133.8 | 293.5 | Cache and output |
| Same session using direct local reads | 47.9 | 149.3 | Output only |

The first row is an intermediate timing inside the second row. The control received a prepared key list and used `git annex get --batch-keys --from=origin -J4 --quiet`. It streamed to a private directory, checked SHA-256 on the source and readback, then renamed the directory. The session included request processing, manifest validation, dependency selection, Git checks, transfer, both declared digests on source and staged files, an OTIO reference check, XML policy, no-replace publication and a JSON reply. The independent referee checked output hashes and the expected cache path set after each timing.

The session's one-time startup and readiness probe took 38.89 ms. Direct mode requires read access to the source filesystem and omits replication. A cache-only command and a direct delivery have different results. A project requiring another replica should use cached recovery.

The larger native deliveries ranged from 245 to 375 ms and the cached sessions from 268 to 326 ms. These ranges overlap. Differences of a few milliseconds should not guide purchasing or service guarantees. The [initial sequential run](sequential.json) and [final run](session.json) were measured separately. The final code overlaps the two hashes for large files. Host load also varied, so the change in medians cannot be attributed entirely to hashing.

## What happened to the original one-second recovery?

A separate comparison used fresh DataLad clones of the same two-card fixture. Each method ran seven times, rotating through all positions. The previous adapter ran from [its unchanged source](previous.py) in the same trial. All 49 correct runs returned the required files and byte counts.

| Method | Median ms |
|---|---:|
| Previous adapter | 1,113.5 |
| DataLad get with prepared paths | 592.9 |
| New adapter launched once per request | 173.6 |
| git-annex with metadata selection | 159.4 |
| git-annex with four jobs and prepared paths | 145.6 |
| New adapter called inside Python | 132.1 |
| New process with direct reads and no receiver cache | 110.9 |

The one-shot command took about one sixth of the previous time. In-process use avoided startup. The DataLad workflow includes its CLI startup and dataset-level work. The git-annex controls used JSON and different selectors from the precomputed-key benchmark above. Compare methods within each table.

We also ran one missing-audio and one stale-camera case per method. Each of the four audited paths blocked both faulty releases. All three controls delivered the paths they were asked to retrieve. The independent edit check identified the omissions in the control outputs. A correct proof of transfer can coexist with a wrong editorial selection. The controls could add this check.

## Reproduce and interpret

From the kit root on Linux with Python, Git, git-annex and DataLad installed, run the following in a trusted working directory with writable temporary space.

```sh
python3 -B -S comparison/session.py > local-session.json
python3 -B -S comparison/speed.py > local-comparison.json
```

- [Session code](session.py) and [36 observations](session.json) include the raw cache-only times and startup probe. This test uses local Git clones with git-annex initialised at a pinned DataLad commit.
- [Seven-method code](speed.py) and [63 observations](results.json) include 49 timings for correct inputs and 14 fault trials. The embedded case executes in the benchmark process. The session benchmark includes pipe communication.
- [Earlier v0.5 study](original.md) and [27 original trials](original.json) document the earlier method and fixture. Those observations are historical and excluded from the new medians.
- [Unit test log](../evidence/tests.log), [dataset integration](../evidence/integration.json) and [disconnected handover](../evidence/handover.json) cover failure checks and portability.

Tested on one Linux host with Git 2.56.1, git-annex 10.20261215, DataLad 1.8.0 and Python 3.12.14. Creation and clone setup were excluded from recovery timings. A cold receiving annex says nothing about OS disk caches. No physical network, encrypted provider, multi-user contention, production-sized project or other operating system was benchmarked. Native CLI delegation preserves installed functionality and adds no speed claim for arbitrary commands.
