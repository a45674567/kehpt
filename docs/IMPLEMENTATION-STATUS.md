# Kehpt and Open Media List implementation review

**Release decision · Local engineering pilot only.** The combined source runs an end-to-end media handover and browser review on Linux. The public desktop release, hosted service and OML v1 remain unreleased. The [Linux Studio CLI](RUST-PORT.md) now implements all 65 operator command paths in Rust. It also ships an offline delivery verifier. Browser review runs in the same Rust binary with an embedded HTML and JavaScript client. The Rust sync client and coordinator can each exchange files with the Python reference. The [1 GiB audio trial](oml/OML-MEDIA-SYNC.md) used a single Linux host. Independent workstations and real network interruptions still need testing.

[Try the native workflow](oml/OML-HANDOVER.md) · [Check metadata and frame timing](oml/OML-MEDIA.md) · [Run the browser demo](../services/studio/README.md) · [Inspect 39 work items](oml/KEHPT-OML-BACKLOG.csv) · [Original release sequence](oml/KEHPT-OML-ROADMAP.md)

## What can be used now

1. **Send.** Choose a pinned album or a local job brief specifying originals and companions. Review the selected paths, then confirm the export. Direct album exports retain identities automatically in the same catalogue. A job brief can reference an explicit parent. Albums and gather receipts create flat inventories.
2. **Receive.** Inspect the graph, compare an independent brief, verify the copies, find moved media by digest and recover to a new directory. The [Rust converter](oml/OML-CONVERSION.md) and [Python SDK](../standards/open-media-list/SDK.md) measure losses after a BagIt or RO-Crate round trip. The Rust tool also handles single-generation ASC MHL 2.0 inventories, legacy 0.1 and 0.2 packages and native 0.3 through 0.5 headers. Linux checks covered both directions with the ASC reference tool, eight early package imports, 14 legacy round trips and 40 byte-exact native round trips with original release readers. The standard and readers work without Git, Kehpt or a service.
3. **Review.** Pin an authorized package in a private workspace. Generate proxies and waveforms, search cuts and timed text, compare shot colors, issue a scoped local invitation, leave comments and approve a specific version.
4. **Leave.** Export the whole approved package and non-internal feedback, restore a prior version, or copy the workspace for recovery. The backup retains original arrival times and omits video appearance permissions and marks. Local decisions remain tied to the original revision. New revisions do not inherit approvals.

The [offline Rust package tool](oml/OML-PACKAGES.md) checks and restores media from local storage mappings without a vault. Linux tests include all 85 manifest cases and 21 fault scenarios. The [Rust timeline commands](oml/OML-TIMELINES.md) scan OTIO and flat MLT edits, gather trusted Blender report references and check direct OTIO dependencies before publication. Tests include an intact but incomplete manifest, a recovered MLT render and a Blender VSE reopen.

Operators can [review suggested tags and manually mark appearances](oml/OML-VIDEO-TAGS.md). Private appearance search is disabled until a grant and reviewed time range exist. It creates no biometric index. No live consent workflow or automatic face matching was tested.

The [sample clip and captions](../examples/oml-review/Project.ml) demonstrate the complete two-file package. The fixture was produced by FFmpeg and contains synthetic material only.

## Evidence by milestone

The [backlog](oml/KEHPT-OML-BACKLOG.csv) records 16 locally verified items, 12 partial implementations, 10 external gates and 1 discovery item. Local verification means the listed software behavior was observed on this Linux computer. It gives no certification for other platforms, production performance, consent or external adoption.

