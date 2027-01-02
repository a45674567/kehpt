# Kehpt roadmap

**RC 13 · Start with R13-01**

Measure how long a photographer waits between moving Exposure and seeing the photo change. A preview worker already exists on main. The missing measurement is the time to a displayed frame. [Start the trace](#first-implementation-steps) or [pick an independent task](#rc-13-task-queue).

[Task queue](#rc-13-task-queue) · [Release plan](#proposed-release-sequence) · [Later tasks](#tasks-after-rc-13) · [Handoff](#record-a-result) · [Performance targets](#performance-targets) · [10,000-photo test](#the-10000-photo-workflow) · [Desktop workspace](#desktop-workspace) · [Enhance](#denoise-raw-details-and-super-resolution) · [Migration](#external-drives-and-migration) · [AURA](#aura-assisted-retouching) · [MCP](#model-context-protocol) · [Open features](#remaining-milestones) · [Stable release](#before-a-stable-release) · [Published builds](https://github.com/a45674567/kehpt/releases)

## Current priority

**How to use this plan.** Follow a specific task ID when one is assigned. Otherwise take the first unfinished task whose inputs are available. Check the current code, [unreleased changes](CHANGELOG.md#unreleased) and prior test results before implementing it. If the behaviour exists, reproduce the missing check first. Work on one testable change at a time. If a required device, fixture or permission is missing, record exactly which check is blocked and continue with an independent row.

**Reading order.** A release candidate (RC) sets delivery order. A phase groups related engineering work. The queue identifies the next change. Follow its links for the full acceptance criteria. For example, RC 13 uses phase 8 and early phase 12 tests. Phase 13 is a metadata experiment in RC 15. [Feature counts](#feature-coverage) and [release history](#completed) describe earlier work. A checked implementation box alone cannot establish a performance result.

**Project safety.** Keep existing projects readable and processing local by default. Preserve originals, third-party sidecars, manual picks and earlier versions. Keep verified copy as the Lightroom default. Referencing must be an explicit choice. Stop the affected write path on an integrity failure, preserve recovery data and add a regression test before retrying.

### RC 13 task queue

Read each row as a proposed assignment. A dash means the task can start independently. Use the ID in test reports and handoffs.

| ID | Requires | Change and starting point | Evidence needed to close |
| --- | --- | --- | --- |
| R13-01 | — | Finish [input-to-display tracing](#first-implementation-steps) for one exposure step, a one-second sweep and a version switch. | Correlate input, image revision and displayed frame on RC 12 and the candidate. Record unmatched and superseded requests. Keep command and presentation timings separate. |
| R13-02 | R13-01 | Use the trace to fix the largest delay in [Fit preview rendering](#phase-8-persistent-engine-and-profiling). Change one stage and rerun the same workload. | On warm 64 MP RAW, p95 ≤100 ms to first change and ≥30 distinct photo updates per second during drag. No repeat RAW decodes or process launches with a resident base. |
| R13-03 | — | Exercise [worker recovery](docs/release-checklist.md#persistent-preview-checks). Force an old reply after changing versions, replace a source, then interrupt the worker. | No stale preview or histogram. Preserve unsaved settings and demonstrate matching final results through the fallback. |
| R13-04 | — | Add the [referenced project format](#storage-implementation-and-acceptance-tests). Separate source reads from project writes. Test old projects, an offline entry, duplicate names and paths escaping a root. | Old projects reopen unchanged. Reject escaped paths. Demonstrate zero writes to referenced sources and zero full-original copies. |
| R13-05 | R13-04 | Wire the [Lightroom storage choice](#from-a-lightroom-catalog-to-a-referenced-project) into preflight, migration and resume. Compare both modes on the same closed catalog across a read-only HDD and an SSD. | Match supported settings, versions and presets. Report every missing or unsupported item. Interrupt and resume without duplicates. Verify source hashes before and after. Repeat the R13-06 reopen check on referenced storage. |
| R13-06 | — | Profile [10,000 saved edits](docs/release-checklist.md#reopen-a-large-edited-folder) in release mode. Check a unique lookup and virtual copies on each reopen. | Report all five warm times against 2 s. Preserve 10,000 photos and 1,000 extra versions. Report thumbnail and display timing separately. |
| R13-07 | — | Implement [resizable sidebars and compact sliders](#rc-13-resizable-sidebars-and-compact-sliders). Inspect existing geometry first. | Test all four scales, 20 resize cycles, keyboard and pointer endpoints. Restore widths within 2 points with no unintended edits. |
| R13-08 | — | Run [installed icon checks](#installed-app-icons) against each actual package. Diagnose package contents separately from shell icon caching. | Record build ID, scale and clean-install and upgrade screenshots per platform. A package inspection alone leaves the visual check open. |

### First implementation steps

**R13-01 · Reproduce before changing the renderer.** Use the [RC 12 tag](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.12) and record the candidate SHA. Use separate release build directories with matching settings. Run these checks on the candidate from the repository root. The worker tests are specific to the newer implementation.

```sh
cargo build --locked --release -p kehpt -p kehpt-desktop
cargo test --locked --release -p kehpt --test portable -- preview_worker::
cargo test --locked --release -p kehpt-desktop -- pictures::worker
cargo test --locked --release -p kehpt --test portable -- preview_worker::compare_cached_exposure_paths --ignored --exact --nocapture
```

1. **Establish correctness.** Confirm the filters ran tests. The [synthetic TIFF comparison](crates/desktop/kehpt/tests/portable/preview_worker.rs) checks 100 responses against the CLI. Keep this result separate from the native RAW display test. Compare RC 12 and the candidate using the same external display measurement.
2. **Correlate events.** Launch the candidate with `KEHPT_PREVIEW_TRACE=1`. Select Linear colour and Fit. Follow [input](kehpt-native/src/darkroom/adjustments.rs), [queue and texture submission](kehpt-native/src/darkroom/pictures.rs), [desktop transport](kehpt-native/src/darkroom/pictures/worker.rs) and [engine reuse](crates/desktop/kehpt/src/project/worker.rs). Join monotonic events by request ID, version and edit revision. Record durations and counters without paths or image data.
3. **Measure what changed.** Existing tracing ends at texture submission. Correlate a presentation timestamp or synchronised capture with the first changed image pixels. Exclude slider movement, cursor redraws and duplicates. Without a displayed frame measurement, record the trace as partial and leave display latency untested.
4. **Run separate workloads.** Use ≥100 individual input events for p95 and [240 inputs over one second](#interactive-milestones) for frame rate. Run the 100-update resident image check separately. Repeat with `KEHPT_DISABLE_PREVIEW_WORKER=1` to isolate the worker’s contribution. Clear both flags afterwards. Follow the [benchmark protocol](#benchmark-protocol) for hardware, repeats and cache state.
5. **Choose the next change.** If queue time dominates, test superseded requests. For repeat decoding, inspect [linear reuse](crates/desktop/kehpt/src/project/linear.rs) and cache invalidation. If the renderer finishes promptly, measure histogram, upload and presentation before replacing the renderer. Replay the failing case and the version switch after each change.

### Record a result

Use this handoff for any task. Report each platform and workload separately. Link the evidence in the change description or test report. Keep private media, paths and machine credentials out of Git.

```text
Task ID and behaviour under test =
Baseline tag or SHA / candidate SHA / build flags =
OS / CPU / GPU / RAM / display / drive / cache state =
Fixture / steps or command / run count / event count =
Metric and unit / target / baseline / candidate / worst stall =
Correctness checks / unexpected changes / recovery result =
Verdict per check = pass | fail | untested | blocked
Evidence link / remaining blocker / next task ID and action =
```

Use **pass** only for a measured or directly verified check. **Fail** means the observed result missed the requirement. **Untested** means there is no result. **Blocked** names a missing prerequisite and how to obtain it. Keep a task open while any required check lacks a pass. Apply the separate [stable release decision](#decision-for-stable) to promotion.

### Proposed release sequence

These are proposed goals. Each release needs a measured result on named hardware. Use the [benchmark protocol](#benchmark-protocol) before marking a target met. Timings are 95th-percentile limits for interactions unless stated otherwise.

| Release | What changes for the photographer | Main acceptance checks |
| --- | --- | --- |
| **RC 13 · Next** | [8 · Live previews](#phase-8-persistent-engine-and-profiling) and early regression tests from phase 12. [Reference existing Lightroom originals](#from-a-lightroom-catalog-to-a-referenced-project) across drives. Refine [sidebars and sliders](#rc-13-resizable-sidebars-and-compact-sliders) and verify [installed icons](#installed-app-icons). | Warm 64 MP edit within **100 ms**, **30 fps** during drag, zero repeat RAW decodes. Reopen 10,000 indexed photos within **2 s**. Zero original copies or writes to referenced sources. |
| **RC 14** | [9 · GPU editing](#phase-9-interactive-gpu-editing), [HSL and selective colour](#rc-14-hsl-and-selective-colour), [floating scopes](#rc-14-floating-scopes), smart previews, colour checks, [Develop Enhance and 2× trials](#rc-14-develop-preview-and-rgb-models) and phase 4–7 checks. Test phase 14 resizing where profiling warrants it. | First change within **50 ms**, **60 fps** during drag, settled fit preview within **150 ms**. Check CPU fallback, mask edges and reference colours. |
| **RC 15** | [10 · Predictive loading](#phase-10-predictive-loading-and-memory), [pinch-to-zoom](#pinch-to-zoom), [second display](#rc-15-second-display), disconnected editing, drive recovery, phase 1 import and [camera noise profiles and RAW trials](#rc-15-camera-profiles-and-raw-denoising). Trial phase 13 metadata reads. | Pinch at **60 fps**. Cached switch within **50 ms**. Uncached fit within **250 ms on SSD** or **1 s on HDD**. Restore browsing within **5 s** of remount. Preserve every offline edit. |
| **RC 16** | [11 · Assisted culling and search](#phase-11-ai-and-catalogue-search), phases 2–3, [Capture One migration](#other-migration-sources), [Raw Details and large images](#rc-16-raw-details-and-large-images), [AURA lighting trial](#aura-assisted-retouching) and [read-only MCP](#model-context-protocol). | Reduce active review time by **30%** with **≥99% keeper recall**. Warm vector search within **100 ms** for one million photos. Account for every variant. |
| **RC 17** | [12 · Editing under load](#phase-12-scheduling-and-regression-tests), interrupted transfers, external editors, proof return, [batch enhancement](#rc-17-batch-enhancement-and-recovery), lighting batches and [approved MCP actions](#model-context-protocol). Run the [10,000-photo test](#the-10000-photo-workflow) in both storage modes. | **30 fps** during export, first update within **100 ms**, ≥50% of isolated export throughput. All **500 proofs** resolve to the right versions. |
| **RC 18** | [Pixelmator Pro, Photomator and Apple Photos](#other-migration-sources). Test the [MCP client and remote server](#model-context-protocol). Rehearse cross-platform install, [optional model recovery](#enhancement-acceptance-checks), upgrade and rollback. | Reconcile **100%** of input records, including unsupported and offline items. Zero rewritten source documents. Repeat the RC 17 test on the release build. |
| **0.5.0 stable** | [Qualify the core workflow](#before-a-stable-release) across macOS, Windows and Linux. | All required checks pass on the exact build. Zero lost edits, silent omissions, incorrect links or unverified final copies. Publish remaining limitations. |
| **0.6.x and later** | [13–16 · Rust experiments](#rust-dependency-roadmap) and [remaining feature work](#remaining-milestones), including the [burst trial](#enhancement-acceptance-checks). | Adopt each optimisation only after its end-to-end threshold and correctness checks pass. Keep unverified or licence-dependent integrations optional. |

### Tasks after RC 13

Use these IDs to scope a change. The linked sections define the complete tests. Inputs describe what the test needs. Independent prototypes can proceed once their inputs are stable. Run [regression tests](#phase-12-scheduling-and-regression-tests) from RC 13 onward.

| ID | Input | Deliverable and verification |
| --- | --- | --- |
| R14-01 | R13-01 traces and a stable request format | [GPU editing](#phase-9-interactive-gpu-editing). Keep the working image resident. Replay the CPU trace and compare final pixels after GPU loss. Require 50 ms first change, 60 fps and 150 ms settled on the reference setup. |
| R14-02 | R13-07 controls and known colour patches | [HSL](#rc-14-hsl-and-selective-colour) and [floating scopes](#rc-14-floating-scopes). Test a colour pick through preview, mask, sync, undo, reopen and export. Require identical bins across placements and scope updates within 100 ms. |
| R14-03 | R13-04 storage map | [Smart previews](#storage-implementation-and-acceptance-tests). Pin selected frames, simulate a full cache, evict a proxy and reopen. Keep all edits. Measure 50 ms warm proxy response separately from full-resolution output. |
| R14-04 | Reference images and optional models | Run [phase 4–7 trials](#seven-phase-photography-roadmap) and [EDIT-02, RET-01 and RET-02](#photography-and-delivery-gaps) independently. Compare crops, masks, tile edges and alignment to references. Investigate [SIMD resizing](#phase-14-simd-image-processing-and-memory) only if traces warrant it. |
| R14-05 | Existing renderer and portable masks | Build the [AURA adapter and replay tests](#direct-aura-integration). Run generated action sequences without a model. Record unsupported operations. |
| R14-06 | R13-03 and R13-07 | Prototype [Develop Enhance](#rc-14-develop-preview-and-rgb-models) with a matched 1:1 comparison. Check a 512 × 512 preview, zero-strength bypass, cancellation and undo. |
| R14-07 | R14-04 RGB baseline and cleared checkpoints | Compare [NAFNet and Restormer](#rc-14-develop-preview-and-rgb-models) with SwinIR. Measure noise and texture on held-out images at matched noise suppression. |
| R14-08 | R14-04 enlargement baseline | Compare [photographic 2×](#rc-14-develop-preview-and-rgb-models) against Lanczos3 and Real-ESRGAN. Check text, print detail, dimensions and tile boundaries. |
| R15-01 | Stable preview request and cancellation | [Predictive loading](#phase-10-predictive-loading-and-memory), [pinch](#pinch-to-zoom) and [second display](#rc-15-second-display). Reverse navigation, zoom at a fixed point and unplug the display while editing. Check image identity, focus and saved layout. |
| R15-02 | R13-05 and R14-03 | [Offline editing](#storage-implementation-and-acceptance-tests). Unmount, edit, restart and reconnect at a new path. Try a different volume at the original path first. Reject a false match and restore browsing within 5 s on the known drive. |
| R15-03 | Card fixture and two writable destinations | [Progressive import](#seven-phase-photography-roadmap). Interrupt verification and compare both manifests. Measure first usable frame and test the [metadata reader](#phase-13-native-metadata-and-media-inspection) independently against the current parser. |
| R15-04 | Verified Bayer samples, dark frames and flat fields | Build [camera noise profiles](#rc-15-camera-profiles-and-raw-denoising). Quantify error by channel and ISO. Reject unmatched camera modes. |
| R15-05 | R15-04 and a verified sensor adapter | Trial [PMRID before demosaicing](#rc-15-camera-profiles-and-raw-denoising). Check mosaic alignment, unseen cameras, highlights and unsupported inputs. |
| R16-01 | Labelled picks, held-out queries and fixed filters | [Cull and search](#phase-11-ai-and-catalogue-search). Compare review time at equal keep count. Measure 100,000-image combined search including encoding separately from one-million-vector retrieval. Check duplicate grouping, face consent and [repair placement](#photography-and-delivery-gaps). |
| R16-02 | Capture One Session and Catalog fixtures | [Capture One migration](#other-migration-sources). Reconcile every original, variant, missing entry and unsupported setting. Verify the source tree is unchanged. |
| R16-03 | R14-05 and cleared evaluation photos | Compare the native lighting planner and [direct AURA](#direct-aura-integration) separately. A successful replay tests the adapter only. Record live inference availability, timing and quality per provider. |
| R16-04 | Approved read-only project | [Local MCP server](#model-context-protocol). Exercise schema discovery, paging, search, scoped previews and denied writes. Reconcile all IDs on a 10,000-photo fixture. |
| R16-05 | R15-04 and reference demosaics | Evaluate [Raw Details](#rc-16-raw-details-and-large-images) alone and with R15-05. Compare false colour and resolved detail at native resolution. |
| R16-06 | R14-08 and CPU reference outputs | Test [streaming 2× and hardware providers](#rc-16-raw-details-and-large-images) separately. Verify 61 and 100 MP inputs, low-memory refusal and GPU loss. |
| R17-01 | Both storage modes and reference hardware | Run [editing under load](#phase-12-scheduling-and-regression-tests) and the [full shoot](#the-10000-photo-workflow). Interrupt exports, move the folder and match all 500 returns. Include [external editor and proof checks](#photography-and-delivery-gaps). |
| R17-02 | R16-03 per provider | Test [batch suggestions](#aura-assisted-retouching) on a selected set. Resume only unfinished proposals and reopen accepted versions without the provider. |
| R17-03 | Matching equipment and providers | Run [media and archive trials](#media-storage-and-integration-gaps) separately for remote libraries, stabilisation, film and recovery. Record unavailable devices, formats and providers by name. |
| R17-04 | R16-04 | Test [approved MCP writes](#model-context-protocol). Retry after a disconnect and after a conflicting local edit. Reject stale approval and duplicate output. |
| R17-05 | R14-06, R16-06 and supported operations | [Batch Enhance](#rc-17-batch-enhancement-and-recovery) on copied and referenced projects. Interrupt 100 items, change a source and resume. Reconcile outputs and reopen without weights. |
| R18-01 | Supported Apple source libraries | [Apple migration](#other-migration-sources). Exercise denied access, offline items and rendered companions. Reconcile all records without rewriting source documents. |
| R18-02 | R16-04 and approved external peers | [MCP client and authenticated server](#model-context-protocol). Exercise both roles, revoke access mid-job and verify local edits survive. Repeat approved writes using R17-04. |
| R18-03 | Exact installers and upgrade fixtures | Repeat R17-01, [Enhance qualification](#enhancement-acceptance-checks) for enabled modes and [distribution checks](#distribution-and-recovery) on clean systems. Verify rollback, offline launch, signatures and installed icons. Apply the [stable decision](#decision-for-stable). |

Keep [later dependency trials](#rust-dependency-roadmap) separate from these delivery checks. A successful prototype does not establish that a new backend is ready to replace an existing one.

## Feature coverage

**35 of 46 tracked capabilities** have shipped or reached a release candidate. Ten are partially implemented. Support for R3D and BRAW video depends on the terms of the vendors’ software licences.

```text
Shipped             9  █████████
Release candidate  26  ██████████████████████████
Partial            10  ██████████
At risk             1  █
```

| RC 12 comparison | Shipped | Candidate | Partial | At risk | Total |
| --- | ---: | ---: | ---: | ---: | ---: |
| [Aftershoot](docs/feature-coverage.md#3a-aftershoot-parity) | 8 | 7 | 9 | 0 | 24 |
| [Diem](docs/feature-coverage.md#3b-diem-parity) | 1 | 19 | 1 | 1 | 22 |

Each block represents one row in the [feature map](docs/feature-coverage.md#3-parity-map). See the [field checks](#field-checks-after-rc-12) and [remaining milestones](#remaining-milestones) for next steps. A candidate feature still needs field testing. The count gives each feature equal weight, regardless of the work left.

## Performance targets

**Read times as upper limits and frame rates as minimums.** P95 means 95% of interactions must complete within the stated time. The production column sets the intended 0.5.0 experience on reference hardware. Stretch goals require separate measurements, including an appropriate display. They are not release claims.

### Interactive milestones

Start with the native RC 12 release build. An earlier RC 10 **browser** check on a shared CPU took a median 414 ms to show a single exposure change across six trials. In four one-second sweeps the first change arrived after release, at a median 2,012 ms from initial movement. The source was an upscaled 10,000 × 6,400 JPEG. Repeat that workload for continuity and measure a native 64 MP RAW separately. Those small browser samples cannot establish native performance or p95.

| Action | First milestone | Production goal | Stretch |
| --- | ---: | ---: | ---: |
| First visible exposure change, warm image | 100 ms | 50 ms | 16 ms |
| First visible HSL change, warm image | 100 ms | 50 ms | 16 ms |
| Continuous drag, distinct photo updates | 30 fps | 60 fps | 120 fps |
| Release to settled fit preview | 300 ms | 150 ms | 100 ms |
| Cached photo switch | 100 ms | 50 ms | 16 ms |
| Uncached first usable fit preview | 500 ms | 250 ms | 100 ms |
| Pinch to first visible zoom change | 100 ms | 50 ms | 16 ms |
| Continuous pinch on a cached preview | 30 fps | 60 fps | 120 fps |
| Floating scope movement | 30 fps | 60 fps | 120 fps |
| Visible edit to matching scopes | 150 ms | 100 ms | 50 ms |
| Cached selection to second-screen photo | 150 ms | 100 ms | 50 ms |
| Cached 1:1 detail | 150 ms | 100 ms | 50 ms |
| Preset to first visible change | 150 ms | 50 ms | 16 ms |
| Import to first reviewable photo | 5 s | 2 s | 1 s |
| Exposure drag during export | 24 fps | 30 fps | 60 fps |

Time single moves and continuous sweeps separately. Replay a one-second exposure sweep with 240 distinct input values for frame-rate testing. For the historical comparison, replay the original 24 motions separately. In both runs, hold the button for another 200 ms, then release. Count distinct photo updates during movement, record the worst gap and time the last requested setting to a settled preview. Exclude cursor movement, control redraws and duplicate frames. Measure full-resolution completion separately. Reject any sweep that shows no change until release, even if the average frame rate passes.

Use the [benchmark protocol](#benchmark-protocol) for every phase. Report p95 for interactive latency and frame intervals, and medians for whole jobs. Compare identical release builds apart from the change under test. Declare the hardware, display refresh rate, cache state, input set, quality tolerances and storage before a run. Use a display at least as fast as the frame-rate target. Use local SSD for the reference run and report removable media, low-memory and CPU-only results separately. For relative goals, freeze the baseline build and report both absolute times and the percentage change.

### Additional targets

| Operation | Proposed target | What to count |
| --- | ---: | --- |
| Cold launch | ≤1 s | New process to usable window, excluding project restore. |
| Open an indexed local catalogue | ≤1 s | First screen of usable thumbnails from 100,000 photos. Time project verification separately. |
| Apply a rating | ≤5 ms | Key to in-memory state. Allow 50 ms for visible feedback. Measure durable persistence separately. |
| Search one million items | ≤100 ms | Warm query vector to the first 20 ranked results. Report text encoding time separately. |
| [Enhance preview](#rc-14-develop-preview-and-rgb-models) | ≤1 s p95 | From crop selection to a displayed 512 × 512 result per warm model. Report cold load and full export separately. |
| Editing under load | ≥30 fps | At least 50% of isolated export throughput, with p95 photo response ≤100 ms. |

For 30, 60 and 120 fps, check frame intervals against 33.4, 16.7 and 8.4 ms respectively and count dropped frames. Record rating persistence, final-quality render time, uncached navigation and text-to-vector time separately. A placeholder never counts as a sharp photo.

**Where to look for 50×.** Start with repeated slider edits, small brush strokes and warm catalogue queries. Divide baseline p95 by candidate p95 for the same operation, hardware, data and cache state. A drop from 800 ms to 16 ms would be 50× for that operation. That example is hypothetical. Report preview and full-resolution results separately, including any change in image quality or search recall.

### The 10,000-photo workflow

Run a quick file-count check with 10,000 small synthetic JPEGs in CI. Measure the first and repeat scans, last-filename lookup and peak memory. Reserve the full workflow for each major release on reference hardware. Extend the [ten-camera tests](docs/release-checklist.md#local-checks-ahead-of-rc-5) to backed-up shoots on clean installations. Start one run by copying a card to two destinations. Start another by referencing originals from Lightroom. Run the remaining stages on each. Use a fixed mix of camera RAWs, bursts, sidecars and RAW + JPEG pairs. Count photo groups and physical files separately. Record total bytes, source speed and the two destination speeds. Keep private originals and labels out of release artefacts.

| Stage | Test | Proposed pass condition |
| --- | --- | --- |
| Reference existing originals | Migrate the same Lightroom catalog with originals on HDD and SSD. Disconnect one drive, save offline edits, then reconnect under a new mount path. | Copy zero originals. Verify every restored link and edit version before export. Report cache space and project space separately. |
| Ingest and recover | Copy to two drives, begin reviewing during verification, disconnect one drive and resume. | First reviewable frame within 2 s on reference storage. Both manifests reconcile with the source and no existing file is overwritten. |
| Browse and select | Navigate all 10,000 photos, reverse direction, inspect focus and record 500 scripted picks. | Cached switches within 50 ms. All 500 decisions survive reopening and moving the folder. |
| Assess culling | Compare assisted and manual sessions on matched, independently rated shoots. Alternate the order between reviewers. | Meet phase 11 recall and time targets. Record false rejects, manual corrections and minutes of active review separately. |
| Edit and sync | Apply shared settings to 500 picks, adjust 75 individually and undo a sync. | The active preview meets phase 9 latency. Compare all resulting edit versions with the expected set after undo and reopen. |
| Enhance a subset | Run [R17-05](#rc-17-batch-enhancement-and-recovery) on 100 picks. Keep the original 500 delivery version IDs fixed for comparison. | Reconcile every item and stack. No extra proof entries or changes to the source picks. Time this optional run separately. |
| Deliver and return | Export 500 JPEGs, build 500 proofs, interrupt and resume, then return a known favourites list after a move. | Every output decodes, matches its intended version and appears once. Every favourite resolves to the correct version. |

Repeat the concurrent editing test for ten minutes with an import, a library scan and a separate 1,000-JPEG batch. Add an eight-hour endurance run with repeated edits, undo, photo changes and cache eviction. After warm-up, target no more than 10% growth in steady-state resident memory between the first and last hour on a fixed loop. Track peak memory separately and require zero crashes and lost edits.

Publish a release dashboard with the baseline and candidate side by side. Show elapsed time from card to delivery, active photographer minutes per 1,000 photos, blocked time, unattended processing, output throughput and peak memory. Do not add overlapping stages to estimate elapsed time. Label synthetic runs, camera-file tests and human review sessions separately. Mark missing evidence as untested.

### Benchmark protocol

1. **Pin the comparison.** Record both commit IDs, release settings, fixture and model versions, OS, CPU, GPU, driver, RAM, storage, display resolution and refresh rate. Include a low-memory laptop, an Apple silicon Mac, a Windows workstation and a Linux machine. Include a CPU-only run.
2. **Separate cold and warm work.** Repeat identical navigation and edit sequences with empty application caches and again after warm-up. Record OS file caching separately. Alternate build order, use at least five runs per configuration and collect at least 100 events for interactive percentiles. Report individual startup times when samples are sparse.
3. **Start with reproducible fixtures.** Use the [grid and resize tests](CONTRIBUTING.md#local-checks), [4,000-frame culling check](docs/release-checklist.md#repeatable-large-shoot-check) and [catalogue tests](#reproduce-the-search-check). Add 10,000- and 100,000-photo navigation runs. Use public or synthetic data first. Keep any later permissioned shoots and labels out of the repository.
4. **Publish comparable results.** For each operation, report median, p95, worst stall, throughput, cache hits, peak RAM and VRAM, quality checks and the hardware used. Add p99 for runs with at least 1,000 events. Record CPU and GPU utilisation, temperature and energy where sensors permit. Distinguish time to prepared draw commands from time to a displayed frame. Include first preview and final refinement. Investigate any lost edit, stale frame or verification failure before enabling a faster path.

## Desktop workspace

**Planned for RC 13–15.** Keep the photograph central when the window changes size. Give the photographer a choice of docked tools, floating scopes or a dedicated second screen. Use DaVinci Resolve as a reference for readable scopes and Lightroom Classic for the second-window workflow. Keep the existing Kehpt controls, shortcuts and image processing.

### RC 13 Resizable sidebars and compact sliders

- [ ] In [panels.rs](kehpt-native/src/darkroom/panels.rs), separate the photographer’s preferred widths and open panels from the layout that currently fits. Replace the fixed 980-point visibility switch with a calculation using available width, rail, measured control minimums and a reserved canvas. Allow smooth divider drags. Reflow labels and values, then temporarily collapse the lower-priority panel into a drawer. Restore the prior layout when space returns. Keep a manually closed panel closed.
- [ ] Save per-module widths and visibility alongside [display preferences](kehpt-native/src/darkroom/preview.rs), outside photo recipes. Clamp on screen or scale changes. Add keyboard resizing, double-click divider reset and **Window → Reset Workspace**.
- [ ] In [adjustments.rs](kehpt-native/src/darkroom/adjustments.rs), replace the 15–17 point outlined thumb with a compact **9-point filled thumb**, a **1.5-point track** and a subtle neutral mark for two-sided controls. Allow an 11-point hover or drag state. Keep at least **24 points of interactive height**, independent of the painted size. Align numeric values, preserve focus contrast, keyboard steps, exact entry and double-click reset. Share the geometry with colour and mask sliders. Match the painted position to the actual input range at both ends.

**Check.** Resize from 640 × 480 through 4K at 100%, 125%, 150% and 200% scaling. Use logical points for layout. Cross the compact threshold in both directions 20 times. Require no clipped values, panel flicker, overlapping controls or lost visibility preferences. Restore widths within 2 points when space permits. Merely focusing a control or changing layout must never dirty an edit.

### RC 14 HSL and selective colour

Develop already offers Hue, Saturation and Luminance for eight colours. Keep that [single-colour view](kehpt-native/src/darkroom/colour.rs) and its existing −100 to +100 settings. Make it possible to darken a blue sky by dragging on it, then narrow the adjustment to leave a blue jacket untouched.

- [ ] **HSL mixer.** Add Hue, Saturation, Luminance and All views. Show labelled rows from red through magenta with compact gradient sliders, numeric entry, fine adjustment and resets for each value, band and panel. Switching views must leave settings and history unchanged.
- [ ] **Adjust on the photo.** Pick a channel and drag vertically on the image. Sample the pixels entering the mixer, lock the sample for the gesture and highlight the affected sliders. Share the [renderer’s two neighbouring hue weights](crates/lib/kehpt-render/src/colour.rs) across picker, CPU and GPU. Ignore neutral samples. Escape cancels and one drag creates one undo step.
- [ ] **Point Colour.** Sample a colour, preview the affected pixels and refine hue, saturation and luminance limits with soft edges. Allow additional samples and exclusions. Intersect with a [local mask](docs/LIGHTROOM.md#select-a-colour-range) to separate objects of the same colour. Show the selection in [floating scopes](#rc-14-floating-scopes) and exclude the highlight overlay from measurements and exports.
- [ ] **Selective curves.** Follow the mixer with Hue vs Hue, Hue vs Saturation, Hue vs Luminance, Luminance vs Saturation and Saturation vs Saturation. Place points with the picker, join hue endpoints smoothly and keep these curves independent of RGB tone curves.
- [ ] **Compatibility.** Preserve existing mixer values and bypass state through preset import, [selective sync](docs/LIGHTROOM.md#sync-develop-settings), sidecars and reopen. Version new samples and curves separately. Report unmapped Lightroom settings. Resetting HSL must leave vibrance, grading and the monochrome mixer intact.

**Check.** On a warm 64 MP RAW, target ≤50 ms p95 to the first visible colour change, 60 distinct preview frames per second during a continuous sweep, ≤150 ms p95 to settle after release and ≤100 ms p95 from visible change to matching scopes. Test a hue ramp across 0°/360°, neutral greys, skin and two matching blue objects. Require unchanged greys and zero changed pixels outside the feathered mask for an isolated HSL edit. Compare settled CPU and GPU previews with a size- and colour-matched lossless export under the [phase 9 checks](#phase-9-interactive-gpu-editing). Verify exact setting recovery after undo, redo and reopen.

### RC 14 Floating scopes

- [ ] Add **Dock**, **Float over photo** and **Hide** to the scope header. Drag by the title bar, resize from the edges, snap to canvas corners, adjust background opacity and return to the inspector in one action. Preserve a reachable header after resizing. Provide keyboard move, resize, dock and reset actions. Consuming an overlay gesture must prevent painting, cropping, panning or zooming beneath it.
- [ ] Offer one, two or four plots. Use a neutral charcoal plot surface, fine low-contrast grids, legible scales, thin density traces and aligned channel lanes. Give Histogram, Waveform, RGB Parade and Vectorscope independent selectors. Label the measurement source, range and colour encoding. Preserve a 1:1 vectorscope aspect ratio, separate trace intensity from panel opacity and label channels independently of colour.
- [ ] Split scope selection from drawing in [pictures.rs](kehpt-native/src/darkroom/pictures.rs). Reuse [scope measurements](kehpt-native/src/darkroom/scopes.rs) and [density bins](kehpt-native/src/darkroom/scopes/signal.rs) for every placement. Measure clean image pixels before drawing overlays. Match the photo, version, mask and revision to the displayed image. Indicate pending measurements instead of showing another photo’s readings. Keep scopes out of exports, proofs and thumbnails.

**Check.** Verify grey ramps, primary colours, clipping and selected masks in every layout. The same frame must produce identical bins docked, floating and on the second display. On a warm 64 MP image, target 60 fps while dragging the panel and ≤100 ms p95 from a displayed edit to matching scopes. Moving or resizing scopes must trigger zero RAW decodes. Compare exports with scopes shown and hidden for pixel equality.

### RC 15 Second display

Add **Window → Second Display** with a screen chooser, windowed and full-screen modes, **Move to Primary** and **Close Second Display**. Start on one screen by default. Let the second window run on the same monitor when a second device is unavailable.

| Second-screen mode | Behaviour |
| --- | --- |
| **Scopes** | Enlarge one scope or show a two- or four-plot layout. Follow the active image, edit and mask. |
| **Library** | Browse a virtualised grid of the filtered collection. Selecting a thumbnail updates the main viewer. Keep independent grid scrolling and thumbnail size. |
| **Photo** | Show a clean, distraction-free preview. Follow the active photo or pin a reference. Offer Fit, 1:1 and [pinch-to-zoom](#pinch-to-zoom). Hide private paths, notes and ratings by default. |
| **Compare** | Compare the current edit with Original, another version or a pinned frame. Support linked and independent zoom and pan. |

- [ ] Create a native secondary egui viewport from [Workspace](kehpt-native/src/workspace.rs) with a stable ID. Keep one project, edit queue, selection and undo history. Pass read-only frame data to both views and route actions through the main session with the target photo and version IDs. A pinned view must never redirect a rating or edit. Reuse decoded pixels, cancel obsolete requests and avoid duplicate histogram work.
- [ ] Remember mode, window bounds and display preference per user. Respect each monitor’s scale and colour profile. Test a monitor to the left of the primary, different refresh rates, docking, sleep, reconnect and disappearing screens. Restore reachable bounds on the primary if the OS rejects placement. Closing the extra window must leave the editor open.

**Check.** In a 10,000-photo grid, target ≤100 ms p95 between a cached selection and the correct second-screen image. Keep the main viewer at ≥60 fps during a warm exposure drag on reference hardware. Test 100 selection changes and 20 disconnect or reconnect cycles. Require zero misdirected edits, duplicate saves or stranded windows. Recover usable controls within 2 s of a display removal event.

### Installed app icons

**RC 13 and every installer release.** Reuse the [existing falcon artwork](kehpt-native/assets/app-icon/README.md). Verify both packaged resources and what users see after a clean install, upgrade, pinning and relaunch. Include secondary windows. Capture screenshots on physical desktops and record the OS, display scale and package version.

| Platform | Implementation and visible checks |
| --- | --- |
| macOS | Check the [bundle icon](packaging/macos/macos.sh), plist and Retina sizes. Apply the Dock inset once. Install from the DMG, eject it and check Finder, Dock and the application switcher. |
| Windows | Check the multi-size [EXE resource](kehpt-native/build.rs), [installer and Start shortcut](packaging/windows/windows.iss), taskbar grouping and pinned launch. Check Explorer and Alt+Tab at standard and high DPI. |
| Linux | Match the [window app ID](kehpt-native/src/main.rs), desktop filename, Icon key, WM class and [hicolor assets](packaging/linux/linux.sh). Validate the [AppImage](packaging/linux/appimage.sh) root PNG and `.DirIcon` after extraction. Test the DEB and both direct and desktop-integrated AppImage launch on GNOME and KDE, including Fedora. Record launcher integration separately from file-manager thumbnail support. |

**Release check.** Require the correct icon in every supported installed launcher and running app entry with no generic icon or duplicate taskbar group. Check on X11 and Wayland sessions, recording any XWayland fallback. Treat raw AppImage file thumbnails as desktop-dependent and document any required integration. Asset existence alone cannot pass the visual check.

## Seven-phase photography roadmap

All seven phases have working tools. The targets below are proposed checks for the next field trials. Use [the same measurement rules](#interactive-milestones) for each build. For setup and optional model requirements, see [Studio and Library](docs/studio.md).

| Phase | What you can do | Next field test | Performance and quality target |
| --- | --- | --- | --- |
| **1 · Import** | [Select frames](docs/studio.md#desktop-selection-in-rc-10) on a progressive contact sheet, watch background jobs and resume a verified copy. | Interrupt a [RAW + JPEG transfer](NATIVE.md#keep-raw-and-jpeg-together-during-import) on a slow card. Check both files after resuming. Test [Lightroom references](#external-drives-and-migration) separately on a read-only drive. | Show a reviewable frame within 2 s. After a resumed 10,000-file import, verify every planned file on both destinations with zero checksum mismatches. |
| **2 · Search** | [Combine a photo and text](docs/studio.md#search-by-example-and-description), check model availability and save queries against a compact FP16 index. | Measure first-query time, memory and relevance on large offline catalogues. | On 100,000 local assets with the model loaded, display the first 20 combined results within 500 ms including query encoding. Return zero results outside the active filter. |
| **3 · Review** | [Compare similar photos](docs/studio.md#review-similar-photos-and-faces), confirm faces and review keyword suggestions. Exact matches stay visible when you dismiss similar pairs. | Measure false matches on consented portraits and [missed keepers](docs/LIGHTROOM.md#check-saved-picks) on independently rated shoots. | Display a rating change within 50 ms during rapid navigation. Reopen after 1,000 decisions with zero lost or misapplied ratings. |
| **4 · RAW** | Sample a neutral point, inspect detail at 1:1 and [export 16-bit or floating-point TIFFs](docs/LIGHTROOM.md#save-a-working-tiff). | Check [sensor noise and demosaicing](#rc-15-camera-profiles-and-raw-denoising) separately. Compare [linear colour tests](docs/LIGHTROOM.md#linear-colour-checks-on-linux) with calibrated camera charts and measure full-resolution preview latency. | Show cached original detail at the pointer within 100 ms. On reference crops, place each test point within one output pixel of its expected position. |
| **5 · Enhancement** | Use [Studio](docs/studio.md#colour-and-detail) to denoise RGB with SwinIR or enlarge 2× with Real-ESRGAN. Blend in linear light. | Compare [Develop Enhance candidates](#denoise-raw-details-and-super-resolution) on crops and prints. Test sensor RAW separately from RGB, then time a batch. | With the model ready, display a processed 512 × 512 crop within 1 s per model. Match the full-image reference within the declared tile tolerance at every join. |
| **6 · Merging** | [Inspect alignment](docs/studio.md#inspect-alignment-before-export) before exposure fusion, HDR or focus stacking. Compensate for small changes in framing as focus shifts. | Check for ghosting, parallax and focus breathing on handheld brackets and real lenses. | Show a 1,600 px aligned preview of five bracketed frames within 3 s. Keep median alignment error at or below one preview pixel on static control points. |
| **7 · Panorama and GPU** | Stitch horizontal or vertical sweeps and apply white balance on the CPU or GPU. | Compare physical Metal, Vulkan and DirectX devices with CPU output. Check wide-angle seams and fallback when a GPU is unavailable. | Preview a six-frame sweep from 1,600 px proxies within 5 s. Keep median seam alignment error within two preview pixels on static scenes. Finish the same project on CPU after GPU loss. |

[RC 6 introduced the first tools](https://github.com/a45674567/kehpt/blob/desktop-v0.5.0-rc.6/docs/studio.md). [RC 7 expanded them](https://github.com/a45674567/kehpt/blob/desktop-v0.5.0-rc.7/docs/studio.md). See [workflow references and licence boundaries](LICENSES-THIRD-PARTY.md#photography-workflow-references).

## Denoise, Raw Details and Super Resolution

**Goal for Develop.** A photographer can compare a noisy face at 1:1, reduce noise, inspect hair and skin and make a larger print from the same version. Start with one photo. Apply the reviewed settings to a selection only after showing which files qualify. Preserve the source and all earlier edits.

**Available in RC 12.** [Studio](docs/studio.md#colour-and-detail) runs [SwinIR colour denoising and Real-ESRGAN](crates/desktop/kehpt/src/models.rs) locally on rendered SDR RGB. A RAW file can supply the image, but the model sees RGB after demosaicing. The [tiled renderer](crates/desktop/kehpt/src/enhance.rs) reduces the default 4× model output to 2× per axis. It retains full input and result buffers. Its 192 MP output limit allows up to 48 MP input at 2×. The existing [Develop noise controls](docs/LIGHTROOM.md#reduce-noise) work without a model. Keep their saved meaning unchanged.

### RC 14 Develop preview and RGB models

**R14-06 · One Enhance panel.** Start with the Studio models and reuse [the preview worker](#phase-8-persistent-engine-and-profiling). Show Denoise, Raw Details and Super Resolution with input type, availability and any reason a choice is unavailable. Distinguish an offline original, an unsupported sensor and a missing model. Never download a model on project open. Offer a deliberate install with size, licence and checksum, then allow offline use.

- Pin a 512 × 512 output crop under the pointer. Pan and toggle Before at the same scene coordinates. At 2×, compare against a matched Lanczos3 enlargement. Include the surrounding model context, share tile alignment with export and discard stale replies after a setting, version or photo switch.
- Start with Amount and a 2× size choice. Show output dimensions, estimated scratch space and a time estimate based on measured throughput when available. A 6,000 × 4,000 photo becomes 12,000 × 8,000. Only expose Preserve detail and Colour noise if the selected method supports independent adjustments. At zero strength bypass inference and match the unprocessed image or Lanczos3 exactly.
- Preview changes stay temporary. Escape cancels, Apply creates one undoable version and reopening restores the exact recipe. Never bake display overlays, viewing zoom or preview resolution into the master.

**R14-07 · Noise in rendered photographs.** Compare [NAFNet](https://github.com/megvii-research/NAFNet) and [Restormer](https://github.com/swz30/Restormer) real-image checkpoints independently with the current fixed-noise SwinIR model and model-free controls. Use the same input transform and output size. Compare noise in shadows with detail in hair, text and textiles at matched noise suppression. Keep the simpler option if the new model loses texture or misses the [preview budget](#additional-targets).

**R14-08 · Photographic 2×.** Compare a [SwinIR classical 2× model](https://github.com/JingyunLiang/SwinIR) directly with Lanczos3 and [Real-ESRGAN](https://github.com/xinntao/Real-ESRGAN) reduced to the same dimensions. Use known high-resolution originals, controlled reductions and native low-resolution captures. Review readable lettering, repeated patterns, edge halos, faces and equal-size prints. Reject invented details even when a sharpness score improves. Keep generative reconstruction outside the photographic default.

### RC 15 Camera profiles and RAW denoising

**R15-04 · Calibrate first.** Start with supported, uncompressed Bayer DNGs and a verified mosaic reader. Use the [known Bayer test array](docs/rust-performance.md#15-bayer-dng-decoding) and current decoder as references. The later [phase 15 decoder trial](#phase-15-native-raw-decoding-and-gpu-demosaicing) can reuse these checks. Check active area, CFA pattern and origin, bit depth, black level per channel and white level. Estimate per-channel read and shot noise from dark frames and pairs of flat fields across ISO settings. Fit variance against signal. Validate on unseen exposures and record the error per camera, readout mode, gain range and ISO. Never silently apply another camera’s profile.

**R15-05 · Sensor Denoise.** Evaluate [PMRID](https://github.com/MegEngine/PMRID) as a mobile Bayer baseline. Its published phone results do not establish mirrorless camera quality. Build a separate Rust sensor adapter with a documented input range, pattern packing and noise parameters. Check parity with the reference model on small fixtures before testing a camera family. Compare the same downstream demosaic and colour transform with denoising on and off.

1. Read the original mosaic and validate the camera profile. Subtract black and normalise using the verified sensor levels. Preserve highlights and avoid applying white balance twice.
2. Run sensor denoising before demosaicing. Restore the correct mosaic coordinates, then demosaic, apply camera colour and continue through the linear Develop pipeline. Run an RGB model only at its declared colour stage. Keep HDR values out of SDR-only graphs.
3. For X-Trans, linear DNG, unknown camera modes, missing profiles or offline originals, explain the limitation. Keep the ordinary renderer available. Require an explicit choice to run RGB denoising instead. Never substitute an offline proxy for a final render.

### RC 16 Raw Details and large images

**R16-05 · Raw Details.** Compare an edge-aware CPU reference and a neural demosaic candidate with the current LibRaw result using the same mosaic, crop and colour settings. Check false colour, moiré, zipper edges, fine foliage and clipped highlights at 1:1. Include rotated frames and odd crop origins. If one model performs both denoising and demosaicing, run it once and record that choice. Keep detail recovery independent of enlargement. A 24 MP source stays 24 MP with Raw Details alone.

**R16-06 · Bounded memory and acceleration.** Stream overlapping tiles through decode, inference, blending and output. Account for pinned buffers, model memory, temporary disk and the largest valid TIFF container before starting. Use a compatible large-file writer when required or decline the job before writing. Preserve the existing limits until the entire path passes. Test 48 → 192, 61 → 244 and 100 → 400 MP, odd sizes, low memory, disk exhaustion and cancellation at a tile boundary. Record peak RAM, VRAM and scratch bytes at each size. A true 4× option would multiply pixels by 16 and needs a separate qualification.

Use [ONNX Runtime on CPU](crates/desktop/kehpt/src/enhance.rs) as the RGB baseline. Trial Core ML on Apple silicon, CUDA or TensorRT on NVIDIA, DirectML on Windows and OpenVINO on Intel as supported by the installed runtime. Evaluate ROCm or a separate Vulkan implementation on compatible Linux devices. Record actual operator placement, precision, transfer cost and fallback. GPU finishing alone says nothing about model execution. Compare each backend to the same CPU model before enabling it. On device loss, discard incomplete output and retry safely on CPU or report the failure.

### RC 17 Batch enhancement and recovery

**R17-05 · Apply to a selection.** Preflight each source and report supported, offline, unavailable and already completed versions. Show per-photo progress, queue position and cancel or resume. Prioritise foreground editing under the [phase 12 workload](#phase-12-scheduling-and-regression-tests). Verify the source digest and version again before publishing.

- Keep a versioned sidecar recipe with source identity, edit revision, operation order, model and profile digests, scale, strength and colour space. Keep local runtime paths and credentials out of the project. Never load executable model data from a sidecar.
- Offer a new 16-bit colour-managed TIFF or a 32-bit linear working master where supported. Preserve provenance, orientation and allowed metadata. Respect privacy settings for GPS and faces. Verify the completed file before stacking it with the original. Keep linked results readable without the model. Prevent duplicated adjustments when opening a rendered result.
- Interrupt a 100-photo batch, restart, move the project and change one source. Resume only matching unfinished items. Require exactly one verified result per completed job, an explicit conflict for the changed source, zero original writes and zero duplicate versions. Repeat with a read-only referenced drive and with the model removed.

### Enhancement acceptance checks

Use [the release procedure](docs/release-checklist.md#enhancement-qualification) and [record a result](#record-a-result) per model, camera and backend. Use synthetic and public fixtures with documented terms. Compare known clean targets before testing natural photographs. Hold out cameras and scenes from calibration. Report blind preference alongside noise, colour error, texture retention and paired PSNR and SSIM. Inspect tile seams at 1:1 and in prints. Publish failures and unsupported sensor modes.

**Distribution.** Review code, model weights, conversion tools and dataset rights separately before shipping. Pin the exact graph, checksum, source, licence and preprocessing. Keep optional downloads separate from the application. Use [darktable](https://github.com/darktable-org/darktable) for camera profiling ideas and [Upscayl](https://github.com/upscayl/upscayl) and [chaiNNer](https://github.com/chaiNNer-org/chaiNNer) for workflow comparisons. Implement those ideas independently in Rust to preserve Kehpt’s MIT distribution. Defer any model without clear redistribution rights.

**After 0.5 · Burst trial.** Reuse phase 6 registration for multi-frame noise reduction and super resolution. Compare a static chart and moving subjects with the best single exposure at equal output size. Reject misregistered frames, mask motion and fall back to a single frame in uncertain regions. Check ghosting, detail gain, memory and elapsed time before offering the mode.

## External drives and migration

**Planned for Lightroom Classic.** Today, [Open Folder](docs/LIGHTROOM.md#choose-how-to-start) leaves photos in place and saves Kehpt edits beside them. Importing a `.lrcat` currently makes a verified copy. The proposed **From Lightroom** workflow will let photographers carry over their catalog work while keeping originals on internal or external HDDs and SSDs.

| Choice during migration | Where originals live | Where Kehpt saves work |
| --- | --- | --- |
| **Copy and verify** (existing default) | A verified copy in a new, self-contained project. | Portable edit files in the new project. |
| **Keep originals where they are** (planned) | The existing folders, even across multiple drives. Read them without moving, renaming or copying originals. | A separate writable project folder, preferably on a local SSD. Store links, edits, masks, versions and presets there. Let the photographer choose a separate cache location and size limit. |

### From a Lightroom catalog to a referenced project

1. **Check the catalog.** Reuse the [migration preview](docs/LIGHTROOM.md#choose-how-to-start) on a private snapshot of the closed catalog. Show the storage choice before creating a project. List each root, drive, file count, offline items and unsupported edits. Estimate project and preview space separately from the original bytes that stay on disk. Explain that the project alone does not back up the originals.
2. **Confirm the locations.** Let the photographer approve each source root. Map a stable photo ID to a root ID, relative path and verified content fingerprint. Record volume identity when available. A drive letter, mount path or filename alone cannot prove identity. Preserve missing entries and their catalog data for later reconnection. Never silently switch to copying.
3. **Bring over the work.** Use the same supported settings, ratings, flags, keywords, stacks, virtual copies, collections and preset checks in both modes. Report unsupported fields. Keep the Lightroom catalog, originals, XMP, third-party sidecars and installed presets unchanged. Store each virtual copy as a distinct version linked to one source.
4. **Edit and travel.** Read connected originals directly for development, 1:1 focus checks and final output. Offer optional, colour-managed smart previews for selected folders, albums or picks. Show which images are ready offline. Allow rating, culling, cropping, colour edits and sync with suitable previews. Label any proxy export with its actual dimensions. Queue full-resolution output until the original is available and verified.
5. **Reconnect safely.** Save edits locally even if a drive disappears. On return, verify the volume and each linked source before using it. Let users remap a moved root once. Flag changed files, ambiguous matches and conflicting edits for review. Resume queued exports only for verified matches and the requested version. Keep [manual Lightroom refresh](docs/LIGHTROOM.md#changes-after-the-move) and retain conflicting edits as separate versions.
6. **Move or back up.** Back up the project independently of the disposable cache. Offer an explicit **Collect and verify** action to build a new self-contained copy later. Require every selected original to be verified before marking that copy complete. Leave the referenced project usable after cancellation.

### Storage implementation and acceptance tests

- [ ] **RC 13 · Project storage.** Extend [migration](crates/desktop/kehpt/src/project/migrate.rs) and its [checkpoint](crates/desktop/kehpt/src/project/migrate/checkpoint.rs) with a versioned storage mode and root map. Keep old projects in their original mode. Separate [original lookup](crates/desktop/kehpt/src/project.rs) from [edit writes](crates/desktop/kehpt/src/project/save.rs). Reject paths escaping approved roots and keep all writes out of referenced source trees. Reopen a previously indexed 10,000-photo project within 2 s with the local index warm. Require zero full-original copies and zero writes to source drives in referenced mode.
- [ ] **RC 14 · Smart previews.** Extend the [preview cache](crates/desktop/kehpt/src/photo/project_cache.rs) and [desktop settings](kehpt-native/src/darkroom/preview.rs). Pin previews selected for travel and report insufficient space before building them. Store edits independently of the cache. Target 50 ms from slider movement to a visible change on a warm proxy. Compare the settled preview with a downscaled original render using the same colour transform.
- [ ] **RC 15 · Disconnected editing.** Extend [reconnection](crates/desktop/kehpt/src/project/reconnect.rs) and [navigation](kehpt-native/src/darkroom/navigation.rs). Prefer sequential reads on HDDs and limit speculative reads per drive. Target 50 ms for a cached switch, 250 ms for a first usable uncached SSD preview and 1 s on HDD. Show offline status within 2 s of an OS disconnect event. Restore browsing within 5 s of remounting a known drive. Report full verification time separately.
- [ ] **RC 17 · Recovery.** Repeat the [10,000-photo workflow](#the-10000-photo-workflow) in both storage modes on macOS, Windows and Linux. Use a catalog spanning a read-only HDD and an SSD with duplicate filenames. Disconnect one during preview generation and again during export. Edit offline, restart, clear disposable caches and try a different drive at the same path. Require zero lost edits, wrong relinks, altered source files or proxy substitutions in final exports. Compare supported edits and version counts across both migrations.

### Other migration sources

Use one preview and compatibility report across sources. Distinguish verified conversions, approximations, rendered references and unsupported items. Where an application manages its own originals, use authorised access or an explicit user export. Never write inside another application's managed library.

| Proposed milestone | Source | First acceptance test |
| --- | --- | --- |
| **RC 16** | Capture One Sessions and Catalogs | Reference accessible originals and preserve session folders. Compare ratings, labels, keywords and variants with supported metadata or exports. Account for every variant and flag unsupported adjustments. |
| **RC 18** | Pixelmator Pro | Keep the editable document linked to its source and rendered TIFF or JPEG using [retouch returns](crates/desktop/kehpt/src/project/retouched.rs). Reopen the document externally and verify its bytes remain unchanged during import. |
| **RC 18** | Photomator and Apple Photos | Preserve accessible originals, companion files and rendered edits. Use PhotoKit with permission on macOS or user exports. Handle denied access and cloud-only items explicitly. Report every missing asset and never treat a rendered edit as the original. |

## Performance roadmap

**Phase 8 is in progress on main. Phases 9–12 are planned.** The goal is to keep the next photo, brush stroke or slider adjustment responsive during imports, AI analysis and exports. The [feature count](#feature-coverage) tracks functionality separately.

| Phase | First deliverable | Evidence to collect |
| --- | --- | --- |
| [8 · Persistent engine](#phase-8-persistent-engine-and-profiling) | Reuse one Rust preview worker and its decoded image during a Develop session. | Process launches, RAW decodes, bytes copied and time to visible edit. |
| [9 · GPU editing](#phase-9-interactive-gpu-editing) | Adjust exposure and white balance on a texture that stays on the GPU. | Frame times, transfers and colour differences against the CPU renderer. |
| [10 · Predictive loading](#phase-10-predictive-loading-and-memory) | Prepare the next visible photos and render only the detail needed at the current zoom. | Time to sharp detail, cache hits, wasted reads and peak memory. |
| [11 · AI and search](#phase-11-ai-and-catalogue-search) | Reuse model sessions, batch analysis and test indexed search over a million photos. | Photos per second, missed keepers, search latency and recall. |
| [12 · Heavy workloads](#phase-12-scheduling-and-regression-tests) | Keep editing responsive while other jobs share the CPU, GPU and drives. | Frame stalls, completed work, power use and recovery after interruption. |

### Phase 8. Persistent engine and profiling

The [desktop preview queue](kehpt-native/src/darkroom/pictures.rs) limits concurrent requests and skips intermediate slider settings. On main, adjusted Fit previews reuse one image in a [project worker](crates/desktop/kehpt/src/project/worker.rs). The [ordinary command](kehpt-native/src/darkroom.rs) remains available if the worker exits. See the [comparison procedure](docs/release-checklist.md#persistent-preview-checks).

- [ ] Trace one request from input through queueing, process startup, cache lookup, decode, resize, adjustments, histogram, upload and presentation. Record local timings without image paths or photo contents.
- [ ] Compare the current preview queue with a worker that cancels superseded work. Measure the cost of refreshing the histogram asynchronously and discard statistics from older edits. Compare 768 px and 1,536 px previews during movement, then refine to the viewport size. Use original detail for focus inspection.
- [x] Keep a read-only preview worker for adjusted Fit views with CLI fallback. Associate requests with a folder, source, version, resolution and revision. Discard cancelled replies on selection changes.
- [ ] Compare cancellation during slider movement with the current behaviour of finishing one frame before rendering the latest settings.
- [x] Retain one reduced linear or display image across compatible edits.
- [ ] Reuse bounded buffers and compare shared memory with the current pipe transport. Measure copies before adopting a more complex transport.
- [ ] Benchmark SIMD resize and colour operations on ARM and x86. Coordinate Rayon, decoder and inference thread counts so they share one CPU budget.

**Proposed target.** Show the first exposure change within 100 ms on a warm 64 MP source. Every one-second drag must show intermediate photo changes before release. Show no stale frames after switching photos or versions.

**Acceptance test.** Drag exposure through 100 updates on one cached 64 MP RAW. After warm-up, trace zero extra process starts and zero repeat RAW decodes while the base stays resident. Switch versions mid-render, replace a source and restart a failed worker. Verify the correct preview returns, unsaved edits survive and the CLI can still render the same final image.

### Phase 9. Interactive GPU editing

Build on [Studio’s existing CPU and wgpu paths](crates/desktop/kehpt/src/studio/grade.rs). The desktop currently uses OpenGL through eframe. First compare wgpu presentation with the cost of copying a rendered frame back to the existing UI.

- [ ] Keep [Enhance inference](#rc-16-raw-details-and-large-images) off the interactive draw path. Reuse a finished enhancement while grading and invalidate it when its upstream data changes. Measure shader and inference costs separately.
- [ ] Upload one linear working image. Keep it resident and change shader parameters during exposure, white-balance and HSL drags. Measure texture uploads and readbacks per frame.
- [ ] Track dependencies from decode and geometry through colour, tone curves, LUTs, masks, sharpening and display. Recompute only affected stages. A tone curve change should reuse the decoded and lens-corrected image.
- [ ] Render at viewport resolution during interaction and refine after release. Update only touched tiles for local edits, with overlap for blur and sharpening. Recompute the whole frame when an operation depends on global image statistics.
- [ ] Reduce histograms on the GPU where supported. Keep a CPU path for unsupported effects, low memory and device loss. Always export from full-resolution sources.

**Proposed target.** Reach the [production interaction targets](#interactive-milestones) for exposure, white balance and [HSL](#rc-14-hsl-and-selective-colour), including a first visible change within 50 ms at idle. Test editing during export separately in phase 12. Use zero full-frame readbacks per drag frame on the resident GPU path. Reject visible tile seams or changes outside the reference colour tolerance.

**Acceptance test.** Replay a slider sweep and brush strokes crossing tile boundaries on 24, 48, 60 and 64 MP fixtures. Compare the settled result with [linear colour references](docs/LIGHTROOM.md#linear-colour-checks-on-linux) and full-frame CPU renders. Record pixel error, clipping, mask seams, p95 frame time and recovery after device loss on Metal, Vulkan and DirectX 12.

### Phase 10. Predictive loading and memory

- [ ] Build a multiresolution pyramid of thumbnails, fit previews and 1:1 tiles. Reuse embedded previews for rapid browsing. Distinguish provisional views from developed images and require original detail for focus inspection.
- [ ] Start with two photos ahead and one behind in the filtered order. Adapt to navigation speed, direction, burst groups and pinned comparisons. Cancel speculative reads on reversal, filter change or project close.
- [ ] Keep active textures on the GPU, nearby decoded images in RAM and reusable proxies on local SSD. Key caches by source identity, edit revision, orientation, colour transform, render version and scale. Keep originals and sidecars independent of cache eviction.
- [ ] Extend the [manual preview budgets](docs/LIGHTROOM.md#choose-preview-settings) with an optional adaptive budget. Count shared CPU and GPU allocations once on unified-memory systems. Evict speculative work first and stop prefetching under memory pressure.

| Installed RAM | 8 GB | 16 GB | 32 GB | 64 GB | 128 GB |
| --- | ---: | ---: | ---: | ---: | ---: |
| Working cache limits to test | 1–2 GB | 3–5 GB | 6–10 GB | 12–20 GB | 24–40 GB |

These are experimental ceilings. Start small, respect manual limits and leave headroom for the OS, other applications, AI and exports.

**Proposed target.** Over 10,000 photos, show the next correct cached frame within 50 ms and an uncached fit preview within 250 ms on local SSD. Keep retained cache bytes within the selected budget after eviction. Count every wrong or stale frame as a failure.

**Acceptance test.** Navigate forward, reverse, jump between bursts and zoom on a 10,000-photo shoot. Repeat with prefetch disabled, a slow removable drive and limited memory. Report useful cache hits, unused bytes fetched, peak RAM and GPU memory, and time to the correct sharp frame. Check that replacing an original or restoring an edit invalidates stale previews.

#### Pinch-to-zoom

**RC 15 · Library loupe, Cull and Develop.** Pinch out to inspect a face or a mask edge and pinch in to return to Fit. Anchor the photo to the pointer on a trackpad or the midpoint of two fingers on a touchscreen. In linked comparisons, keep both views on the same relative detail.

- [ ] Handle gestures over the [photo canvas](kehpt-native/src/darkroom/pictures.rs) only. Keep the interface scale and two-finger scrolling elsewhere unchanged. Preserve keyboard, mouse, Fit and 1:1 controls. A pinch must never paint a mask, move a crop or create an edit history entry.
- [ ] Scale the cached image immediately, request visible detail tiles and discard late results after a photo switch. Preserve the zoom anchor when sharper pixels arrive. Show when only an offline preview is available.
- [ ] Test trackpads on macOS, Windows and Linux and touchscreens where supported. On a cached 64 MP photo, target a first visible response within **50 ms p95**, **60 fps** during the gesture and cached 1:1 detail within **100 ms p95**. Repeat 100 zoom cycles on standard and high-density displays. Limit anchor drift to **2 display pixels** whenever the image bounds allow it. Check rotated and cropped photos, linked views, offline previews and cancellation.

### Phase 11. AI and catalogue search

- [ ] Keep verified model sessions warm while a job or interactive tool needs them. Share preprocessing across compatible models, batch inputs where the model supports it and shrink batches under memory pressure. Cache embeddings by source, model and preprocessing version.
- [ ] Compare CPU inference with Core ML on Apple silicon, CUDA or TensorRT on NVIDIA, DirectML on Windows, ROCm on supported AMD hardware and OpenVINO on Intel. Detect support per model. Keep CPU fallback and test FP16 and INT8 against full precision before enabling either.
- [ ] Test a staged cull. Run inexpensive quality checks and burst grouping first, then spend more inference time on ambiguous groups. Preserve manual picks and protected brackets. Compare with running the full model on every frame.
- [ ] Benchmark an optional HNSW index against [exact search](#reproduce-the-search-check). Retrieve candidates, enforce album and metadata filters, then rerank with exact scores. Use exact search for small selections or insufficient matches. Keep checksum-based duplicate detection exact.
- [ ] Evaluate memory-mapped vectors, bitmap filters, batched SQLite updates and WAL on compatible local storage. Publish a replacement index only after verification. Test interrupted updates, deletions, model changes and rebuilds from the catalogue.

**Proposed target.** Reduce active review minutes per 1,000 photos by at least 30% against unassisted review at the same selection budget. Retain at least 99% of independently labelled keepers and all protected manual decisions. Return the warm top 20 from one million indexed photos within 100 ms with at least 99% mean overlap with exact results.

**Acceptance test.** Compare [keeper recall and review effort](docs/LIGHTROOM.md#compare-keep-rates) on held-out labelled shoots. For search, measure cold and warm queries at 100,000 and one million assets. Aim for at least 99% average overlap with the exact top 20 across a fixed query set, including filtered queries. Report query embedding time and [human-rated relevance](NATIVE.md#measure-library-search-and-speech) separately. Keep the exact path available if quality falls short.

### Phase 12. Scheduling and regression tests

Reserve capacity for the active photo. Limit concurrent CPU work, GPU submissions and reads per drive. Yield between tiles, files or inference batches and give waiting jobs a minimum share so a long editing session cannot stall a backup.

| Priority | Work | Behaviour under load |
| --- | --- | --- |
| P0 | Input, navigation and drawing | Keep blocking disk and model work off the UI thread. |
| P1 | Active photo, crop, zoom and masks | Run the newest visible request first. |
| P2 | Neighbouring frames and nearby tiles | Discard predictions when navigation changes. |
| P3 | Import, verification, culling, AI and export | Bound concurrency and preserve resumable progress. |
| P4 | Index maintenance and cache cleanup | Defer during interaction or high storage load. |

- [ ] Compare **Battery Saver** with limited prefetch and deferred AI, **Balanced** with adaptive defaults, **Performance** with deeper prefetch and **Workstation** with larger bounded batches. Test on battery and mains power. Keep verification and export quality identical across modes.
- [ ] Evaluate hardware video decoding and encoding separately. Compare timing, audio sync, colours and quality with the [software video checks](docs/release-checklist.md#camera-video-checks). Fall back when the device or codec is unsupported.
- [ ] Run deterministic correctness tests in CI. Track timing regressions on fixed machines, rerun outliers and attach a trace to reproducible slowdowns. Start by investigating a p95 slowdown above 10% on two consecutive runs.

**Proposed target.** Maintain 30 fps while exporting and keep input-to-photo latency within 100 ms under combined load. Sustain at least 50% of isolated export throughput during the editing run. Complete the [10,000-photo workflow](#the-10000-photo-workflow) without a lost edit, missing file or checksum mismatch.

**Acceptance test.** Edit a 60 MP image while importing a second shoot, indexing an archive and exporting 1,000 JPEGs. Run for at least ten minutes. Record frame stalls, time to first reviewable photo, throughput for each job, memory pressure and thermal throttling. Interrupt and resume transfers, then verify originals, sidecars, manifests and export counts.

## Remaining milestones

The [feature map](docs/feature-coverage.md#3-parity-map) tracks ten partial capabilities and one licensing risk. The release below is the first checkpoint for each gap. A trial can end with a documented limitation. Do not count unsupported workflows as shipped.

### Photography and delivery gaps

| Checkpoint | Work still open | Proposed acceptance test |
| --- | --- | --- |
| RC 14 · EDIT-02 | Improve preset translation, learned looks and camera matching. Check Lightroom orientation, crop margins, manual distortion, ICC and [DCP feasibility](docs/release-checklist.md#camera-profile-assessment). | Report every unmapped setting. On held-out RAW/JPEG pairs, report median and worst colour error by camera and light. Target at least 10% lower median ΔE00 than the current learned profile with no increase in clipped chart patches. Check DCP stages separately before enabling import. |
| RC 14 trial, later automation · RET-01 | Validate skin texture, stray hair and glasses glare. Compare BiRefNet alone with ViTMatte refinement and test optional prompted selection only where model access and redistribution terms permit. | On [labelled cutouts](docs/release-checklist.md#subject-edge-checks), reduce mean absolute alpha error in the edge band by 10% against the unrefined baseline. Check spill on black and white, preserve protected skin detail and verify undo. |
| RC 14 trial, later automation · RET-02 | Extend plain backdrops and manual repairs to complex backgrounds, distractions and clothing creases. | Use difficult silhouettes and tilted crops. Zero pixel changes outside the declared mask plus feather and filter support. Reject visible seams at 1:1. |
| RC 16 · CULL-05 | Separate duplicates from intentional variations and keep RAW/JPEG pairs, brackets and multiple good frames in a burst. | Compare against delivered picks on unseen shoots. Meet phase 11 recall, preserve 100% of protected frames and count false merges separately. |
| RC 16 trial · RET-03 | Sync repairs across motion, scale and rotation. Skip uncertain matches and already edited versions. | On held-out bursts, require ≥99% precision among automatic placements. Report skipped repairs and coverage. Zero overwritten saved edits. |
| RC 17 · EXP-02 | Check JPEG, TIFF and XMP handoff to Photoshop, Bridge, Photo Mechanic, Lightroom and Capture One. | Reopen the intended image in each available application. Verify ratings, labels, source links and returned versions after a rename. Record untested application versions. |
| RC 17 local, hosted later · GAL-01 | Verify private proofs, downloads and favourite returns. Add authenticated feedback and live sync only with configured hosting. | Reconcile all 500 proofs after moving a shoot. Exclude private paths and snapshots. For hosting, verify revoked links and cross-account requests cannot read any media. |
| RC 18 and stable · PLAT-01 | Check native installers, optional models, screen readers, high contrast, keyboard navigation and upgrade recovery. | Complete the [distribution matrix](#distribution-and-recovery) on clean machines. Zero project changes after rolling back an unopened project. |
| Later, provider dependent · GAL-03 | Extend verified offline quotes to digital sales, payments, tax, shipping and print lab fulfilment. | With a configured test provider, retry checkout, refund and fulfilment events. Reconcile every amount and item with the quote, with zero duplicate charges or shipments. |

### AURA assisted retouching

**RC 16 experiment in Develop.** Test [direct AURA integration](#direct-aura-integration) alongside the independent Rust planner. Choose **Suggest lighting** on a backlit portrait. Compare the original with a proposed edit, inspect the subject mask and shadow lift, then adjust, accept or discard each step. [AURA](https://github.com/PolyU-VCLab/AURA) provides the design reference for inspecting the result of each edit before choosing the next one.

- [ ] **RC 14 groundwork.** Define a Rust action enum for bounded exposure, highlights, shadows, [HSL](#rc-14-hsl-and-selective-colour), subject, gradient and luminance masks, and stop. Test deterministic action sequences on the [preview worker](crates/desktop/kehpt/src/project/worker.rs). Keep the worker read-only. Use [portable masks](crates/desktop/kehpt/src/project/masks.rs) so accepted edits reopen without inference.
- [ ] **RC 16 trial.** Run the selected provider on a 1,024 px long-edge preview. Render each proposed step, check clipping, colour shifts and mask spill, then keep the best acceptable result. Stop on no improvement, cancellation, a changed source revision or four edits. Recompute dependent steps when an earlier one changes. Show before/after, editable sliders and masks. Only acceptance creates a [new version](crates/desktop/kehpt/src/project/save.rs). Preserve the original and every prior edit.
- [ ] **RC 17 batch check.** Offer a contact sheet of suggestions for selected photos. Reassess each frame, flag uncertain results and skip protected versions. Resume only unfinished proposals after interruption. Keep approval separate from export.

**Proposed checks.** On a warm 64 MP source with a cached preview and loaded model, target p95 ≤2 s to the first visible proposal and ≤10 s for the complete pass. Report cold start, memory and CPU fallback separately. On at least 100 held-out portraits, landscapes and mixed-light scenes, require blind preference over the current single-pass edit on ≥60% of all comparisons, counting ties separately. Check skin, clipped highlights and mask boundaries at 1:1. Require zero project writes on discard and zero duplicate versions on retry.

#### Direct AURA integration

**R14-05 · Build the adapter first.** Define a provider boundary in Rust. Send a bounded preview, its dimensions and an opaque revision ID. Accept one typed edit or stop per turn. Keep source paths, credentials and write access inside Kehpt. Add a deterministic replay provider and an optional connection to a separately configured AURA runtime. Keep the native planner selectable independently.

| Upstream operation | Kehpt mapping | Required test |
| --- | --- | --- |
| Global Lightroom adjustment | Translate supported values into a draft recipe. Validate ranges and preserve omitted settings. | Replay a partial exposure edit on a version with existing HSL and crop settings. Reject invalid numbers without mutating the draft. |
| LinearMaskParam and EndpointRegionTarget | Convert anchors to image coordinates. Build a linear gradient or a soft band between two boundaries. | Compare labelled control points before and after crop, rotation and flip. Check both sides of the feather. |
| SemanticTarget and AISegment | Request a supported subject or region mask. Apply any luminance limits to the selected area. | Test a backlit subject and a missing category. Return an explicit unsupported result if the region cannot be resolved. Never widen a failed local edit to the full frame. |
| RaypathTarget and CompositeTarget | Construct the directional region or combine supported child masks. Preserve ordering and bounds. | Test overlapping, empty and unsupported regions. Require zero changes outside the effective mask. |
| Terminate, timeout or cancellation | Stop requesting actions. Retain only the last valid preview for review. | Deliver a late response after a photo switch. Require zero stale frames, saved versions or background exports. |

**R16-03 · Connect real inference.** Pin the [upstream runtime](https://github.com/PolyU-VCLab/AURA/tree/main/test_code), model identifiers, checksums and [tool server](https://github.com/PolyU-VCLab/AURA/tree/main/tool_server) capabilities. Verify that a runnable inference client and compatible weights exist. The tool server alone cannot select the next edit. Run a permitted reference session with the upstream Lightroom service, then replay the supported operations through Kehpt. Compare the resulting masks and rendering differences. Feed each new Kehpt preview back to the connected model for a separate live run. Report action count, unsupported tools, stopping reason, latency and visual quality. Keep the reference renderer out of the default desktop installation.

**R17-02 · Qualify each provider separately.** Repeat the batch test with interruption, provider failure and a manually edited version. Reopen accepted edits with the provider removed. Require identical saved recipes and masks, no duplicate versions and no silent change of provider.

**Availability and licence.** The [AURA inference guide](https://github.com/PolyU-VCLab/AURA/blob/main/test_code/README.md) lists weights as pending. Recheck before the live trial. The [AURA licence](https://github.com/PolyU-VCLab/AURA/blob/main/LICENSE) covers its code and AURA-5K under CC BY-NC 4.0. Use original synthetic fixtures for adapter development. Keep upstream code, prompts, data and weights out of MIT packages. Document permitted use of each component before running it. Obtain separate permission for commercial use of restricted material and verify redistribution terms before bundling. Track live inference and distribution independently so missing rights or weights do not hold up the native workflow.

### Media, storage and integration gaps

| Checkpoint | Work still open | Proposed acceptance test |
| --- | --- | --- |
| RC 15–17 · Archives and Greycard | Exercise [all 14 documented workflows](docs/GREYCARD.md#coverage-across-greycards-14-guide-chapters), including companion discovery, versions, scopes, tilted crops and archive restore. Compare camera matches, merges and supported presets against independent references. | Resume restoring a two-card shoot with repeated names after disconnecting and reconnecting a drive. Match every original and companion checksum, preserve competing edits and reopen each delivered version. Record unsupported operations, including any unverified linear DNG output. |
| RC 16 · Search and speech | Expand [offline trials](docs/release-checklist.md#offline-library-trials) to human-rated results, labelled transcripts and consented People matches. Include keyword suggestions and preference learning on unseen events. | Report top-20 relevance, word error rate and false matches by fixture. Require no decline from the fixed reference at equal coverage. Zero face indexing without opt-in. |
| RC 17 · Remote libraries | Extend WebDAV and Internet Archive checks to authenticated providers, expired sessions and interrupted retrieval. | Cancel a scan without losing the previous index. Renew access and verify every resumed download by checksum. Perform no remote writes during a read-only scan. |
| RC 17 trial, later expansion · VIEW-04 | Check gyro offset, linear clock drift and three-axis correction on real recordings. Calibrate Standard and Fisheye lenses from charts. Evaluate sensor tilt, further lens models and rolling-shutter correction. | Compare against known camera motion and grid points. Target median reprojection error ≤1 px at 1080p and sync error ≤1 output frame. Reject missing frames, unstable warps and unintended changes to duration. |
| RC 17 · Film | Compare [shot timing and transitions](docs/FILM.md#shot-timeline-on-main), mixed fractional rates and recording playback with export on physical audio devices. | Verify first and last frames at each cut, with audio drift ≤1 output frame over a ten-minute test. Preserve the previous timeline revision after cancellation. |
| Blocked pending terms · VIEW-03 | Review R3D and BRAW SDK rights, camera fixtures and codec support. | Require documented permission for the intended distribution and reference frame, metadata and audio checks for each supported mode. Unsupported modes must be identified before processing. |
| Later · Studio and shared storage | Validate [Rust handover](docs/IMPLEMENTATION-STATUS.md), optional git-annex and DataLad adapters, host integrations, independent recovery and read-only drive streaming on physical hardware. | Complete three independent handovers with zero missing required files. Compare active minutes, seek latency and bytes against a local copy. Keep shared writes disabled until stale-writer, full-disk, power-loss and revocation tests pass. |

Hosted services, transactions, experimental media integrations and new model downloads stay opt-in. Review [third-party licences](LICENSES-THIRD-PARTY.md) and maintain the local workflow when a provider, model or device is unavailable.

### Model Context Protocol

**Goal.** Let an assistant find the best frames of a shoot, propose lighting changes and prepare a proof gallery for approval. Also let Kehpt use tools from trusted MCP servers. Both directions are optional. Editing, search and delivery must work with MCP disabled.

| Milestone | Implementation for main Codex | Proposed acceptance test |
| --- | --- | --- |
| RC 16 · Local server | Add a Rust MCP adapter using the [official SDK](https://github.com/modelcontextprotocol/rust-sdk) over stdio. Start read-only. Expose scoped projects, selections, versions, metadata, small previews and job status as resources with URI templates. Add paginated search and comparison tools plus prompts for culling, colour review and delivery. | On a warm local 10,000-photo catalogue, return the first 100 metadata rows within 150 ms p95 and a cached preview within 250 ms p95. Traverse all pages of a fixed selection with no gaps or duplicates. Verify zero writes and zero network traffic by default. |
| RC 17 · Approved actions | Share typed operations with the desktop for import, relink, ratings, keywords, culling, versions, presets, HSL, masks, [lighting suggestions](#aura-assisted-retouching), sync, proofs and export. Return a dry run with affected IDs, revisions and destinations. Recheck approval and revisions at commit. Reuse [save conflicts](crates/desktop/kehpt/src/project/save.rs) and the [delivery queue](crates/desktop/kehpt/src/project/deliver/queue.rs). | Return a local job ID within 200 ms p95 after approval. Report progress at least once a second during active work. Acknowledge cancel within 250 ms p95. Disconnect and retry a 500-proof job with zero duplicate files, edits or overwritten originals. |
| RC 18 · Client and remote access | Add a connections panel to register trusted local stdio or remote Streamable HTTP servers, inspect capabilities and revoke access. Support external tools, resources and prompts. Offer Streamable HTTP for Kehpt’s own server by explicit opt-in. Require HTTPS for remote connections, MCP OAuth authorization, audience and scope validation, origin checks and OS credential storage. | Test both roles against independent peers on macOS, Windows and Linux. Reject expired or wrong-audience tokens. Revoke a connection mid-job and verify no further data or edits pass. Preserve local work through server loss and reconnect. |

- [ ] **Protocol coverage.** Pin a [stable specification](https://modelcontextprotocol.io/specification/2026-07-28) and test negotiation with the previous supported version. Cover discovery, capability changes, JSON schemas and structured errors, completions, resource subscriptions, notifications, logging, progress, cancellation and resumable tasks where negotiated. Support roots, sampling and elicitation with explicit consent where available. Provide polling and local confirmation when peers lack optional features.
- [ ] **Trust boundaries.** Grant access per connection, project, action and destination. Default to opaque IDs and minimal metadata. Require explicit permission for previews, originals, location, People data and external transfers. Validate paths after resolving links. Treat filenames, metadata and remote responses as untrusted data. Never run arbitrary commands from a tool response. Keep a redacted activity log and provide a disconnect switch.
- [ ] **Release evidence.** Publish setup examples for Codex and Claude Desktop, a versioned capability matrix and reproducible [MCP Inspector](https://github.com/modelcontextprotocol/inspector) checks. Run conformance tests for each advertised capability. Simulate malformed input, stale approvals, retried calls, offline drives and conflicting desktop edits. Require zero unauthorized reads or writes and retain the [editing under load targets](#phase-12-scheduling-and-regression-tests).

## Before a stable release

- [ ] **Measure the full workflow.** Publish the [10,000-photo results](#the-10000-photo-workflow) and [native interaction timings](#interactive-milestones) for each reference platform. Investigate repeatable regressions before changing defaults.
- [ ] **Protect originals.** Interrupt a transfer, move a project and restore a backup. Verify the original files, sidecars, ratings and edit versions at each step.
- [ ] **Check the Lightroom handover.** Compare imported settings, framing and preset output with reference exports across catalog generations. Run the [external-drive recovery checks](#storage-implementation-and-acceptance-tests) for both copied and referenced catalogs.
- [ ] **Review a complete shoot.** Measure missed picks, review time, RAW colour and detail. Match returned favourites to the right versions after a folder move.
- [ ] **Check the desktop workspace.** Repeat [layout, scope and second-display tests](#desktop-workspace) on mixed-DPI monitors. Check [installed icons](#installed-app-icons) after upgrades and relaunch.
- [ ] **Qualify Enhance.** Run [the model and recovery matrix](docs/release-checklist.md#enhancement-qualification) for each enabled camera, model and backend. Publish the tested size limits and the model-free fallback. Keep experimental results separate.
- [ ] **Check distribution.** Test clean installs, upgrades and rollback on macOS, Windows and Linux. Track Apple notarisation and Windows publisher signing in the [release checks](docs/release-checklist.md).

### Distribution and recovery

| Platform | Test on a clean installation | Evidence required for stable |
| --- | --- | --- |
| macOS | Install the DMG, run offline, grant removable-volume access, upgrade and roll back. | Verify signing, notarisation and Gatekeeper on supported Macs. Reopen a saved project after rollback. |
| Windows | Install the EXE as a standard user, change a drive letter and exercise long and Unicode paths. | Verify publisher signature, upgrade, rollback and uninstall. Reconnect the correct archive with no user files removed. |
| Linux | Test the [AppImage](docs/release-checklist.md#linux-appimage) on Fedora and DEB on a supported Debian-based system. Test [Docker](docs/docker.md) with separate read-only media and writable output mounts. | Start without a development toolchain. Complete a RAW edit, offline search, export and restart on each supported path. Verify source checksums. |
| All supported builds | Check clean start, high contrast, keyboard-only navigation, accessibility tools, optional models missing, low disk space and crash recovery. | Publish checksums and exact build IDs. Pass the [release checklist](docs/release-checklist.md#before-general-availability), licence review and independent restore checks. Report untested configurations. |

### Decision for stable

Qualify existing supported workflows, the two Lightroom storage modes and every new feature enabled by default. Keep experimental automation and service-dependent work separate. A failed integrity check blocks promotion. A missed performance goal stays open with its hardware, measured value and decision recorded. For an unverified optional integration, keep the fallback and state the limitation in the release notes.

<details>
<summary>Explore the native workspace by stage, including supported edits and recovery tools</summary>

| Stage | Available in RC 12 | Before a stable release |
| --- | --- | --- |
| Lightroom Classic migration | Catalog discovery, preview, [reconnecting moved catalogs](docs/LIGHTROOM.md#locate-a-moved-lightroom-catalog), drive mapping, verified copy, [resume with drive checks and an edit preview](docs/LIGHTROOM.md#resume-a-lightroom-copy), [searchable project presets](docs/LIGHTROOM.md#find-a-lightroom-preset), [stack browsing in catalog order](docs/LIGHTROOM.md#browse-lightroom-stacks), [preset compatibility review before and after copying](docs/LIGHTROOM.md#review-preset-compatibility), [partial edit recovery and review by setting](docs/LIGHTROOM.md#check-imported-edits), [refresh preview with new originals, version updates and conflicts](docs/LIGHTROOM.md#changes-after-the-move) and [offline search and remapping for missing originals](docs/LIGHTROOM.md#review-missing-originals) | Test multiple real catalog generations, physical drive removal during writes and large libraries on macOS, Windows and Linux. Measure the extra read time for content checks. Check the report against Lightroom metadata and reference renders. |
| Folder-based editing | Portable sidecars, [Lightroom XMP metadata and keyword hierarchies](docs/LIGHTROOM.md#open-a-folder-with-lightroom-xmp-files), versions, snapshots, history, [save conflict review](docs/LIGHTROOM.md#keep-both-versions-after-a-save-conflict), [recovery after a rename](docs/LIGHTROOM.md#reconnect-edits-after-a-rename), [incremental project archives](docs/LIGHTROOM.md#archive-and-restore-a-project), [selected-photo and project-wide edit recovery](docs/LIGHTROOM.md#restore-missing-or-damaged-edits), changed-original checks and preservation of XMP and Greycard files, including [Greycard edits on cards](NATIVE.md#preserve-greycard-edits-during-import) | Validate round trips after moving, renaming and restoring real projects. Test interrupted archiving on removable drives. Compare [synthetic recovery measurements](CONTRIBUTING.md#local-checks) with backup growth and restore times on large RAW shoots and removable drives. |
| Library and Cull | [Capture time, filename and rating sorts](docs/LIGHTROOM.md#sort-photos), [clock alignment by reference photo or offset](docs/LIGHTROOM.md#align-camera-clocks), [two-pair clock drift correction](docs/LIGHTROOM.md#correct-clock-drift), [portable clock corrections](docs/LIGHTROOM.md#save-and-restore-clock-alignment), [preview memory budgets](docs/LIGHTROOM.md#choose-preview-settings), [automatic recovery of damaged project thumbnails](docs/release-checklist.md#raw-preview-recovery), shared selection, filmstrip, [metadata search, keyboard grid navigation and decision undo](docs/LIGHTROOM.md#work-through-a-shoot), [combined rating, flag and colour filters](docs/LIGHTROOM.md#filter-by-rating-flag-and-colour-label), loupe, [linked 1:1 comparison with focus peaking](docs/LIGHTROOM.md#inspect-focus-at-11), [pinned comparisons across bursts](docs/LIGHTROOM.md#compare-across-bursts), [paired variation review](docs/LIGHTROOM.md#compare-variations), survey, rating shortcuts, [reversible reject review](docs/LIGHTROOM.md#review-rejected-photos), [classic pick review](docs/LIGHTROOM.md#bring-over-classic-kehpt-picks), suggested picks, [exact copies across folders](docs/LIGHTROOM.md#review-exact-copies), [import checks](docs/LIGHTROOM.md#check-imported-files-in-library) and [single-edit restore](docs/LIGHTROOM.md#restore-a-missing-imported-edit), Second Look and a [read-only check against saved keepers](docs/LIGHTROOM.md#check-saved-picks) | Measure keeper recall, surfaced rejects and review time on independently labelled shoots. Test older databases and large batches on external drives. Measure keypress to display latency on real shoots alongside the [synthetic search and grid tests](CONTRIBUTING.md#local-checks). Check screen reader and high contrast support on each platform. |
| Develop and Deliver | [Film negative conversion and selective sync](docs/LIGHTROOM.md#convert-a-film-negative), [external editing and verified retouch returns](docs/LIGHTROOM.md#edit-a-copy-in-another-application) with [source comparison after renames](docs/LIGHTROOM.md#compare-a-retouch-after-a-rename), [16-bit and float working TIFFs](docs/LIGHTROOM.md#save-a-working-tiff), [Shadow tint and RGB primaries](docs/LIGHTROOM.md#adjust-colour-calibration), [Linear RAW colour and grey-point sampling](docs/LIGHTROOM.md#set-white-balance-from-the-original), [histogram and clipping warnings](docs/LIGHTROOM.md#check-colour-and-clipping), [waveform, parade and vectorscope](docs/LIGHTROOM.md#read-the-waveform-parade-and-vectorscope) with [selected-mask readings](docs/LIGHTROOM.md#measure-a-mask), [full-resolution RGB pins](docs/LIGHTROOM.md#compare-rgb-readings), [reversible Lightroom panel switches](docs/LIGHTROOM.md#turn-adjustments-on-or-off), [selective settings sync](docs/LIGHTROOM.md#sync-develop-settings), [reversible cropping, rotation, flipping and straightening](docs/LIGHTROOM.md#crop-a-photo), [manual lens distortion correction](docs/LIGHTROOM.md#correct-lens-distortion), [Lightroom framing with mirrored orientations, tilt correction and DNG crop margins](docs/LIGHTROOM.md#check-imported-framing), [four colour wheels and split toning](docs/LIGHTROOM.md#grade-shadows-midtones-and-highlights), [Texture and Clarity](docs/LIGHTROOM.md#adjust-texture-and-clarity), [Dehaze](docs/LIGHTROOM.md#reduce-haze-or-add-mist), [noise reduction](docs/LIGHTROOM.md#reduce-noise), [sharpening](docs/LIGHTROOM.md#sharpen-edges), [Whites and Blacks with Lightroom preset support](docs/LIGHTROOM.md#set-whites-and-blacks), separate eight-band [black-and-white](docs/LIGHTROOM.md#mix-black-and-white) and colour mixers, [four adjustable tone curve regions](docs/LIGHTROOM.md#adjust-tone-curve-regions), editable RGB and channel curves, [sampled colour](docs/LIGHTROOM.md#select-a-colour-range) and [luminance ranges](docs/LIGHTROOM.md#select-a-luminance-range), guided and automatic masks, [four mask inspection views](docs/LIGHTROOM.md#inspect-mask-edges), brushes, heal and clone, preset import, single JPEGs and [resumable batches](docs/LIGHTROOM.md#resume-a-jpeg-batch), [resumable offline proof galleries](docs/LIGHTROOM.md#resume-a-proof-gallery), [resumable client deliveries](docs/LIGHTROOM.md#resume-a-client-delivery), [delivery history and JPEG lookup](docs/LIGHTROOM.md#find-an-exported-jpeg), [reopening verified edits in Develop](docs/LIGHTROOM.md#reopen-a-delivered-edit) after [moving originals](docs/LIGHTROOM.md#after-moving-an-original), [verified returns after renames](docs/LIGHTROOM.md#return-favourites-after-a-rename) and [per-version proof comparisons and export choices](docs/LIGHTROOM.md#compare-changed-favourites) | Compare framing with real Lightroom exports across camera orientations and RAW active areas. Check tilted crops, mirrored images and manual distortion correction on real lens charts. Check RAW colour against calibrated charts and camera reference renders. Validate full-size edges, repairs and 1:1 latency on real shoots. Compare the [1,000-proof synthetic check](CONTRIBUTING.md#local-checks) with real galleries on external drives and measure review time with full-size originals. Compare results against independent reference edits. |

</details>

## Rust dependency roadmap

**Phases 13–16 are proposed experiments.** Use the [phase 8 traces](#phase-8-persistent-engine-and-profiling) to choose where Rust can save time or memory. Keep a working fallback for every format, camera and device until the replacement passes the same checks.

Use the [engineering references](#engineering-references) to select candidates and the [implementation guide](docs/rust-performance.md) to find the functions to change, the first patch to try and the tests to run for each experiment.

| Phase | First experiment | Effort | Decision metric |
| --- | --- | --- | --- |
| [13 · Metadata](#phase-13-native-metadata-and-media-inspection) | Read common photo and video headers without starting a helper for each file. | Medium | Time to browse a drive, metadata agreement and fallback rate. |
| [14 · Image processing](#phase-14-simd-image-processing-and-memory) | Fuse conversion and resize passes and reuse tile buffers. | Large | Time to sharp preview, bytes copied and peak memory. |
| [15 · RAW](#phase-15-native-raw-decoding-and-gpu-demosaicing) | Decode one documented DNG layout and demosaic it on CPU and GPU. | Very large | Time to first edit, colour accuracy and full-resolution export time. |
| [16 · AI](#phase-16-native-inference-and-hardware-kernels) | Compare one Rust inference path with the optimised phase 11 baseline. | Very large | Photos per second, missed keepers, search quality and peak device memory. |

For [referenced projects](#external-drives-and-migration), measure phase 13 metadata reads and phase 14 preview generation separately on HDD and SSD. Record bytes read from each source and bytes written to local cache. Reject changes that write to a referenced source or treat an offline original as deleted.

Start with the most expensive measured step. For example, if decoding accounts for 30% of elapsed time, a 10× faster decoder would speed up the whole job by about **1.37×** if everything else stayed the same. Report both numbers using the [benchmark protocol](#benchmark-protocol).

### Phase 13. Native metadata and media inspection

[How to implement metadata inspection](docs/rust-performance.md#13-metadata-inspection)

- [ ] Measure external process starts, bytes read and time per file in [desktop library scans](crates/desktop/kehpt/src/library/scan.rs) and [Studio indexing](services/studio/src/media/index.rs). Compare a Rust reader with batching existing helper calls.
- [ ] Extend [Kehpt’s existing RAW metadata reader](crates/desktop/kehpt/src/photo/raw_exif.rs) for missing fields. Start with bounded EXIF, IPTC and XMP reads and common MP4 and MOV headers. Preserve time zones, orientation, timecode, frame-rate fractions and GPS opt-in.
- [ ] Cache verified results by source identity and parser version. Invalidate changed files. Use FFprobe or ExifTool where needed and flag unavailable fields. Keep FFmpeg for decoding and frame-accurate export checks.

**Proposed target.** Reduce elapsed time for a 10,000-file mixed scan by at least 20% against the better of the per-file and batched helper baselines. Match all required reference fields on supported inputs and route every unsupported fixture through the fallback.

**Acceptance test.** Scan 10,000 mixed files from local and removable storage, then rescan after changing one folder. Compare required fields against reference outputs. Include truncated files, variable-rate clips, disconnected drives and missing helpers. Verify that a cancelled scan preserves the previous catalogue and that disabling location indexing keeps coordinates out of the index.

### Phase 14. SIMD image processing and memory

[How to optimise the preview resizer](docs/rust-performance.md#14-preview-resizing)

- [ ] Use the [preview resize tests](CONTRIBUTING.md#local-checks) to profile JPEG decoding, orientation, colour conversion, resizing and thumbnail encoding separately. Start with [the current Rust resizer](crates/desktop/kehpt/src/photo/preview.rs) as the reference.
- [ ] Compare scalar Rust, ARM NEON and x86 AVX2 for the most expensive loops. Detect CPU support at runtime. Fuse compatible passes, reuse scratch buffers and measure the cost of transferring pixels to the phase 9 renderer.
- [ ] Track allocations and peak live buffers for a full export. A 60 MP image needs about 120 MB as a 16-bit sensor mosaic and 720 MB as floating-point RGB. Benchmark processing strips or tiles against materialising several full-frame intermediates.

**Proposed target.** Reduce time to the first sharp preview by at least 20% and peak live buffer bytes by at least 25% on the 64 MP case versus the current Rust path. Require pixel equality for lossless changes and enforce the declared tolerance for approximate filters.

**Acceptance test.** Render landscape and portrait images at 24, 48, 60 and 64 MP, including odd widths and small tiles. Compare every output pixel with the reference for lossless changes. Set tolerances before testing approximate filters and check highlights, transparent edges, seams and colour profiles. Repeat the phase 12 editing and export workload with SIMD disabled.

### Phase 15. Native RAW decoding and GPU demosaicing

[How to add a DNG decoder](docs/rust-performance.md#15-bayer-dng-decoding)

- [ ] Build a small decoder interface alongside [LibRaw](crates/desktop/kehpt/src/photo.rs). Select by camera, sensor pattern, compression and bit depth. Begin with uncompressed, single-plane Bayer DNG. Route unsupported layouts and camera-specific corrections to LibRaw before rendering.
- [ ] Keep the sensor mosaic compact through unpacking. Validate active area, black and white levels, orientation, white balance and colour matrices. Establish a CPU reference before prototyping GPU demosaicing with the phase 9 texture pipeline.
- [ ] Share the verified mosaic fixtures with [RAW denoising](#rc-15-camera-profiles-and-raw-denoising) and [Raw Details](#rc-16-raw-details-and-large-images). Disable both when measuring decoder accuracy and speed.
- [ ] Add compressed formats one camera family at a time. Record supported modes, decoder version and fallback reason. Preserve existing projects’ rendering choices and allow an immediate return to the reference path.

**Proposed target.** Reduce cold time to the first editable preview by at least 20% versus LibRaw on the supported Bayer DNG set. Match every reference mosaic sample and preserve framing. All unsupported modes must still open through the reference decoder where supported.

**Acceptance test.** Compare unpacked samples with known synthetic mosaics. Use the [RAW framing](docs/release-checklist.md#raw-framing) and [camera profile](docs/release-checklist.md#camera-profile-assessment) checks on public samples, then calibrated charts. Inspect fine detail, moiré, skin tones and clipped highlights at 1:1. Measure cold decode, first visible edit and final TIFF separately. Test unsupported compression, malformed inputs and GPU loss without modifying originals.

### Phase 16. Native inference and hardware kernels

[How to compare inference backends](docs/rust-performance.md#16-image-embeddings)

- [ ] Start with one image embedding model. Hold weights, preprocessing, precision and batch size constant while comparing a Rust implementation with the [phase 11](#phase-11-ai-and-catalogue-search) ONNX Runtime path. Measure model startup, transfers and inference separately.
- [ ] Profile preprocessing, layout conversions and normalisation before writing custom kernels. Test CPU and GPU paths across supported devices. Evaluate lower precision separately so its effect on speed and accuracy is clear.
- [ ] Extend successful experiments to face analysis and transcription only after comparing MediaPipe and whisper.cpp on the same fixtures. Keep model caches versioned, respect People opt-in and fall back on unsupported operators or limited device memory.

**Proposed target.** Improve sustained end-to-end embedding throughput by at least 20% at the same batch size and memory ceiling versus the phase 11 baseline. Preserve the search overlap and keeper thresholds, and allow no regression in labelled face false matches or word error rate on the fixed evaluation set.

**Acceptance test.** Compare [keeper recall](docs/LIGHTROOM.md#compare-keep-rates), [retrieval relevance and speech errors](NATIVE.md#measure-library-search-and-speech), and face false matches on appropriate labelled data. Test cold startup and sustained batches alongside interactive editing. Reject a faster path if it exceeds the agreed quality limits or changes manual decisions.

### When to replace a dependency

1. Record a reproducible bottleneck and compare the existing implementation, an improved integration and the proposed Rust path. Include distribution size, licence obligations and maintenance cost.
2. Keep SQLite as the authoritative catalogue while testing rebuildable Rust indexes. Keep rclone for provider access unless measurements isolate a local bottleneck. Evaluate video codec changes separately from faster media inspection.
3. Introduce specialised modules behind existing interfaces. Extract a shared crate when two workflows need the same code. Keep an explicit fallback and verify upgrades and rollback on macOS, Windows and Linux before changing a default.
4. Publish the results by workload and hardware. The [50× goal](#performance-targets) applies to specific measured operations. A successful experiment can also justify retaining an existing dependency.

## Rust migration

The Rust executable runs the full workflow from card import to proof return. Next compare rankings, face detection, colour and saved-edit output against reference shoots, then validate install and rollback on clean machines. Track the milestones and compatibility requirements in [RUST-01](docs/feature-coverage.md#4-full-rust-migration). Keep the Python reference until the supported workflows pass on all three desktop platforms without Python. Retain the maintained fallbacks for formats that still need them.

## Field checks after RC 12

The following tools are available in RC 12. The final column lists the remaining validation for each workflow.

| Milestone | Available to try | What still needs evidence |
| --- | --- | --- |
| Cull | **Review → Second Look** explains weak keepers, borderline misses and alternatives with better focus or fewer blink flags. Manual picks and protected brackets stay out. [Check saved picks](docs/LIGHTROOM.md#check-saved-picks) measures the two queues with decisions hidden. [Compare keep rates](docs/LIGHTROOM.md#compare-keep-rates) reports review effort and keeper recall across targets from one ranking. | Compare keeper recall, false alarms and review time with and without the queue on independently labelled shoots. Check preference learning on unseen events. |
| Develop | In **Local masks**, enable **Refine hair and soft edges with ViTMatte** before automatic selection. The two local workers run in sequence. A narrower trimap can preserve small foreground regions. [Inspect mask edges](docs/LIGHTROOM.md#inspect-mask-edges) at 1:1 using greyscale coverage or the edited photo against black and white. | Measure hair edges, spill and undo on labelled portraits. Check supported RAW colour, memory use and latency on each platform. |
| Library | Album searches use the membership index. Exact scoring reuses fixed-size buffers for FP16 and FP32. CI exercises 100k and 1M synthetic assets in memory and reopens a 100k catalogue on disk. [Stop a scan](NATIVE.md#stop-a-library-scan) while keeping the previous catalogue. [Verify a replacement drive](NATIVE.md#when-a-different-drive-uses-the-same-path) at the same path. [Review a shoot or drive move](NATIVE.md#move-a-shoot-or-reconnect-a-drive) with file counts and both locations. Kehpt rechecks the reviewed links before updating them. In **Reconnect → Shoot**, find renamed photos by checksum. | Check disk-backed cold starts, relevance and memory on real catalogues. Test recovery across disconnected drives and conflicting sidecars. |
| Processing | Exposure fusion and HDR use the reference near moving edges across tile boundaries. [Inspect alignment](docs/studio.md#inspect-alignment-before-export) for each pair and check full-resolution detail before saving. [Reopen saved merges](docs/studio.md#reopen-a-saved-merge) with verified originals. | Test handheld brackets, parallax and moving people. Check GPU output and fallback across physical adapters before expanding GPU coverage. |
| Film | The [shot timeline](docs/FILM.md#shot-timeline-on-main) shows overlaps and lets you [play your export range](docs/FILM.md#play-a-selected-range) with an [optional recording](docs/FILM.md#preview-a-recording). [Edit shot timing and tracks](docs/FILM.md#edit-shot-timing-and-tracks), play a draft and save a separate revision. [Camera frame rates](docs/FILM.md#camera-frame-rates-on-main) include 23.976, 29.97, 47.952 and 59.94 fps. | Check mixed-rate camera recordings with motion and compare sound against export on physical audio devices. |

### Reproduce the search check

The Linux workflow runs the same album and whole-library queries in memory and on disk. Each test checks that repeated queries return the same results, counts vector comparisons and catches full scans on the small album. It prints first, median and 95th percentile times in microseconds. The file test opens a fresh SQLite connection for each query type and reports open time separately. The operating system may still cache the file. Both tests exclude model startup and indexing time. Record hardware, storage and build profile with timing results.

```sh
for n in 100000 1000000; do
  KEHPT_BENCH_ASSETS="$n" cargo test --release --locked -p kehpt --bin kehpt models::seeded_catalogue_latency -- --ignored --exact --nocapture
done
KEHPT_BENCH_ASSETS=100000 cargo test --release --locked -p kehpt --bin kehpt models::seeded_catalogue_file_latency -- --ignored --exact --nocapture
```

### Reconnect renamed originals

Use **Verify Originals** before reorganising a shoot. For names that have already changed, go to **Reconnect → Shoot → Renamed photos inside this shoot**. Choose **Find Matches**, check every old and new path, then choose **Reconnect Matches**. A change to those matches invalidates the preview. The CLI equivalent is `kehpt relink-renamed SHOOT --dry-run` followed by `kehpt relink-renamed SHOOT --expect TOKEN` with the returned `planToken`.

Kehpt requires one matching file per missing original with the same extension and recorded SHA-256, inside the existing shoot. It rejects partial matches, ambiguous copies and broken RAW/JPEG pairs. It backs up the project database before updating paths together. It leaves photos and sidecars in place. For a whole-folder move, use the [original reconnect workflow](NATIVE.md#move-a-shoot-or-reconnect-a-drive).

### Engineering references

| Area | Ideas to evaluate |
| --- | --- |
| Interaction and scheduling | [Zed](https://github.com/zed-industries/zed) for low-latency input, [Rerun](https://github.com/rerun-io/rerun) for streaming data and [Blender](https://github.com/blender/blender) for dependency tracking. |
| Imaging | [libvips](https://github.com/libvips/libvips) for demand-driven tiles, [darktable](https://github.com/darktable-org/darktable) and [RawTherapee](https://github.com/RawTherapee/RawTherapee) for RAW pipeline design. |
| Rendering and memory | [wgpu](https://github.com/gfx-rs/wgpu), [fast_image_resize](https://github.com/Cykooz/fast_image_resize) and [mimalloc](https://github.com/microsoft/mimalloc) for measured GPU, SIMD and allocation experiments. |
| Inference and retrieval | [Candle](https://github.com/huggingface/candle) and [Burn](https://github.com/tracel-ai/burn) for Rust inference, [USearch](https://github.com/unum-cloud/usearch) and [Qdrant](https://github.com/qdrant/qdrant) for vector indexing. |
| RAW decoding and editing | [dnglab](https://github.com/dnglab/dnglab) and [rawloader](https://github.com/pedrocr/rawloader) for camera formats, [RapidRAW](https://github.com/CyberTimon/RapidRAW) for editor architecture. |
| Image and media processing | [zune-image](https://github.com/etemesi254/zune-image) for image codecs, [Symphonia](https://github.com/pdeljanov/Symphonia) for audio and container parsing, [rav1e](https://github.com/xiph/rav1e) for AV1 encoding. |
| Compute and indexing | [CubeCL](https://github.com/tracel-ai/cubecl) for portable compute kernels and [Tantivy](https://github.com/quickwit-oss/tantivy) for text search. |

Treat these projects as research references. Review [licences and redistribution terms](LICENSES-THIRD-PARTY.md#photography-workflow-references) before importing code, models or runtimes. For projects with incompatible licences, implement the workflow independently in Rust.

## Completed

### v0.1.1 — Core Culling Engine
- `CULL-01`, `CULL-03`, `CULL-04`, `EXP-01`: burst grouping, sharpness/exposure/blink/expression scoring, genre presets, XMP sidecars, browser review UI, MediaPipe FaceLandmarker + OpenCV fallback.

### v0.2.0 — Evaluation, Verified Delivery & Persistence
- Human review overrides preserved across re-culls; `kehpt eval`; `kehpt copy-picks` (SHA-256 verified, `Tier_A/B/C`); `kehpt stats` (`VIEW-06` partial); `~/.kehpt/config.json` & `KEHPT_*`; lightbox burst filmstrip; `KEHPT_FACE_BACKEND` CI/offline flag.

### v0.3.0 — Card Ingest, Sidecar Safety & Multi-Camera Sync
- `ING-01`: `kehpt import` (SHA-256 verified date folders, audit logs, `--backup`, `--list-cards`).
- `CULL-04`: `--time-offset CAMERA=SECONDS` and automatic re-clustering on setting changes.
- `EXP-01`: foreign `.xmp` sidecar protection (`--overwrite-sidecars` with `.kehpt-bak` verification).
- Maybe tier (`--maybe-margin`), `copy-picks --by-scene` / `--rename` / `--maybes` (`ALB-03` partial).

### v0.4.0 (2026-12-14) — Ratings, Insights & Learned Taste
- `CULL-07` (partial): star ratings (`0`–`5`), side-by-side burst survey mode (`S`), and minimum-star filter in `kehpt review` (`POST /api/rate/<id>`).
- `ING-01`: `kehpt import --rename` and `kehpt import --cull`.
- `ALB-03` / evaluation: `kehpt copy-picks --min-stars N` and `kehpt eval --min-stars N`.
- `CULL-02` / `CULL-03` / `PLAT-03`: OpenCV `< 5` cap + graceful cascade fallback warning; genre changes re-score from stored sub-scores; `Cmd+R` reload fix and the Kehpt name in the review and terminal interfaces.
- `CULL-08`: `kehpt insights` (`--apply`, `--reset`, `.kehpt_weights.json`) and Phase 2 learned taste model (`kehpt/taste.py`, `kehpt taste train/apply/status/predict/reset`, `kehpt cull --taste`, `corrections.embedding_json`, optional `onnxruntime` embedder).

## Release candidate 0.5.0rc1

The candidate adds TIFF, brush ratings, editor hand-off, optional visual grouping, a separate offline library and verified album gathering. Interactive and batch development, style learning and static proofs with checked favourites start the editing and delivery workflow. See [release gates](docs/release-checklist.md) before shipping.

## Desktop progress since RC 1

[Desktop RC 10](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.10) adds [selective desktop import](docs/studio.md#desktop-selection-in-rc-10) and [photo films](docs/FILM.md). See [NATIVE.md](NATIVE.md) for usage and limitations.

- **Desktop** previews your photos before culling, estimates the shortlist, keeps the active shoot across Review and Deliver, and offers a star filter for delivery. Reconnect guides you through a whole-folder move.
- **Import** shows transfer progress and can recheck a destination or backup after the card is disconnected. The [card assistant](NATIVE.md#card-suggestions) suggests destinations and a date layout from successful imports. The macOS menu bar offers to review newly mounted cards while Kehpt is running.
- **Cull** can [pair RAW and JPEG files](NATIVE.md#review-raw-and-jpeg-together) for one review decision and verified delivery of both originals.
- **Review and delivery** support [camera ICC import for RAW batches](NATIVE.md#apply-a-camera-icc-to-raw-delivery), optional creative variation detection and exposure bracket protection, synchronised detail comparison, explicit editor hand-off, searchable proofs and local print and digital quote requests.
- **Develop** supports adaptive colour learning, [held-out colour evaluation](NATIVE.md#measure-a-learned-style-on-held-out-photos), Camera Raw point curves, the LightCraft colour mixer and vibrance, [guided subject masks, brushes and gradients](NATIVE.md#adjust-part-of-a-photo-with-local-masks), [solid and patterned background selection](docs/release-checklist.md#subject-edge-checks), spot repair, burst repair tracking and solid-colour replacement of connected studio backgrounds.
- **Library** supports [desktop setup and batch indexing for local photo and speech search](NATIVE.md#set-up-photo-and-speech-search-in-desktop), opt-in places and people, saved filters, read-only rclone sessions and local SDR video previews with FFmpeg, including individual MTS, M2TS, DV and M2T clips. New video thumbnails account for non-square pixels.
- **Distribution** tests packaged upgrades and rollback from RC 1, RC 3, RC 4, RC 9, RC 10 and RC 11. The Linux package runs a [4,000-frame repeatability check](docs/release-checklist.md#repeatable-large-shoot-check). Linux browser checks exercise saved edits and video playback with generated media.

### Optional masks and video stabilisation

[Automatic masks](NATIVE.md#automatic-subject-masks-on-main) use optional BiRefNet Lite for selection and ViTMatte for edge refinement. Both run locally in the Rust editor. The [ten-composite check](docs/release-checklist.md#automatic-mask-checks-on-main) shows lower average edge error after refinement, with substantial residual error in a busy scene. Real-hair validation and performance on target hardware remain open.

[Gyro roll](NATIVE.md#gyro-roll-on-main) corrects brief roll jitter in short SDR clips using a Gyroflow log. Set timing manually or match motion to a log that started up to two seconds early. On main, optional clock drift matching checks the beginning, middle and end. [Three-axis correction](NATIVE.md#correct-pitch-and-yaw) adds pitch and yaw for rectilinear footage with a known horizontal field of view. [Gyroflow lens profiles](NATIVE.md#use-a-gyroflow-lens-profile) let you correct calibrated OpenCV Standard and Fisheye footage before stabilisation. Three-axis exports use a faster perspective transform for eligible clips up to 512 frames on supported FFmpeg builds. [Synthetic video tests](docs/release-checklist.md#camera-video-checks) cover constant and variable frame timing. Camera validation is pending.