| Milestone | Evidence obtained | Main remaining release condition |
|---|---|---|
| M0 · Repository | Separate Cargo lockfiles, independent kit extraction, native build and local Python source/wheel builds | Rights review, hosted CI and rollback on supported hardware |
| M1 · Handover | Catalogue identities, concurrent export checks, desktop confirmation, moved media, Unicode mapping and verified resume with missing originals | Removable-drive fault trials, power loss, desktop usability and accessibility |
| M2 · Find and deliver | Tag approvals, opt-in appearance search, metadata controls, frame maps, interrupted encoding, eight-clip retrieval and SDK trials. Blender 4.3.2 recovered the intended picture and 48,000 matching source audio samples | Labeled production projects, camera codec trials, consented video identity work, Resolve and Lightroom reopening |
| M3 · Review | [Branded collections and access policies](oml/OML-DELIVERY.md), [paired previews](oml/OML-COMPARISON.md), [local mentions and files](oml/OML-FEEDBACK.md), thread actions, marked regions, public and staff scope, password, approval, sign-out, revocation, range requests, offline exit and mock notification | External hosting, tenant isolation, attachment scanning, live provider integration and independent security assessment |
| M4 · Storage | [Read-only storage tests](oml/OML-STORAGE.md), local and loopback S3 range retries, verified offline pins, USD forecasts, monthly limits, isolated recovery, generic marker CSV | Live NAS and S3, managed billing, provider multipart faults and editor exchange |
| M5 · Drive | [Two loopback drives](oml/OML-DRIVE.md), block verification, preload, eviction, reconnect, FFmpeg timed seeks and identical MLT offline render | No FUSE device available. Filesystem mounts, interactive editors, real-time dropped frames and OS qualification remain |
| M6 · Writes and identity | [Local leases and save recovery](oml/OML-EDITS.md), [offline submissions, lock priority and ticket revocation](oml/OML-SYNC.md), [resumable media transfers](oml/OML-MEDIA-SYNC.md), [full-disk recovery and four guest restarts](oml/OML-RECOVERY.md), [mutual TLS](oml/OML-SECURE-SYNC.md), simulated bearer validation and SCIM account disable | Independent physical hosts, shared filesystem writes, hardware power loss, live SSO, full SCIM, SAML and independent assessment |
| OML · Standards | Existing 0.5 grammar retained. Optional 0.5.1 repository tooling still runs. Candidate companion guidance and a public Rust library interface added | Independent implementation, stewardship, publication rights, pilots, freeze and review |

## Local test record

The drive pass tested rclone HTTP, FFmpeg and MLT with a local alias. The storage pass ran Studio with rclone 1.60.1-DEV and a local S3 test server. The client delivery pass ran Studio with ExifTool 13.25 and FFmpeg 7.1.5 and the loopback browser review on Linux. Earlier passes also ran 51 standalone Python tests, 7 BagIt tests, 9 RO-Crate tests, 17 native integration tests and 106 Python conformance cases. The Rust workspace build, desktop tests, packaging and additional independent reader checks are recorded from the earlier pilot. Counts overlap where implementations consume the same fixtures. All tests used controlled fixtures or temporary directories.

| Check | Observed result |
|---|---|
| Rust workspace including native CLI and desktop | 211 passed, 19 ignored by the existing configuration. Native build, desktop engine pairing and Clippy with warnings denied passed |
| Native gather and job integration | 5 gather, 5 direct album and 7 native tests passed. Coverage includes old catalogue upgrades, rescans, wrong bytes with matching size and time, concurrent exports, stale approvals, recovery and missing dependencies |
| Optional service | 107 tests passed. Includes certificate and ticket checks, private endpoint rules, SQLite capacity limits, pre-commit retry, earlier journal recovery, resumable media transfer, offline sync, authorization at commit, receipt recovery, process exits at three save boundaries, expired and revoked leases, competing imports, drive isolation, cache limits, remote changes, interrupted and denied reads, changed manifests, concurrent budget enforcement, offline recovery, inherited restrictions, logical drive changes, approval-bound metadata, routed mentions, attachment grants and integrity, offline delivery verification, restricted comparisons, changed masters, stale tabs, thread visibility, tag review, appearance expiry and withdrawal, timestamp-preserving recovery, embedded metadata conflicts, field approval, variable-rate frame lookup, interrupted encoding, cache integrity, search ranking, identity, backup, revocation and rclone alias |
| Two virtual machines | [Measured failure sequence](oml/OML-RECOVERY-CHECKS.json) over mutual TLS with ext4 exhaustion and four abrupt stops. The confirmed edit survived. Retries sent no additional media blocks. Host caches remained powered. |
| Media sync | [Two WAV trials](oml/OML-MEDIA-SYNC-CHECKS.json) with download and upload interruptions. A 1 GiB recording with two short mutes took 8 MiB of upload, then zero file bytes on replay. Both full packages verified without Git. |
| Offline exchange | [Two reconnect orders](oml/OML-SYNC-CHECKS.json) using separate CLI processes on one host. Both edits retained in each run, a third revoked submission refused and its queued draft recovered locally |
| Save recovery | [Synthetic drill](oml/OML-EDIT-CHECKS.json) restored three revisions, including a competing caption edit, and two receipts. A later save was outside the snapshot. Local restore and verification took 9.652 ms once |
| Drive benchmark | [20 seek positions](oml/OML-DRIVE-CHECKS.json) with median times of 73.4 ms local, 230.4 ms cold and 76.5 ms fully cached. The 72-frame MLT edit matched the local picture and audio after reopening the offline cache |
| Search evaluation | [Four queries on eight synthetic clips](oml/OML-MEDIA.md) with 20 repetitions per query. Mean precision at five was 1.00 after the text ranking fix. See [raw counts and latencies](oml/OML-SEARCH-CHECKS.json) |
| Browser | Chromium at 390, 800 and 1,280 pixels tested branded gallery search, live permission changes, two browser profiles, file transfer, mention navigation, paired video playback, seek, thread persistence, account switching, approval and sign-out with high contrast, doubled text and dark mode |
| Standalone OML | Python conformance 106/106. Node and C++ 85/85 each. Rust 3/3. Four readers agreed across 95 exchange fixtures and 40 rewrite routes |
| Additional OML checks | 51 Python tests including five SDK tests, 4 rehearsals, 10 legacy, 9 RO-Crate, 7 BagIt, 7 MHL and 18 annex tests passed. DataLad 1.8.0 integration reported corrupt import and overwrite blocked |
| Packaging | The Python wheel omits OML and the workspace. The source distribution includes the required Rust dependency. The app links that library. All publication rights remain subject to review |

The [Rust review server](RUST-PORT.md#review-a-clip-in-a-browser) ran the Chromium workflow at all three widths and accepted a session and attachment retry from the Python reference. The reverse exchange passed too. The reference server uses FastAPI. Its HTTPX test client emitted a deprecation warning. The cases completed successfully. This is a local tool for trusted operators. It has no hardened Internet ingress. Do not present it as a production sharing service.

## Reproduce the main checks

Use Python 3.11 or newer on Linux, a stable Rust toolchain with Clippy, Node, FFmpeg, FFprobe, ExifTool, rclone and an isolated virtual environment. The drive benchmark uses MLT (melt). The optional browser script also requires Playwright and Chromium. Set `KEHPT_BIN` when using a custom Cargo target directory.

```sh
cargo build --locked -p kehpt -p kehpt-desktop
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --manifest-path standards/open-media-list/rust/Cargo.toml
python3 -B -S -m unittest discover -s standards/open-media-list/tests -v
python3 -B -S standards/open-media-list/bagit/test_bridge.py -v
python3 -B -S standards/open-media-list/rocrate/test_bridge.py -v
python3 -B -S integrations/oml/test_gather.py -v
python3 -B -S integrations/oml/test_album.py -v
python3 -B -S integrations/oml/test_native.py -v
python3 -m pip install -r services/studio/identity-requirements.txt
python3 -m unittest discover -s services/studio -v
python3 services/studio/demo.py --check
python3 services/studio/evaluate.py --synthetic --runs 20
python3 services/studio/benchmark_drive.py --runs 20
python3 services/studio/rehearse_edits.py CaptionTrial
python3 services/studio/rehearse_sync.py OfflineTrial
python3 -m pip install playwright
python3 services/studio/test_browser.py
```

For independent reader testing see the [exchange harness](../standards/open-media-list/exchange/README.md). The [pilot protocol](../standards/open-media-list/governance/PILOT.md) still needs an outside reader/exporter, three authorized teams, a real 50–100 GB project and at least two operating systems including one outside Linux. The candidate then needs a minimum 30-day review and approval by both maintainers on the same digest. The current implementation does not satisfy these external conditions.

## Next decision

Test the native handover in the three real workflows before taking on hosted storage commitments. A required file silently omitted from any accepted job blocks promotion. Compare active preparation time, bytes transferred, interventions and verified editor reopen results against existing practice. Keep writable mounts disabled until acknowledged saves survive disconnect, stale-writer, power-loss and full-disk trials.
