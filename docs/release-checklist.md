# Kehpt desktop RC 12 and Python reference release checks

Treat this revision as a candidate for evaluation on backed-up material. A normal source push runs tests. The desktop publication workflow uses a separate commit with a verified release manifest.

The [RC 12 build and tests](https://github.com/a45674567/kehpt/actions/runs/53217561207) add the RC 11 installers to the existing baselines. The two-photo test starts with a manual edit in RC 11 and a second photo with a [Lightroom XMP correction](LIGHTROOM.md#correct-lens-distortion). RC 12 must keep the first edit and import the second. Roll back and reinstall. Check both ratings, saved corrections and unchanged DNG, XMP and Kehpt sidecar bytes.

A separate Linux trial stopped a selective import after the X3F and CR2 reached the destination. The card held the three public X3F, CR2 and NEF files in separate folders, each with a generated XMP and a hidden Greycard companion. Resuming the saved plan reused two originals. After moving both destination folders and taking the card offline, all 18 file checks passed. The trial saved two versions per photo and restored the archive to an empty directory. All 12 original and companion files matched byte for byte, including the three Kehpt sidecars. All six versions retained their ratings, settings, snapshots and history. The trial used temporary storage and a forced process stop. Repeat on removable drives to check physical disconnects.

The [RC 11 build and tests](https://github.com/a45674567/kehpt/actions/runs/53213361309) cover the [native folder workspace](LIGHTROOM.md), Lightroom Classic migration fixtures, video lens correction and five distribution packages. The installer trials use RC 1, RC 3, RC 4, RC 9 and RC 10 as baselines on macOS, Windows and Ubuntu. Use [the rollback instructions](../NATIVE.md#upgrade-or-restore-the-desktop-app) and test private folder projects separately from classic shoot databases.

The [RC 10 build and tests](https://github.com/a45674567/kehpt/actions/runs/52493196917) cover all five packages. The installed engine develops a generated RAW into a photo film, verifies the project and renders a frame on upgrade and reinstall. The RC 9 proof test requires successful delivery without an override. RC 1, RC 3 and RC 4 require acknowledgement of older proofs.

The [RC 9 build and tests](https://github.com/a45674567/kehpt/actions/runs/51025224197) cover the five desktop and container downloads. Use the [photo workflow](GREYCARD.md) to check mask-specific scopes, snapshot recall and selective sidecar recovery.

A separate Linux check ran the engines extracted from the verified RC 8 and RC 9 Debian packages. The generated DNG project retained its rating, adjustments, album, tag and proof return through upgrade, rollback and reinstall. The delivered JPEG had the same SHA-256 in all four phases. This covers the existing RC 8 recipe. Keep a backup before opening new mask fields in older versions. Use `KEHPT_UPGRADE_BASELINE=rc8` for this baseline.

The [RC 8 build and tests](https://github.com/a45674567/kehpt/actions/runs/49700452805) cover the desktop packages, Fedora 44 AppImage startup and the [Docker image](docker.md). Run `bash packaging/docker/package.sh` after staging the Linux package. This exercises a generated DNG and JPEGs with read-only source media, a verified backup, both XMP naming styles, a retry, gallery generation and a loopback review server. For a separate upgrade test with the RC 7 and RC 8 Linux packages, use `KEHPT_UPGRADE_BASELINE=rc7`.

The [RC 7 installer checks](https://github.com/a45674567/kehpt/actions/runs/49545756398) passed on all three platforms. On Linux the extracted RC 6 and RC 7 packages also passed a separate upgrade, rollback and reinstall test on a generated project. The check covers ratings, edits, catalogue labels, proof returns and rendered output. Use `KEHPT_UPGRADE_BASELINE=rc6` for this baseline.

The [RC 6 installer checks](https://github.com/a45674567/kehpt/actions/runs/49534844234) passed on all three platforms. A separate Linux check used the engines extracted from RC 5 and RC 6 packages in sequence. The same generated project retained its rating, saved edits, album and tag through upgrade, rollback and reinstall. The four-frame chart rendered with a mean absolute RGB difference of zero at each transition. This checks the sample project and does not establish compatibility for every catalogue or camera.

## Studio and Library checks in RC 6

Desktop RC 6 includes the [seven-phase update](studio.md). Before packaging, run the regular workspace tests, Clippy, browser checks and installed suites below. The synthetic Bayer test verifies that more than 256 distinct green levels reach the float TIFF through the packaged decoder. The Studio tests cover existing-file protection, cancellation, embedded processing details, HDR headroom and detail pixels at an odd crop origin.

With a compute adapter available, run the following additional test. Record whether the driver uses hardware or software.

```sh
cargo test --release --locked --workspace --test studio -- --include-ignored
```

With a trusted ONNX Runtime in `ORT_DYLIB_PATH` and the verified restoration weights installed by `kehpt setup --enhance`, run the model trial separately.

```sh
cargo test --release --locked --workspace --bin kehpt enhance::tests -- --include-ignored
```

Local Linux checks exercised the WGSL finishing pass on Mesa software Vulkan, including an odd-sized image across a stripe boundary. The AI models reduced error on a synthetic noisy flat field. The compiled CLI compacted a copy of the [public search trial](#offline-library-trials) catalogue. All 135 reference ranks matched the earlier run on 27 photos, with 102 first results and 135 in the top five. This measures compatibility on a small sample. Before a stable release, check physical GPU drivers, large libraries, moving subjects, tiled textures, fine detail and print output on representative photography.

## Enhancement qualification

Use the [Enhance task queue](../ROADMAP.md#tasks-after-rc-13) and [test plan](../ROADMAP.md#denoise-raw-details-and-super-resolution). The [existing engine tests](../crates/desktop/kehpt/src/enhance/tests.rs) exercise RGB inference, geometry, blending and preview alignment. Run the following first without model downloads. Run the separate model trial above only with trusted dependencies.

```sh
cargo test --release --locked --workspace --bin kehpt -- enhance::tests::
```

Record each result by task ID, build, camera mode, model checksum, preprocessing, provider and hardware. Use public or synthetic images with documented rights. Set numerical tolerances before comparing candidates. Mark a missing fixture, backend or measurement explicitly. Keep proposed checks below open until the corresponding feature is available.

| Check | Procedure and evidence |
| --- | --- |
| R14-06 · Preview | Time 100 warm 512 × 512 crops per model from input to displayed pixels. Target p95 ≤1 s. Report cold start separately. Pan across joins and switch versions mid-render. Compare with the same export region. Zero strength must reproduce the unprocessed or Lanczos3 reference exactly. |
| R14-07 and R14-08 · Fidelity | Use paired clean and noisy captures, controlled downsampling, text, faces and fabrics. Report residual noise, texture retention, PSNR and SSIM on aligned pairs. Inspect equal-size prints and crops blind. Reject new lettering, halos or visible seams. |
| R15-04, R15-05 and R16-05 · RAW | Hold out exposures and camera modes. Check CFA alignment, black and white levels, highlights and colour. Compare denoise only, detail only, both and neither. A phone checkpoint passing its own fixture cannot qualify a different camera. Verify explicit fallback on unsupported inputs. |
| R16-06 · Resources | First verify the current 48 MP enlargement limit. For the streaming candidate test 61 and 100 MP sources at 2×. Compare CPU and accelerated outputs at edge tiles. Record peak RAM, VRAM, disk usage and whole-file time. Force device loss, full disk and cancellation. Leave no incomplete result in the project. |
| R17-05 and R18-03 · Recovery | Repeat the [100-photo interruption trial](../ROADMAP.md#rc-17-batch-enhancement-and-recovery) in both storage modes and on the installed build. Hash sources before and after. Check every stack, recipe, profile, metadata policy and conflict. Remove the model and reopen offline. Verify that completed masters open and ordinary edits remain usable. |

Review the code, weights and dataset terms separately. Verify the download digest and notices on clean installs. Reject a changed graph before inference. Publish the tested camera and provider list, maximum dimensions and unresolved limitations. Keep unqualified optional models off by default.

## Cached preview baseline

For [phase 8](../ROADMAP.md#phase-8-persistent-engine-and-profiling), use the RC 11 Linux x86-64 release engine with a fresh temporary home, a copy of the public CR2 from the [mixed camera trial](#mixed-camera-and-pairing-trials) and two threads each for Rayon and OpenMP. Set the linear settings to `{}` and warm the cache once at 0 EV. Send 100 consecutive requests to `kehpt project detail FOLDER --edge 1600`, each in a new process. Supply the relative path, a null source and exposure from −2.00 to +1.96 in 0.04 EV steps. Measure launch through receipt of the full result. Start the next request only after the previous result arrives.

On a two-vCPU Linux workspace with temporary memory storage, the warm series took 500 ms at the median and 1,119 ms at the 95th percentile. The 1,600 × 1,067 linear cache file occupied 20,486,472 bytes and its modification time stayed fixed. The 100 processes returned 512,161,200 bytes through stdout. All 100 renders were distinct and the repeated 0 EV render matched the warm-up. This measures the command path under a specific workload. The desktop can skip intermediate updates. Measure queue delay, histogram, texture upload and presentation separately before setting a frame-time target.

## R13-04 and R13-05 linked originals

Run `cargo test --locked -p kehpt --test portable -- references::` and `cargo test --locked -p kehpt-desktop -- darkroom::welcome::`. The [linked migration fixtures](../crates/desktop/kehpt/tests/portable/references.rs) use synthetic SQLite catalogs and JPEGs. Check both storage modes. A plan for a verified copy must never authorise a link. A linked checkpoint must never resume as a copy.

- Compare the original and companion bytes, filenames and modification times before and after opening, rating, previewing, culling and exporting. Verify that the linked project contains neither full original. Check the imported presets, missing list, virtual copy, same-named photos and an unsaved conflict.
- Migrate the same closed catalog into a linked project and a verified copy. Compare the conversion review, missing entries, presets, collections and complete versions except file timestamps. Require byte-identical detail previews and exported JPEGs for each version.
- Move the reference index directory out of the project. Even with an identical original at the virtual path, opening, previewing, saving, relinking and exporting to a source folder must fail. Remove the extra file, restore the index and retry in the same worker. Compare saved edits and the source inventory with the originals.
- Disconnect one root. Confirm that an offline rating persists and that output fails without creating a JPEG. Substitute another photo with the same name, redirect a directory through a link, tamper with the index and try a nested destination. Each unsafe operation must stop.
- Move the project to a different folder. It should show offline entries until a reviewed refresh approves the locations on this computer. Move a drive, add a file to the catalog, change a rating and refresh twice. Compare the local and incoming versions. Repeat with an incomplete checkpoint.
- Run `references::warm_worker_revalidates_linked_index_drive_and_local_approval` with the portable tests. After a valid preview, remove approval, disconnect the root and modify one byte of the index in turn. Each request must fail, even with the original in memory. Restore the files and check both roots against the expected images.
- In Library, choose **Offline photos** and filter by rating. Check that virtual copies retain their own stars. Only missing or corrupt edit files should count as unreadable. Reconnect the same drive and choose **Reload project**. After the last drive returns the offline source should disappear and the grid should show all photos.
- On a Linux virtual display with a debug build, moving one of two synthetic roots out of reach before opening the project showed four offline originals. The filter showed four of eight photos with their ratings. After restoring the directory and reloading, all eight entries returned and the offline notice cleared.

- Run the [desktop workflow](LIGHTROOM.md#keep-originals-on-existing-drives) on a physical read-only drive and an SSD. Monitor filesystem writes, simulate disconnection during installation of the checkpoint, and repeat after moving to a second machine. Include a Windows junction and a case-insensitive macOS volume. Directory inventories on a temporary filesystem cannot detect every transient write or qualify physical disconnection behaviour.

### Linked export and interrupted migration checks

On Linux tmpfs, a debug build migrated a synthetic closed catalog with 256 JPEGs and one virtual copy. For each storage mode, enable `KEHPT_IMPORT_PROGRESS=1`, stop the test process with SIGKILL when **Verifying photographs** reports 64 completed files and check that the checkpoint is incomplete. Run a new preflight with `--resume` in the same mode, then write using the new plan. Both runs verified 64 prior entries and reopened with 256 sidecars, 257 unique versions and no damaged entries. The linked folder contained zero original JPEGs. The catalog and original hashes and modification times matched before and after.

For the read comparison, create a 64 × 64 JPEG padded to 8 MiB, migrate it as a linked pick and use Linux `strace -f -e trace=read,pread64 -P ORIGINAL` on each command. Sum successful bytes returned from the original only. Repeat with and without the duplicate pre-render hash check. Keep the project metadata checks enabled in both builds.

| Command | Before | After |
| --- | ---: | ---: |
| Single JPEG export | 32 MiB + 8 KiB | 24 MiB + 8 KiB |
| Delivery preflight | 16 MiB | 8 MiB |
| Delivery with the reviewed plan | 48 MiB + 8 KiB | 32 MiB + 8 KiB |

The four output JPEGs were byte-identical. These counts measure application reads. Physical disk traffic and elapsed time depend on caching, the source format and the drive.

### Linked batch delivery

Use the [linked project tests](../crates/desktop/kehpt/tests/portable/references.rs). Hold a reviewed selection on stdin after Kehpt opens the write lock. Change the approved location to a drive containing the same original with the same timestamp, so the proposed output is now inside a source folder. Check that the command stops without publishing. Restore approval and compare the ordered batch with individual JPEG exports, including a virtual copy.

For the timing check, create a linked catalog of 1,000 synthetic 32 × 24 JPEGs on two roots with the same 500 basenames and different colours. Select the first 30 pairs in alternating root order. Run `kehpt project deliver PROJECT OUTPUT --selection` with the ordered rows on stdin, then repeat with `--write --expect PLAN`. Use three fresh destinations. Repeat with `--resumable` on both commands. Measure each process separately through exit. The write command includes its own checks.

| Median time in ms, three runs | `5413e3f` | Shared map |
| --- | ---: | ---: |
| Check | 2,294 | 476 |
| Write | 4,686 | 694 |
| Check with resume enabled | 5,437 | 3,781 |
| Write with resume enabled | 7,669 | 3,617 |

These Linux debug runs used two vCPUs and tmpfs. The 211,011-byte index was parsed once per command with the shared map. Each original lookup still rechecked the index bytes and drive approvals. All 12 ordered sets of JPEGs matched byte for byte. The small files highlight catalog costs. Repeat with full-size RAWs and physical drives to estimate delivery times for a shoot.

With progress enabled, append one space to the temporary index after JPEG 15 in a resumable batch. The command stopped, removed the staging directory and published no delivery. Restoring the original index and checking the saved batch recovered 15 verified JPEGs. The resumed set of 60 matched the uninterrupted output.

### Linked preview requests

Run the [linked reopen check](#reopen-a-large-edited-folder) with the preview engine set. After the five warm reopens it measures the first worker request, 30 exposure changes and 30 photo switches. The desktop alternates between roots with matching filenames and distinct colours. The test checks the returned pixels, fails on a second launch or fallback, and reports worker timings separately from Library reopen, decoding full-size RAWs and displaying a frame.

Each worker keeps a sorted table of 40-byte records. Each record holds an original’s identity and root number. The worker also retains the approved root locations and up to 4 MiB of verified index bytes. On every request, recheck local approval and compare the entire index including its end. For larger files, stream the index through SHA-256 instead of retaining a copy. Keep checking the requested original before using its pixels.

Run `cargo test --locked -p kehpt --test portable -- references::`. Change a byte beyond the first 64 KiB while preserving the timestamp and length. Try a truncated index, an extra trailing space and another original’s digest. Require rejection in the same worker, then verify recovery. Move an approved drive through a reviewed refresh that preserves the index and confirm that the worker uses the new path.

**Local worker comparison against `b81e631`.** Linux debug build, two-vCPU quota, tmpfs, 10,000 generated 32 × 24 JPEGs split equally between two roots. The 2,110,011-byte index was on the same volume. Send the first frame at edge 96, then 30 exposure steps from +1/30 to +1 EV. Switch 30 times, alternating roots and advancing the zero-based filename number by 37 starting at 1. Time from writing the request to receiving all RGB bytes. Use one process per series. Keep its first request separate.

| Worker measurement, ms | Previous build, one series | Updated build, five series in order |
| --- | ---: | --- |
| First request | 388 | 373, 349, 325, 340, 342 |
| Warm exposure median | 49.44 | 4.21, 3.29, 2.83, 3.34, 2.55 |
| Warm exposure p95 | 61.98 | 8.03, 5.33, 5.54, 6.20, 5.46 |
| Photo switch median | 326.87 | 5.72, 3.85, 4.64, 4.19, 4.56 |
| Photo switch p95 | 411.96 | 8.71, 5.87, 8.18, 6.97, 7.05 |

All five 61-frame RGB checksums matched the previous build. Peak worker memory was 42,108 KiB before and 41,956–42,416 KiB after. The first request still reads and validates the full project index. Use the CI run for release-mode timings and the separate display checks for 64 MP editing latency.

**Index size checks.** With 17,000 originals and a 3,587,011-byte index, four switches took 6.38 ms at the median. A separate 8,000-photo fixture used filenames extended by 165 ASCII characters. Its 4,328,011-byte index required streaming verification. Four switches took 135.92 ms at the median while Clippy was also running. Appending a space blocked the next frame and restoring the file allowed the same worker to recover. These short debug runs exercise both verification paths. Measure the cost of larger indexes again in a release build on physical storage.

## Reopen a large edited folder

Build the desktop and engine in release mode. Set `KEHPT_TEST_PREVIEW_ENGINE` to the absolute path of the engine binary. Run `cargo test --locked --release -p kehpt-desktop -- darkroom::reopen::reopen_ten_thousand_with_saved_edits --ignored --exact --nocapture`. Linux CI runs this test with temporary preferences. The fixture writes 10,000 copies of a tiny synthetic JPEG with individual ratings, keywords, saved adjustments, history and 1,000 virtual copies.

The test opens the folder once, then measures five warm reopens. It includes launching the engine, reading all sidecars, transferring and parsing JSON, rebuilding the Library search index and preparing the selection. Each pass checks the version count, virtual copy settings and a search by unique keyword. Record all five times and the machine details. Keep thumbnail decoding, display time and any referenced-drive tests separate. The folder stays authoritative and no persistent index is assumed.

**R13-06 result.** The [Ubuntu 24.04 release run at 7ea79e4](https://github.com/a45674567/kehpt/actions/runs/53224223802/job/164821867495) opened the synthetic folder in 238.745 ms on its initial pass. The five warm reopens took 250.345, 222.996, 224.285, 229.936 and 216.943 ms in order. All five were below the 2 s limit. The median was 224.285 ms. All 11,000 versions, the alternate settings, rating and unique lookup checks passed on each run. This test used local photo copies on a hosted runner. CPU, RAM and drive model were unrecorded. Repeat with referenced originals and on named hardware before qualifying either configuration for release.

**R13-06 linked workflow.** With the same engine variable set, run `cargo test --locked --release -p kehpt-desktop -- darkroom::reopen::reopen_referenced_lightroom_project --ignored --exact --nocapture`. This separate test builds a closed SQLite catalog and uses the normal check and approved migration commands. The two roots reuse the same 5,000 basenames. Each of the 10,000 originals has a keyword, rating and exposure edit. Every tenth photo also has a virtual copy. The first load and five warm reopens check both roots, offline status, translated edits, virtual copies and a unique keyword search. Record the maximum alongside the median. Setup and migration time are excluded. The debug fixture uses only 100 originals. Both directories are on a single temporary volume. Repeat with physical drives before claiming the 2 s target.

**R13-06 linked result.** The [Ubuntu 24.04 release run at 115c93e](https://github.com/a45674567/kehpt/actions/runs/53230806024/job/164843189676) used four logical Xeon 6975P-C CPUs, 15.3 GiB RAM and ext4. Each fixture retained 10,000 photos and 1,000 virtual copies. The unique search, rating and alternate checks passed on every open. Both linked roots resolved without warnings.

| Fixture | First open | Five warm reopens in order, ms | Warm median | Warm maximum |
| --- | ---: | --- | ---: | ---: |
| Copied folder | 255 ms | 266, 244, 246, 246, 251 | 246 ms | 266 ms |
| Linked Lightroom catalog | 301 ms | 324, 312, 308, 302, 308 | 308 ms | 324 ms |

All ten warm opens took less than 2 s. These fixtures use different edit data on a single filesystem. They do not isolate the cost of referencing. Migration, thumbnail decoding, display latency and disconnected drives are outside this measurement.

## R13-07 workspace checks

Run `cargo test --locked -p kehpt-desktop -- darkroom::sidebars darkroom::adjustments darkroom::panels`. The Linux debug run exercises the native egui layout at 100%, 125%, 150% and 200% in light, dark and increased contrast. The Cull test alternates 640 × 480 and 3840 × 2160 logical points 20 times at each scale. Check that the inspector returns within two points, a manually closed panel stays closed and there are no pending edits. The divider test uses both keyboard directions, a pointer drag, a double-click reset and a new settings load. The adjustment tests check the hit area, painted thumb at both ends, arrow steps, double-click reset and unchanged imported fractions.

Resize the filmstrip with its top edge. Shorten the window until the strip has to shrink, then restore the window. Check the chosen height returns. Deliberately resize in the shorter window and check that the new height wins. The automated test repeats 20 cycles at each of the four scales. On a Linux virtual display, three round trips from 1,220 × 800 to 640 × 480 restored the photo and filmstrip pixel for pixel. A fourth trip after dragging the divider up 24 px preserved the new height. The trace recorded no edits or extra Fit requests.

In Develop at 640 × 480 and 1,220 × 800, scroll the inspector through its full range. The scrollbar should stay to the right of the histogram percentages, Reset button and slider values. Check again with the pointer over the scrollbar.

Repeat the [workspace checks](../ROADMAP.md#rc-13-resizable-sidebars-and-compact-sliders) on installed builds. Drag slowly through the threshold with both panels open. Watch for flicker and clipped labels, switch modules, restart the app and try **Window → Reset Workspace**. Confirm the layout stays on this computer when opening the project elsewhere. Record the monitor and scale for each run. The headless tests cover layout and input only.

## Persistent preview checks

**R13-01 preliminary display check.** On Debian 13 x86-64, a Xeon Platinum 8573C with a two-CPU quota, 8 GiB memory limit, tmpfs and software OpenGL drove a 1400 × 940 Xvfb display. Each Linux release build opened the same synthetic 8,000 × 8,000 greyscale TIFF in Linear Fit at edge 1,600. After the initial image appeared, XTest moved the held exposure slider 19 pixels right and back twice at three-second intervals. A monotonic clock measured the time from sending each move to the first changed sample across four interior photo pixels. The version test clicked a −1.5 EV alternate after a separate drag. Times include polling delay.

| One trial, ms | Out | Back | Repeat out | Repeat back | First change on version switch |
| --- | ---: | ---: | ---: | ---: | ---: |
| RC 12 | 1798 | 2176 | 60 | 70 | 123 |
| 80f0a71 | 847 | 562 | 74 | 44 | 180 |
| 80f0a71 with worker disabled | 1165 | 969 | 121 | 107 | 143 |

The candidate logged one worker launch and six resident replies. Across the six warm Fit traces, median queue time was 0.26 ms, rendering 152 ms, histogram stage 321 ms and texture submission 12 ms. The repeated positions can reuse textures. First change on a version switch can be a temporary preview.

The first input loop missed the one-second deadline for 240 motions. Exclude that sweep.

**R13-01 follow-up display check.** On the same virtual display, split the XTest sender and XGetImage sampler across two connections. In the 1,220 × 800 window, sample five interior pixels in one scanline every 2 ms during steps and every 4 ms during sweeps, plus scheduling delay. Hold the mouse button and move alternately right and left of centre, increasing the distance from 1 to 50 pixels. Wait for the first changed sample and another 25 ms before each move. In each run the first two one-pixel moves showed no change in 12 s. The table reports the 98 visible changes separately. Repeated adjustment values can hit the texture cache.

| Release build, one warm sequence | Changed / sent | Median change | Slowest change | Version switch first / last change |
| --- | ---: | ---: | ---: | ---: |
| RC 12 (`f0a8099`) | 98 / 100 | 1,759 ms | 3,102 ms | 177 / 2,147 ms |
| `80f0a71` | 98 / 100 | 589 ms | 1,129 ms | 173 / 896 ms |
| `80f0a71` with worker disabled | 98 / 100 | 1,091 ms | 2,045 ms | 188 / 1,046 ms |

The worker launched once. All 67 subsequent requests reused the decoded base. Median render time was 145 ms with the worker and 615 ms without. Median scope time was 308 ms and 388 ms respectively. These builds predate the scope optimisation and the frame marker.

For the separate 62-pixel sweep, send 240 motions at 1/240 s intervals. RC 12 required a fresh session after the step sampler exited. Its final motion went out at 996 ms. No change appeared during the first second. The first two changes appeared at 1,690 and 3,008 ms. With the worker disabled the last motion went out at 996 ms and two changes appeared in the first second, including a reversal in brightness. With the worker enabled, the last motion was late at 1,027 ms. Exclude that sweep from the rate comparison.

**R13-01 captured frames.** The [Linux build at b72ae4e](https://github.com/a45674567/kehpt/actions/runs/53230149877/job/164841097885) includes the frame marker. Use the same setup and alternate distances of 2 to 51 pixels to avoid the two unresponsive moves. The updated controls have different geometry, so these pointer distances do not establish equal EV increments. Record elapsed time from XTest motion to a changed photo sample, with the marker and sample read together. Use nearest rank for p95.

| Build | Visible changes | Median | p95 | Worst |
| --- | ---: | ---: | ---: | ---: |
| RC 12 (`f0a8099`) | 100 / 100 | 1,395 ms | 2,066 ms | 2,425 ms |
| `b72ae4e` | 100 / 100 | 565 ms | 850 ms | 1,127 ms |
| `b72ae4e` with worker disabled | 100 / 100 | 821 ms | 1,092 ms | 1,260 ms |
| `115c93e` with scope optimisation | 100 / 100 | 485 ms | 682 ms | 844 ms |
| [`36adac4`](https://github.com/a45674567/kehpt/actions/runs/53233856165/job/164853042764) with the ordering fix | 100 / 100 | 512 ms | 765 ms | 1,105 ms |
| [`f4ead8f`](https://github.com/a45674567/kehpt/actions/runs/53234425557/job/164854908325) with `KEHPT_SYNC_SCOPES=1` | 100 / 100 | 468 ms | 678 ms | 994 ms |
| `f4ead8f` showing Fit before the scopes finish | 100 / 100 | 332 ms | 559 ms | 1,026 ms |

On RC 12 the sampler measured changed pixels only. In the drag, two changes appeared in the first second, followed by a reversal in brightness and a final change at 3,243 ms. Version switching showed changes at 169 and 1,428 ms. RC 12 has no frame IDs to attribute these changes to edits.

On `b72ae4e` all 100 first changes matched the requested revision and version with an exact texture. The first input, revision 5, reached request 6 and worker 2. Frame 7 held the prior pixels. Frame 8 drew texture 4 at 495 ms from the application's input event. The external sampler saw the change at 575 ms from pointer motion. The two clocks have different start points. Over all steps, 62 new renders took a median 662 ms to appear. The 38 texture hits took 113 ms. The entire session used one launch and 68 resident replies.

In the `b72ae4e` drag after returning to centre, all 240 motions went out by 996 ms. The app observed ten edit revisions. Eight were superseded before an exact paint. Two sets of pixels changed in the first second. At 640 ms frame 344 showed an earlier adjustment. At 896 ms frame 350 matched the current revision. The final adjustment appeared at 1,859 ms. Clicking the alternate version showed its approximate preview at 199 ms and the correct Fit texture at 795 ms. No held or interim frame counts as an exact match.

With the worker disabled on `b72ae4e`, all 100 first changes matched the requested edits. A sweep sent 240 motions in 999.65 ms. Of 11 revisions, nine were superseded. Frame 349 at 852 ms matched the current revision, then frame 356 at 1,102 ms showed a darker, older result before the final frame at 1,987 ms. Version switching showed the alternate at 165 ms and the exact texture at 1,144 ms.

**R13-02 display retest.** On [115c93e](https://github.com/a45674567/kehpt/actions/runs/53230806024/job/164843189676), all 100 steps matched, with 62 new renders and 38 texture hits. Across 68 warm replies in the session, median scope time fell from 304 to 198 ms. Median render time also varied from 139 to 124 ms. These single runs do not isolate the scope change. The alternate preview appeared at 173 ms and its exact texture at 724 ms.

The 240 motions finished at 996 ms. Eight of ten revisions were superseded. The two visible changes in the first second included one exact match at 902 ms. At 1,016 ms the preview went backwards. Request 343 for an earlier revision finished after the cached hit at frame 350. Frame 353 displayed its darker texture 68 as a placeholder. Frame 358 matched the final edit at 1,687 ms.

**Regression check for `69dcd7d`.** Run `cached_adjustment_cannot_be_replaced_by_an_older_slider_reply`. The test holds an older response until a newer cache hit, then delivers it during a filmstrip repaint. With both transports, require the newer placeholder and histogram to survive.
**Ordering retest.** The last three runs each matched all 100 edits and versions, with 62 new renders, 38 texture hits, one worker launch and 68 resident replies across the session. No sampled photo pixel went backwards during any of the three increasing exposure sweeps, including the wait after the last motion. The pointer remained down for four seconds in total. The 240 motions cover 62 pixels, so they include repeated positions.

| Build | Last motion | Revisions superseded / received | Photo changes in first second | Exact final drag image | Version switch first / exact |
| --- | ---: | ---: | ---: | ---: | ---: |
| `36adac4` | 996 ms | 10 / 12 | 2 | 1,675 ms | 200 / 662 ms |
| `f4ead8f` with synchronous scopes | 1,007 ms | 10 / 12 | Excluded, late input | 1,539 ms | 217 / 592 ms |
| `f4ead8f` default | 996 ms | 8 / 10 | 2 | 1,740 ms | 215 / 540 ms |

With the default in `f4ead8f`, 65 requests published a texture early. The two changes at 495 and 906 ms were an interim texture and a current match respectively. The same build with synchronous scopes published none early. Early publication improved the 100-step median and p95 in this pair, but the worst step still exceeded one second.

Keep R13-01 and R13-02 open. Repeat using the [benchmark protocol](../ROADMAP.md#benchmark-protocol). These single synthetic sequences fall short of the 100 ms and 30 fps goals and cannot establish physical display latency or 64 MP camera RAW performance.

**R13-02 isolated scope measurement.** Compare the [Fit scope code](../kehpt-native/src/darkroom/scopes.rs) with `e8867b5` on the Debian workspace described above. Compile both measurement functions together with Rust 1.100.1 at optimisation level 3. Time 12 calls per implementation, alternating which runs first. Pass each input and result through `std::hint::black_box`. The candidate folds byte counts after the pixel loop and calculates waveform columns once per image. It still measures every pixel.

| Generated 1,600 × 1,600 RGB input | Previous median | Candidate median |
| --- | ---: | ---: |
| Stepped grey ramp | 93.45 ms | 71.08 ms |
| Colour ramps with noise | 88.84 ms | 72.47 ms |
| RGB noise | 103.00 ms | 82.58 ms |
| Clipped red and green, noisy blue | 86.37 ms | 71.57 ms |

The four comparisons matched every histogram bin, endpoint count, clipping map and plot density byte. The measurements exclude rendering, transfer, texture creation and visible presentation. Repeat the full display test before drawing conclusions about slider latency.

**R13-02 linear preview encoding.** Compare the [sRGB encoder](../crates/desktop/kehpt/src/project/linear/encoding.rs) with [the previous version](https://github.com/a45674567/kehpt/blob/8a3c1a1/crates/desktop/kehpt/src/project/linear/encoding.rs). On Linux with a Xeon Platinum 8573C and a two-CPU quota, use a single thread, `rustc -O` and square linear RGB buffers in RAM. Apply the same gains before encoding each channel. Warm both tables once, then alternate order for 32 pairs. The following medians include multiplication and conversion only.

| Input | 800 px previous | 800 px new | 1,600 px previous | 1,600 px new |
| --- | ---: | ---: | ---: | ---: |
| Repeating ramp | 11.37 ms | 6.72 ms | 47.05 ms | 30.87 ms |
| Squared uniform noise | 13.09 ms | 7.58 ms | 59.35 ms | 32.28 ms |
| Bright noise with clipping | 27.23 ms | 7.85 ms | 104.06 ms | 30.62 ms |
| Near black | 12.71 ms | 8.30 ms | 48.86 ms | 32.84 ms |

All 256 timed pairs matched byte for byte. The shared CPU produced outliers. At 1,600 px, bright noise p95 rose from 214.13 to 248.24 ms even as its median fell. Run `cargo test --locked -p kehpt --bin kehpt project::linear::encoding` to check every rounding transition, both ends of every interval and all 65,536 normalised 16-bit samples. Measure overall latency and frame rate separately on the display.

**R13-02 compact sRGB table.** Repeat the encoding comparison against [15c7eae](https://github.com/a45674567/kehpt/blob/15c7eae/crates/desktop/kehpt/src/project/linear/encoding.rs). Each of the 1,665 entries now stores the lower byte value and a rounding bias in one 32-bit word. The table occupies 6,660 bytes, down from 13,320 on x86-64. Use the same machine, compiler settings and 32 alternating pairs per input as above. The table gives median milliseconds for each of two runs, before → after.

| Input | 800 px run 1 | 800 px run 2 | 1,600 px run 1 | 1,600 px run 2 |
| --- | ---: | ---: | ---: | ---: |
| Repeating ramp | 5.77 → 4.30 | 6.63 → 4.87 | 25.95 → 19.37 | 29.83 → 22.02 |
| Squared uniform noise | 5.79 → 4.12 | 9.54 → 6.84 | 26.09 → 20.08 | 28.34 → 21.33 |
| Bright noise with clipping | 5.49 → 4.39 | 6.78 → 4.84 | 25.81 → 19.49 | 25.59 → 19.34 |
| Near black | 6.17 → 3.89 | 6.16 → 4.06 | 26.40 → 19.65 | 29.36 → 22.83 |

All 512 timed pairs matched byte for byte. In run 1, 1,600 px p95 increased on the ramp (33.54 → 34.03 ms) and bright noise (29.11 → 29.88 ms). Other p95 values decreased. The first prototype slowed down near black. Clamping directly to the start of the black interval fixed that regression. Run the encoding tests above with `--release` to compare all 109,051,905 representable single-precision inputs from 2⁻¹³ through 1 with the reference rounding transitions. These measurements exclude RAW decoding, transfer and presentation.

**R13-02 first draft.** Switching a resident 1,600 px Fit image to a smaller drag preview requires one area-weighted reduction. To isolate that step, compare the [serial reducer](https://github.com/a45674567/kehpt/blob/86673db/crates/desktop/kehpt/src/project/linear/draft.rs) with the parallel row implementation. Generate linear RGB values including highlights above 1.0. Alternate the order over nine timed pairs after one warm-up. This Linux trial used an optimised Rust harness with local debug dependencies, two Rayon threads and the same CPU quota as the encoding check. These are median preparation times. They exclude decoding, adjustment and display.

| Source dimensions | Fit dimensions | Serial to 800 px | Parallel to 800 px |
| --- | --- | ---: | ---: |
| 8,000 × 8,000 | 1,600 × 1,600 | 59.17 ms | 32.92 ms |
| 6,048 × 4,024 | 1,600 × 1,065 | 24.04 ms | 12.49 ms |
| 4,024 × 6,048 | 1,065 × 1,600 | 23.88 ms | 21.18 ms |
| 4,001 × 3,003 | 1,600 × 1,201 | 31.49 ms | 20.99 ms |
| 1,591 × 1,538 | 1,591 × 1,538 | 33.25 ms | 21.55 ms |

Every output matched the serial float samples at 768, 800 and 1,536 px. Two diagnostic cases regressed. The 1,536 px square median rose from 112 to 138 ms, and the 768 px portrait median from 29 to 33 ms. Keep 800 px as the user-facing reduced size. Repeat the release worker comparison before judging the effect on interactive latency.

**R13-03 recovery.** The desktop test `late_worker_reply_cannot_restore_a_cancelled_texture_or_histogram` delivers the old frame last after switching versions. Check that the old texture and histogram never enter the cache. In the real process test, open the generated JPEG and use the returned source stamp. Replace it at the same path with a different JPEG and repeat the edit. Require rejection without fallback for both a wrong digest and a replaced source. Restore the original bytes, reopen for an updated stamp and reapply the unsaved settings. Kill the worker and require exactly one CLI retry with the same unsaved adjustments. Compare both that result and the next worker frame byte for byte with the last correct frame. No project sidecar should appear.

**R13-03 in-flight version switch.** With `KEHPT_TEST_PREVIEW_ENGINE` set to the matching engine and `KEHPT_PREVIEW_TRACE=1`, run `cargo test --locked -p kehpt-desktop -- pictures::worker::tests:: --include-ignored --test-threads=1 --nocapture`. Switch to another edited copy during launch, move the linear disk cache away and require two different exposure results without a restart or disk cache rebuild. A different path, changed stamp, different source digest, change of rendering pipeline or different film negative must interrupt the old request. Selection changes always invalidate the old reply.

A Linux debug desktop check used a 2,400 × 2,400 synthetic TIFF and a second version at −1.5 EV. The initial Fit worker request decoded the photo. While the next exposure edit was rendering, XTest clicked the alternate version. The second reply arrived after selection and was discarded before texture upload. The third request used the same resident image. A scanline capture confirmed the alternate version's exact frame and changed photo samples. The trace recorded one launch, one original decode and two resident replies in the Fit worker. This checks ordering only. Thumbnails run separately.

**R13-02 engine comparison.** The [Ubuntu 24.04 release run at 80f0a71](https://github.com/a45674567/kehpt/actions/runs/53222916697/job/164817639195) used runner image 20261129.29.1. All 100 warm 1,600 × 1,600 previews of the 64 MP synthetic TIFF matched byte for byte. Each response contained 7,680,012 bytes including the frame header.

| Same build, one series | Median | p95 | Slowest |
| --- | ---: | ---: | ---: |
| New CLI process per edit | 62.304 ms | 63.896 ms | 67.631 ms |
| Worker with resident image | 14.091 ms | 14.777 ms | 18.123 ms |

The run did not record the CPU model, RAM or storage type. Repeat on named hardware. This comparison ends at receipt of the frame. Use the separate R13-01 display check above for preliminary timing. Continuous drag rate and the 64 MP RAW target remain open.

Build both Rust executables into the same release directory. Run `cargo test --locked --release -p kehpt --test portable -- preview_worker::` for source replacement, invalid input, negative conversion, virtual copies and 100 exposure changes after removing the disk cache. Run `cargo test --locked --release -p kehpt-desktop -- pictures::worker` for request cancellation and truncated responses. For the ignored process recovery test, point `KEHPT_TEST_PREVIEW_ENGINE` at the absolute path to the matching engine and add `--include-ignored`.

Run `cargo test --locked --release -p kehpt --test portable -- preview_worker::compare_cached_exposure_paths --ignored --exact --nocapture` for the Linux CI trial. After warm-up it alternates the order of the worker and CLI for each of 100 exposure adjustments on a synthetic 8,000 × 8,000 TIFF, checks every output byte and reports median, p95 and maximum command time. The debug build uses a smaller smoke fixture.

A separate Linux check used the [public CR2 from the RC 12 baseline](#cached-preview-baseline). After one warm-up, the test moved the linear disk cache out of reach and changed version IDs halfway through the 100 requests. All 100 responses came from a resident base in one process and matched the published RC 12 frame hashes. This was a correctness check with a debug build. Real 64 MP RAW and screen presentation measurements remain open.

For a desktop comparison, set `KEHPT_PREVIEW_TRACE=1` when launching the app from a terminal. Open a backed-up folder, select a photo, enable Linear colour and adjust exposure in Fit. The local standard error stream reports process starts, resident hits, frame bytes, queue time, render round trip, histogram time and texture submission in microseconds. These measurements exclude display presentation. Repeat with `KEHPT_DISABLE_PREVIEW_WORKER=1` to exercise the single-command path. Unset both variables after testing.

**R13-02 scope scheduling.** Repeat with `KEHPT_SYNC_SCOPES=1` and again without it. The default can publish a Fit texture before its histogram, waveform and clipping mask finish on the same render thread. The trace marks these requests `early=true`. Match `fit` to `paint` by texture ID even if the paint was logged first. Check that empty scopes refill without further input. Return to a cached version, switch photos during measurement and evict a texture. No late result may paint another frame's readings or revive an evicted entry. Include a clipping-warning run. The image alone can be ready while warnings are still loading. Unset the variable when done.

Run `overlapping_scopes_are_bounded_and_can_finish_in_reverse_order` with the desktop tests. Pending measurements count toward the three live render slots. Each adjusted Fit image can appear as soon as its pixels are ready, even if an earlier plot is still loading. Match late readings by edit, size and texture identity. Wait for the final plot before comparing screen captures.

**Overlap check on a Linux virtual display.** With `KEHPT_DRAG_EDGE=800`, capture the initial Fit view, two distinct exposure changes, the released Fit view and another version. On a synthetic 2,400 × 2,400 TIFF in a debug build all five textures appeared ahead of their measurements. The two draft measurements finished before the first Fit measurement. After release the histogram filled in with no further input and no change to the visible photo. Compared with synchronous scopes in the same build, both the released and alternate views matched pixel for pixel across the 532 × 532 photo and 269 × 112 histogram areas. This checks ordering and correctness. Measure throughput separately in release mode.

**Draft histogram cost.** In the 800 px drag mode with Histogram selected, measure every RGB and luma sample and both endpoints. Omit the spatial plots and clipping mask until a spatial scope or clipping overlay is requested. On release, use the same rule for the full Fit preview. Run `histogram_only_matches_every_channel` and `histogram_drags_skip_hidden_plots`. Warm a direct 800 px Compare view before a drag and check that the histogram follows the drag image even though both have the same dimensions.

On the Linux virtual display, hold Exposure and use Shift+H to cycle through Waveform, RGB Parade and Vectorscope. Return with H. In the debug run on the synthetic 2,400 × 2,400 TIFF, one extra 800 px request supplied the three plots. The 532 × 532 photo stayed pixel-identical throughout and the 269 × 112 histogram matched on return. The trace showed one edit, one worker launch, three resident replies and 1,600 px on release.

Isolated Rust measurements on 800 × 800 RGB buffers used the same four patterns and alternating order as the Fit scope comparison above. The median of 12 calls per path dropped from 18.66 to 5.18 ms on stepped grey, 17.15 to 3.79 ms on colour ramps, 20.16 to 3.42 ms on noise and 18.80 to 4.32 ms on clipped samples. Every bin, pixel count and endpoint count matched. These timings exclude rendering, transfer and display.

### Fit histogram and clipping checks

Start with Histogram selected and clipping off. Look for `edge=1600` and `spatial=false` on the first `fit` line. Check the full photo and histogram after the readings arrive. Press **J** to show clipping. The first request for clipping or a spatial scope on that edit can trigger one more render. Look for `spatial=true` and a resident worker hit. The full reading replaces the histogram-only cache entry. Run `histogram_fit_joins_full_measurements` to check cache accounting and the filmstrip joining a pending request.

Turn clipping off. Cycle through Waveform, RGB Parade and Vectorscope with **Shift+H** and return with **H**. Check for zero additional renders of that edit. Change versions and repeat, this time opening Waveform first. Compare photo and histogram pixels separately. Do not include the frame marker in the photo sample.

**Local display check.** On the Linux virtual display with shared previews enabled, a 2,400 × 2,400 synthetic TIFF with two exposure versions used one worker and three resident hits across four requests. Clipping changed 36,820 pixels in the 532 × 532 photo area and none in the histogram. With clipping off, every captured scope switch preserved the photo pixels. Both versions returned to their respective original 269 × 112 histogram images. This debug run checks correctness only.

**Isolated measurement.** On the Xeon Platinum 8573C with a two-CPU quota, compile the histogram code with `rustc -O`. Warm both paths, alternate which runs first for 12 pairs per 1,600 × 1,600 RGB buffer and compare the counts, every bin and both endpoints. All matched. Median times in milliseconds exclude rendering, texture submission and display.

| Input | All plots and clipping | Histogram only |
| --- | ---: | ---: |
| Stepped grey ramp | 75.30 | 18.48 |
| Colour ramps with noise | 77.41 | 17.27 |
| RGB noise | 68.75 | 16.45 |
| Clipped red and green, noisy blue | 64.09 | 14.16 |

### Compare preview transport costs

Run the [standalone experiment](../test_data/image/preview_transport.rs) on Linux x86-64. The program starts one child per trial and uses anonymous memory for synthetic frames. It runs outside the application and the Cargo test harness.

```sh
trial="$(mktemp -d)"
rustc --edition 2021 -O test_data/image/preview_transport.rs -o "$trial/transport"
"$trial/transport"
```

Time one request through receipt of an owned RGB buffer. Use a 256-byte payload, the 12-byte request header and the 21-byte reply header. Compare the normal pipe, a request for a 1 MiB pipe and a shared slot with control messages over the pipe. Check the reported pipe capacities because the kernel may decline an increase. The shared slot still copies the frame twice, once from the producer and once into the consumer’s reusable buffer. A single outstanding request prevents overwriting a frame before the reader finishes.

**Local comparison.** On Linux x86-64 with a two-vCPU quota on a Xeon Platinum 8573C, run the three modes in order and then in reverse. Discard ten warm-ups per trial. The table gives median / p95 in milliseconds for each set of 100 measured frames. All 1,800 measured replies matched the expected headers and pixels.

| RGB size | Mode | First pass | Reverse pass |
| --- | --- | ---: | ---: |
| 800 × 600 | 64 KiB pipe | 7.36 / 18.73 | 5.52 / 10.98 |
| 800 × 600 | 1 MiB pipe | 2.14 / 4.59 | 11.86 / 17.62 |
| 800 × 600 | Shared slot | 0.70 / 2.57 | 0.56 / 2.55 |
| 1,600 × 1,200 | 64 KiB pipe | 16.17 / 48.52 | 27.62 / 50.59 |
| 1,600 × 1,200 | 1 MiB pipe | 8.38 / 39.67 | 5.99 / 11.20 |
| 1,600 × 1,200 | Shared slot | 2.10 / 4.27 | 1.99 / 3.61 |
| 1,600 × 1,600 | 64 KiB pipe | 35.50 / 51.90 | 29.10 / 46.65 |
| 1,600 × 1,600 | 1 MiB pipe | 10.26 / 15.81 | 11.66 / 19.86 |
| 1,600 × 1,600 | Shared slot | 2.79 / 5.53 | 2.73 / 4.60 |

The experiment excludes worker startup, rendering, histogram calculation, texture upload and presentation. Larger pipes gave mixed results at 800 px.

#### Linux desktop trial

Start a development build with `KEHPT_SHARED_PREVIEW=1 KEHPT_PREVIEW_TRACE=1`. Check for `shared=true` in the transfer records for completed Fit and drag previews. Restart without `KEHPT_SHARED_PREVIEW` to return to pipes. The trial leaves provisional camera images, GPU base uploads, exports and other platforms on their usual paths.

Each worker offers a single anonymous memory file over its private request socket. The file has a fixed length of 7,680,016 bytes. The worker writes the pixels and a 16-byte ticket and dimensions record before announcing the frame. The desktop checks the size seals, ticket and dimensions, then copies the pixels into its own buffer before requesting another edit. The application uses positional reads and writes. The standalone experiment above uses memory mapping.

If setup or a write fails, check for `shared=false` and a normal inline frame. A mismatched marker or missing handle after an announced transfer must retire the worker. Repeat the recovery check with both transports. A changed original must still be rejected.

```sh
cargo build --release --locked -p kehpt
export KEHPT_TEST_PREVIEW_ENGINE="$PWD/target/release/kehpt"
cargo test --release --locked -p kehpt-desktop -- darkroom::pictures::worker::tests:: --ignored --test-threads=1
KEHPT_SHARED_PREVIEW=1 cargo test --release --locked -p kehpt-desktop -- darkroom::pictures::worker:: --ignored --test-threads=1 --nocapture
```

The paired test starts two real workers with a synthetic square JPEG. It alternates request order, checks every RGB byte and requires resident hits after the first request. It also forces the descriptor offer to fail on the inline worker. For each size, exclude one warm-up and report median and p95 for 31 exposure changes per worker in release mode. Repeat the 64 MP RAW display trace before changing the default. These round trips include rendering but exclude texture upload and presentation.

**R13-02 worker comparison.** The [Ubuntu 24.04 release build at afa5117](https://github.com/a45674567/kehpt/actions/runs/53268947320/job/164964816265) ran on a Xeon Platinum 8573C with four logical CPUs and 16 GB of memory. All 62 timed pairs matched byte for byte. Each row reports milliseconds for one resident edit.

| Square JPEG | Pipe median / p95 | Shared buffer median / p95 |
| --- | ---: | ---: |
| 1,600 px | 11.034 / 12.751 | 8.583 / 9.717 |
| 800 px | 2.793 / 4.131 | 2.002 / 2.370 |

### Read the worker trace

With `KEHPT_PREVIEW_TRACE=1`, join `queue worker=N` to `startup`, `preview`, `stages` and `transfer` lines with `id=N` in the same session. A new project can restart numbering. The desktop drains diagnostics separately from RGB data, so records can arrive out of order. The normal worker protocol is unchanged. A cancelled frame may have no timing record. Only successful renders emit `stages`.

- `startup ready_us` runs from launching a worker to receiving its ready signal, including scheduling the reader. Count process starts with `launched=true`.
- `verify_us` covers request parsing, location and original checks. `lookup_us` includes recipe and mask loading, resident lookup and any disk cache read and validation. Use `resident=true` for an in-memory hit. A disk hit reports `disk_hit=true` and `decoded=false`. Count original decodes with `decoded=true`, even when a tiny frame takes less than a microsecond.
- `decode_us` includes conversion to the working colour space and any negative inversion. `resize_us` measures reduction to the base size. `store_us` covers cache encoding and publication. `prepare_us` includes unpacking a display JPEG and checking the source again. `draft_us` is the extra reduction on the first use of a drag size.
- `adjust_us` covers the remaining image operations and final source checks. `send_us` measures the worker writing and flushing the frame. `transfer read_us` measures the desktop reading the frame after the status header. With pipes the two times can overlap. With `shared=true` the worker finishes writing pixels before the desktop receives the header. Compare `worker_us` across transports to include both sides.
- A `transfer` with `reused=true` read an entire valid reply into a previous desktop allocation. This is independent of a resident image hit. The spare can hold at most 7,680,012 bytes. With overlapping scopes it may still be in use. Run `completed_frames_share_one_bounded_spare` and `reject_stale_truncated_and_oversized` to check bounds and old pixel isolation. With synchronous scopes, verify reuse on two drags, release and a version switch. Compare both the displayed photo and histogram to a run without reuse.
- Keep `texture_submit_us` separate from display latency. It includes colour buffer conversion and submitting the texture to egui. This is not a GPU completion timestamp. Use the frame marker to measure visible changes.

Run `cargo test --locked -p kehpt --test portable -- preview_worker::trace_distinguishes` for linear and display previews with cold, disk and resident bases. Run `cargo test --locked -p kehpt-desktop -- pictures::trace` to check the marker and the diagnostic filter. Tracing is local and off by default.

### Exercise the packaged RAW decoder

From the repository root on Linux, generate a 128,001,024-byte uncompressed Bayer DNG in a fresh folder. Omitting `--64mp` creates the small installer fixture instead.

```sh
trial=$(mktemp -d)
mkdir "$trial/photos"
rustc --edition 2021 -O test_data/image/fixture.rs -o "$trial/fixture"
"$trial/fixture" "$trial/photos/ramp.dng" --64mp
sha256sum "$trial/photos/ramp.dng"
```

Expect `1d9968bd8519bcffdcfd5a672dad079f4d2419eac351056625cf513b056732fe`. Open the folder in a build with LibRaw. Use Linear colour and create a virtual copy at −1.5 EV. Return to the original at zero exposure, reopen the folder and run the 100-step Fit trial above. Measure first open separately. This generated 8,000 × 8,000 image exercises demosaicing and version switching. Also repeat on camera files with embedded previews.

**Sensor reduction experiment.** Only use the generated 64 MP file with the checksum above. The [standalone benchmark](../test_data/image/sensor_preview.rs) assumes the fixture’s exact strip layout and fixed colour response. It does not run in the application.

```sh
rustc --edition 2021 -O test_data/image/sensor_preview.rs -o "$trial/sensor-preview"
"$trial/sensor-preview" "$trial/photos/ramp.dng"
```

Compare the centre RGGB samples from each 10 × 10 block with a full average per colour across the same block. Both produce 800 × 800 RGB pixels without allocating a full-resolution RGB image. Record the first pass separately, then the median and p95 of 20 repeats. Timing includes reads and conversion. It excludes file verification, camera calibration, adjustments, transfer and display. The largest channel difference compares the two approximations. Neither serves as the reference for colour accuracy.

On the two-CPU Linux test host, with the fixture on tmpfs and compilation idle, the centre method took 216 ms on its first pass and a median 17 ms across 20 repeats (p95 21 ms). Averaging took 505 ms on its first pass and a median 92 ms across 20 repeats (p95 124 ms). These are first passes per algorithm in the same process, with centre sampling first. The two outputs differed by up to 61 levels out of 255 on the synthetic steps. Prefer averaging for the next quality trial. Compare storage and full input-to-display times separately.

Before using a reduced sensor preview in the app, measure a real camera file against the full LibRaw development, including edges, fine patterns, highlight clipping, white balance, orientation and active area. Keep unsupported layouts on the existing decoder. Preserve source verification and limit any provisional result to display. Use the full development for detail, masks, final measurements and export.

With cold caches, inspect concurrent `project preview` processes for the two versions. In `f4ead8f` both requested the same 300 px size at the same time as the 1,600 px worker loaded. The desktop test `virtual_copies_wait_for_a_shared_thumbnail_base_only_while_it_is_loading` now requires the second same-size request to wait for the first, including a failure. Other photos and Fit can still start. Verify each version gets its own rendered thumbnail. Cache reuse depends on compatible base settings.

**R13-01 synthetic DNG result.** On the same Linux virtual display, the [`f4ead8f` package](https://github.com/a45674567/kehpt/actions/runs/53234425557/job/164854908325) took 75.79 s for the first worker response with an uncached Fit base and 1.51 s on reopening. These are command times. An earlier attempt with a 36 s warm-up window timed out. The thumbnail cache had already been populated, so this is not a clean first-open measurement.

On the warm reopen, the first visible sample matched the requested edit and version on all 100 steps. Median latency was 409 ms, p95 was 807 ms and the worst step took 1,208 ms. There were 62 new renders and 38 texture hits. The session recorded one worker launch and 68 resident replies. Exclude the earlier sequence with concurrent build activity and a late final drag input.

All 240 motions went out by 997 ms. The app received nine drag revisions and superseded eight. One interim change appeared in the first second, at 508 ms. Subsequent samples increased in brightness through the exact final change at 1,720 ms. The alternate version appeared at 201 ms and matched at 516 ms. Both the 100 ms and 30 fps requirements remain unmet on this fixture. These results precede the thumbnail scheduling change.

### Compare exposure drag sizes

In [Preview settings](LIGHTROOM.md#choose-preview-settings), turn on **Use a smaller preview while dragging Exposure**. Save, restart and confirm two 800 px updates while dragging in Develop Fit. Cancel a settings change, then verify **Defaults** restores the normal size when saved. The option must not change the project recipe. Check that an 800 px drag texture never satisfies a direct 800 px Compare request. Repeat with clipping enabled and at 1:1.

For automated comparisons, use `KEHPT_DRAG_EDGE=1600` for the baseline, `=800` for the preference and `=768` or `=1536` for the other experiments. These values override the preference for that process. Only pointer changes to Exposure in Develop Fit qualify. The active filmstrip and canvas share the request. A previous full Fit hit takes priority. Keep clipping off. Release the pointer and require a 1,600 px request or full Fit cache hit for the same edit. Switch versions during the drag and check both the scope and the filmstrip. Clear the variable after the trial.

Linear Fit cache entries now store the source dimensions with the reduced pixels. The first use rebuilds old 1,600 px linear cache entries. Other sizes keep their existing cache format. Each draft pixel weights the overlapping source area of each Fit pixel. For aligned boundaries, reducing from 1,600 to 800 px combines complete cells. A boundary through a cell still requires an approximation. Test both orientations on cold and warm opens with `preview_worker::drag_uses_original_dimensions`, and compare colour edges at three exposures with `preview_worker::aligned_linear_draft`. The display-referred JPEG path uses its own thumbnail filter.

- Run `cargo test --locked --release -p kehpt --test portable -- preview_worker::compare_drag_exposure_sizes --ignored --exact --nocapture`. The Linux job sends 100 exposure changes per size on an 8,000 × 8,000 TIFF. Debug builds use a 1,800 × 90 strip. Record the first response separately, then the median, p95 and maximum of warm frames. These times end when the client receives the frame.
- A draft comes from the resident Fit image before applying the adjustments. Only one smaller base may be retained. Expect small differences from reducing the original directly. Compare zero-exposure mean and worst absolute byte error against direct reductions. Require the released Fit result to match the normal command byte for byte. Repeat with texture, colour and clipping fixtures before choosing a different default.
- In the display trace, `exact=true` means a match at the requested `edge`. Count a matching draft as a first update only. Require `edge=1600` and `exact=true` for the settled image. Include the time from release. Track new decodes, process launches, GPU uploads and high-water memory separately.

**800 px preference check.** In a Linux debug build on a virtual display, save at 640 × 480 and restart without an environment override. On a synthetic 2,400 × 2,400 TIFF, the visible frame marker and five pixel samples confirmed two distinct 800 px edits, then 1,600 px on release and on the alternate version. The trace recorded one process launch, one decode and four resident replies. Saving Defaults restored the full size. Across the separate 100-change strip test, the 800 px zero-exposure frame matched direct reduction exactly and the settled frame matched the regular Fit command. These checks establish behaviour on those fixtures only.

**Earlier 768 and 1,536 px debug smoke test.** On the Debian virtual display, both sizes showed the requested two exposure changes on the synthetic 64 MP TIFF, returned to 1,600 px on pointer release and showed the alternate version at 1,600 px. Each session logged one launch and four resident replies. The separate 1,800 × 90 strip test compared 100 adjustments at each size. Both settled results matched the normal command byte for byte. At zero exposure, the mean absolute errors against direct reduction were 0.019 and 0.056 on a 0–255 scale, with maximum errors of 1 and 2 respectively. These debug checks cover behaviour only. Keep the reduced sizes opt-in pending release measurements and RAW review.

**[Ubuntu 24.04 release trial at `f9c1638`](https://github.com/a45674567/kehpt/actions/runs/53235482553/job/164858351614).** Each row covers 100 warm worker replies for the synthetic 64 MP TIFF. Preparation is the first request at a smaller size. Settlement is a separate request at 1,600 px. All times end at the client pipe.

| Edge | Prepare | Median | p95 | Worst | Settle | Mean / worst byte difference at 0 EV |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 768 px | 15.614 ms | 3.178 ms | 3.388 ms | 4.402 ms | 16.773 ms | 0.324 / 144 |
| 1,536 px | 47.857 ms | 12.851 ms | 13.365 ms | 16.943 ms | 13.996 ms | 0.381 / 209 |
| 1,600 px | — | 14.218 ms | 15.338 ms | 17.398 ms | — | 0 / 0 |

Both settled frames matched the normal renderer byte for byte. The full-size worker matched all 100 CLI outputs. A smaller base reduced warm response time, but the largest differences from direct reductions were substantial on this stepped pattern. Keep both sizes opt-in pending visual checks on detailed photos.

**[Ubuntu 24.04 weighted reduction at `8534d9b`](https://github.com/a45674567/kehpt/actions/runs/53241810593/job/164878610541).** Same generated TIFF and 100 warm replies per size. Compare within this run because runner speed varies. The 800 px trial used about one quarter of the full Fit frame bytes and had the lowest maximum pixel error of the three reduced previews.

| Edge | Prepare | Median | p95 | Worst | Settle | Mean / worst byte difference at 0 EV |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 768 px | 15.754 ms | 2.605 ms | 2.797 ms | 3.606 ms | 14.173 ms | 0.130 / 112 |
| 800 px | 10.191 ms | 2.835 ms | 2.963 ms | 3.025 ms | 13.617 ms | <0.001 / 1 |
| 1,536 px | 42.850 ms | 10.500 ms | 10.821 ms | 11.376 ms | 11.634 ms | 0.277 / 174 |
| 1,600 px | — | 11.431 ms | 12.064 ms | 14.650 ms | — | 0 / 0 |

All three settled Fit frames matched the ordinary command exactly. The comparison test now requires at most one byte level of error for the aligned 800 px reduction of this pattern at zero exposure. That limit does not apply to arbitrary dimensions or photos. The times exclude desktop processing and display. Keep the option off by default pending camera RAW and on-screen checks.

**R13-02 packaged display comparison.** Run the DNG trial above in `f9c1638` on the Debian virtual display. Use a warm disk cache and a fresh session per row. The sampler saw all 100 requested edits and versions at the selected size in each run. These are times to a changed image, including presentation and sampling delay.

| Held exposure setting | Median | p95 | Worst | Changes in first second | Superseded / received | Alternate first / exact |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 768 px | 163 ms | 279 ms | 306 ms | 7 | 13 / 14 | 222 / 463 ms |
| 1,536 px | 422 ms | 917 ms | 1,094 ms | 2 | 7 / 8 | 242 / 536 ms |
| 1,600 px default | 415 ms | 812 ms | 1,095 ms | 2 | 6 / 8 | 181 / 439 ms |

Each sweep sent 240 pointer motions by 997 ms. Count only changed photo samples, including interim images. All seven changes during the first second at 768 px were interim. The requested draft matched at 1,144 ms. At 1,536 px it matched at 1,947 ms. The default matched the final adjustment at 1,343 ms. Both smaller sizes returned to an exact 1,600 px frame after release and before switching versions. This trial did not sample the interval from release to refinement. The alternate thumbnail and exact version had the same five sampled values, so the second switch time uses the frame marker.

Each session used one worker launch, with 74, 69 and 67 resident replies respectively. In these single runs, only 768 px improved the 100-step p95 over the default. No setting met either drag target. Retest on a hardware display with detailed camera files before changing the default.

### Time the release of the Exposure slider

In Develop Fit with clipping off, drag Exposure, pause and release. With `KEHPT_PREVIEW_TRACE=1`, join `release` and `settled` by revision. The `release_to_paint_us` interval starts when the app processes pointer-up and ends at submission of the exact 1,600 px frame. An exact full frame already drawn while held reports `already_drawn=true` and zero. A superseded or closed revision that never settled reports `unsettled`. The original `input_to_paint_us` starts at the edit and includes any pause. Measure presentation separately with the [screen marker](#match-a-fit-frame-to-a-screen-capture).

**R13-01 final motion and release in one pass.** Use the Linux display fixture at an 800 px drag edge. Hold Exposure at the warm-up position until the draft is confirmed. Deliver the final motion to x=1089 and the button release together before the next UI pass. Require one new edit and one release with that edit's revision. The 1,600 px CPU frame must settle that same revision. Check the five samples and switch to the alternate version. An earlier draft or previously drawn full-size image cannot settle the new revision.

On the private Xvfb display, pause only the test desktop while injecting both events and resume it immediately afterwards. With the 61767bc engine, the f1549a8 debug desktop reported release for revision 5, superseded it with revision 9 and never reported settlement. After processing the inspector first, input, release and settlement all reported revision 9. All five samples matched the release build after settlement and after switching versions. This deliberately paused run checks event order only.

**R13-02 camera preview.** Open an uncached RAW with an embedded JPEG in Develop Fit. For an eligible file, look for the “Quick preview” badge and spinner before the processed photo arrives. The provisional frame must never populate scopes, accept local edits, count as a settled frame or appear in a comparison. Change versions during loading and check that the badge and old photo disappear. Repeat with a cached base, an active crop, rotated edit, mask, retouch, negative conversion and a file with no suitable JPEG. Each should skip the camera view. The installed [synthetic portrait DNG test](../crates/desktop/kehpt/tests/installed/camera_preview.rs) checks the provisional and final messages, orientation, cache reuse, crop exclusion and unchanged original on each packaging platform.

On a Linux virtual display with software rendering, the debug desktop and packaged LibRaw 0.22 showed the blue embedded JPEG 2.84 s after pressing Develop, followed by the exact Fit frame at 15.30 s. The synthetic 1,800 × 1,640 DNG used a deliberately different grey sensor image so accidental reuse would be visible. This single functional check does not establish release performance. The 64 MP fixture below has no embedded JPEG.

**FlashRaw trial for missing previews.** Set `KEHPT_FLASHRAW_PREVIEW=1` in the environment before starting the desktop, together with `KEHPT_PREVIEW_TRACE=1`. Open an eligible uncached Bayer RAW without a suitable embedded JPEG. Look for `flashraw preview=true` with elapsed microseconds and a temporary “Quick preview” badge. The frame is half-size sRGB reduced to at most 800 px on the long edge. Camera white balance, brightness and detail may change when the actual edit appears. An embedded JPEG still takes precedence. With no flag, missing previews wait for LibRaw.

Require matching orientation and framing. Skip input above 192 MiB, a sensor over 80 million samples or 16,000 px on either side, inset crops, non-Bayer layouts and incomplete decodes. The provisional photo must never enter the image cache. Check a portrait and landscape image, a malformed file, source replacement and a disconnected drive. Run `cargo test --locked -p kehpt --test installed -- camera_preview:: --ignored` against the packaged LibRaw extension. Compare the same original in separate empty test homes with the flag on and off. All final frame bytes must agree, including a warm worker and a new process using the disk cache.

Measure time to the first provisional photo and time to the final edit separately. This experiment does extra work on a cache miss and may delay final development. Keep it off by default until tested on physical cameras and drives.

**64 MP decoder trial.** Use the uncompressed 8,000 × 8,000 Bayer DNG from `test_data/image/fixture.rs` on tmpfs. The Linux workspace had a two-CPU quota. A standalone release harness used two Rayon threads and the packaged LibRaw 0.22.0 from `a908fa0`. For each operation, start timing before `std::fs::read`, open a new decoder on that buffer and stop before freeing the result. Run two sessions, each with one warm-up round followed by five timed rounds. Reverse the operation order each round. All times below are milliseconds across the ten measured rounds.

| Operation | Median file read | Median including read | Worst including read |
| --- | ---: | ---: | ---: |
| LibRaw open buffer and unpack | 163 | 963 | 1,090 |
| FlashRaw 0.6.0 open and decode RawU16 | 162.5 | 230.5 | 414 |
| FlashRaw 0.6.0 open and develop half-size RGBA8 | 186 | 1,117.5 | 1,474 |

FlashRaw unpacked this file about 4.2× faster including the read. The third row includes demosaicing and colour processing to 4,000 × 4,000. It excludes the LibRaw header check, 800 px resize, worker transport and presentation. Repeat on compressed camera originals and measure final development time before changing defaults. The installed Linux test on a rotated 768 × 576 DNG produced a 288 × 384 provisional frame and byte-identical final RGB with the trial enabled and disabled.

**[Cold 64 MP worker at `a81c55d`](https://github.com/a45674567/kehpt/actions/runs/53260609863).** Use the Linux release engine, packaged LibRaw 0.22.0, two Rayon threads and the generated DNG without an embedded JPEG. With the original on tmpfs, start a fresh worker in an empty home for each run. Request a 1,600 px linear Fit with camera previews allowed. Alternate which mode runs first in each pair. Time from process launch through reading the last byte of each frame. The desktop and filmstrip are absent.

| Pair in run order | Default, first and final (s) | FlashRaw, 800 px provisional (s) | FlashRaw enabled, final LibRaw (s) |
| --- | ---: | ---: | ---: |
| Default first | 22.16 | 1.87 | 22.29 |
| FlashRaw first | 16.17 | 1.95 | 21.09 |
| Default first | 16.07 | 1.17 | 19.12 |

The first image reached the reader in a median 1.87 s with the trial enabled and 16.17 s by default. Final RGB hashes matched across all six cold decodes. Final delivery was slower in all three pairs with the trial enabled, by 0.13 to 4.93 s. Keep the trial opt-in. These are worker measurements on one synthetic file. Measure on-screen latency and memory on real cameras and devices separately.

**Compressed Nikon check.** Repeat the same standalone protocol with the public NASA frame `ISS030-E-122639`, a Nikon D3S 12-bit compressed NEF. The 10,656,312-byte test file has SHA-256 `5922721d13f11795557d97fdeb0a60b900086c402bc82a848ff280d15b99ffd4`. Keep the photo outside the repository. In a separate correctness run, disable cropping and compare the FlashRaw sensor output against the LibRaw unpacked rows, respecting the byte pitch.

| Operation | Median file read | Median including read | Worst including read |
| --- | ---: | ---: | ---: |
| LibRaw open buffer and unpack | 8 | 558 | 712 |
| FlashRaw open and decode RawU16 | 16.5 | 190.5 | 304 |
| FlashRaw open and develop half-size RGBA8 | 8.5 | 333.5 | 392 |

FlashRaw unpacked this file 2.9× faster. All 12,195,072 sensor samples matched across the 4,288 × 2,844 raster. The framing still differed. FlashRaw reported a 4,256 × 2,832 crop starting at (16, 6). LibRaw reported 4,284 × 2,844 at (2, 0). Keep the framing check and LibRaw development in place.

**Large embedded camera JPEG.** The same NEF includes a 4,256 × 2,832 JPEG. At `a81c55d`, three cold Linux worker runs per mode gave no provisional frame with previews off, with camera JPEGs enabled or with FlashRaw enabled. All nine final images matched. The JPEG exceeded the old 12 MP limit and the sensor fallback declined the file.

Repeat using a fresh home and worker for each run. Send one 1,600 px Fit request with linear settings. With camera previews enabled, expect a single 800 × 532 provisional frame before the 1,600 × 1,062 result. Check that the JPEG still wins with FlashRaw enabled and compare the complete final RGB against a run without camera previews. Count worker pipe timings separately from visible frames.

With reduced JPEG decoding, one Linux debug run per mode produced the following results. The camera JPEG arrived after 1.14 s with the normal settings and 1.60 s with FlashRaw enabled. Neither used the sensor fallback. The control without previews returned only the final frame. All three final RGB buffers matched byte for byte. Final waits ranged from 9.23 to 13.25 s. Compilation shared the CPU during these runs. Repeat with an optimised build before evaluating speed.

**R13-02 cold RAW check.** In a fresh test home, start two traced preview workers on the same original with linear settings, changing exposure and warmth between versions. Request 300 and 1,600 px concurrently. Repeat in reverse order and with two Fit requests. Expect one decode and one disk hit per overlapping pair. Waiting counts toward `lookup_us`. Compare each reply byte for byte with `project detail` in a separate fresh home. A lone thumbnail should create only a grid entry. Kill the decoder while its peer waits and confirm the survivor finishes with the correct image. Check that only the test home gains cache files. Repeat the mixed sizes with the real `project preview` thumbnail command and compare JPEG bytes separately.

On Linux with the debug engine and a generated 1,800 × 1,640 Bayer DNG, all three worker pairs matched independent renders with one decode each. The waiting Fit worker recovered after terminating the thumbnail process. With the desktop’s actual thumbnail command, the JPEG and Fit RGB also matched the standalone outputs in both launch orders. The [TIFF regression](../crates/desktop/kehpt/tests/portable/preview_worker.rs) checks the two saved linear bases against independent renders in both orders. Repeat the packaged 64 MP trial below before drawing conclusions about latency.

**R13-02 slow decoder.** On Linux, suspend the test thumbnail process after it publishes its ownership marker in a fresh test home. Start a Fit worker for the same linear base. Once its request is visible, keep the thumbnail process suspended for 65 seconds, then resume it. With the [previous engine](https://github.com/a45674567/kehpt/commit/ad8d500), the Fit worker abandoned the wait at 60.006 s and decoded again. With the shared 90 s deadline, the Fit worker reported a disk hit at 76.227 s with zero decode time. Both responses matched the corresponding independent renders of the 1,800 × 1,640 DNG. This is a controlled interruption test. The desktop still times out unresponsive exchanges and can fall back to a separate command.

Repeat the same 65 s interruption with the debug desktop, an alternate version and the screen marker enabled. With the compiler busy through the decode, the worker reached its 90 s timeout. The fallback produced the exact frame 97.51 s after opening Develop. When compilation finished before the decoder resumed, the worker reported a disk hit without decoding. The exact frame appeared after 77.14 s with no fallback. The same five sampled screen values matched in both runs. The elapsed times include the forced pause. They cannot predict the time to open a camera RAW.

**R13-02 cold deadline baseline.** Use the 64 MP DNG, a fresh preview cache on tmpfs, the [Linux release engine at `424b5cf`](https://github.com/a45674567/kehpt/actions/runs/53247129544) and the desktop and LibRaw binaries from `a908fa0`. On the 1,400 × 940 virtual display with software rendering and a two-CPU quota on a Xeon Platinum 8573C, the thumbnail process started at 0.87 s and the worker at 3.45 s. The thumbnail finished at 65.67 s, after the worker had started its own decode. The desktop then retired the worker and launched the ordinary detail command at 93.58 s. From the Develop keypress to the first exact Fit marker took 155.24 s. The preview processes peaked at a combined 1,877,812 KiB RSS sampled at 100 ms intervals. Repeat with the shared deadline. A thumbnail, worker and fallback attempting the same photo counts as a failure even if the result matches.

**[Cold deadline repeat at `8a3c1a1`](https://github.com/a45674567/kehpt/actions/runs/53250211882).** Keep the same desktop, LibRaw and display. After any slider test, restore the generated DNG’s master to −1.35 EV and alternate to −1.50 EV. A run with the wider sweep’s +2.75 EV still saved was excluded. Use an empty cache for each cold start.

| Release engine | Develop keypress to exact Fit | Peak combined preview RSS | Separate detail fallback |
| --- | ---: | ---: | --- |
| `424b5cf` | 155.24 s | 1,877,812 KiB | Yes |
| `8a3c1a1` | 67.01 s | 1,141,096 KiB | No |

The Fit worker reported a disk hit after 64.34 s in lookup and no decode. Only the thumbnail process decoded the original. The five sampled values on the exact frame matched across builds. This comparison includes both the decoder memory change and the shared deadline. It excludes later encoding and draft changes. These single runs on a shared CPU demonstrate recovery from duplicate work. The first usable picture still took over a minute, well outside the 500 ms goal.

**R13-02 loading indicator.** In Linux debug desktop builds, hold the two synthetic preview commands before they start rendering. After one second in Develop, sample desktop process CPU time in three consecutive three-second windows. With the earlier 50 ms polling interval, CPU usage was 116%, 123% and 123% on the software display above. With an indicator tick scheduled every 125 ms, it was 60%, 71% and 72%. Here 100% means one logical CPU. In both cases the exact Fit frame arrived after releasing the commands without further user input. This single comparison measures waiting overhead only. Check picture updates separately during an active drag.

**R13-02 decoder memory.** With Linux debug engines, the desktop LibRaw 0.22.0 and a fresh home per command, render the same 1,800 × 1,640 DNG with `project detail` at 300 px. Measure the child process high-water mark with `ru_maxrss`. Compare the entire RGB response including its header with the [previous engine](https://github.com/a45674567/kehpt/commit/424b5cf). Both SHA-256 digests matched their respective baselines after releasing the decoder and input buffer before converting the output bitmap.

| Recipe | Previous peak RSS | New peak RSS |
| --- | ---: | ---: |
| Linear, +0.35 EV, warmth 12 | 116,856 KiB | 81,360 KiB |
| Default display rendering | 80,996 KiB | 71,000 KiB |

These are single-process measurements, one run per case. Measure the combined desktop and worker footprint separately on a full shoot.

**R13-02 direct linear RAW reduction.** Compare the debug engine at `048b03c` with the direct RGB16 reducer on Linux using the same packaged LibRaw 0.22.0, two Rayon threads, synthetic DNGs on tmpfs and a fresh home per command. Run `project detail` with exposure +0.35 EV and linear warmth 12. Time the whole command and read `ru_maxrss` for the child. Compare both the KHP1 reply and the complete linear cache entry by SHA-256.

| Source and long edge | Before | Direct reduction | Before peak | Direct peak |
| --- | ---: | ---: | ---: | ---: |
| 1,800 × 1,640 at 300 px | 2.202 s | 1.238 s | 85,200 KiB | 85,508 KiB |
| 1,800 × 1,640 at 1,600 px | 4.146 s | 3.168 s | 95,680 KiB | 88,336 KiB |
| 8,000 × 8,000 at 1,600 px | 48.144 s | 26.787 s | 1,158,152 KiB | 1,158,088 KiB |

All six pairs of digests matched. These are single runs on a shared CPU. Skipping the 732 MiB full-size float allocation did not materially lower peak RSS for the 64 MP command. The decoder still needs space for the original and its intermediate images. Repeat with a release package and compressed originals before estimating photographer wait times.

To isolate reduction, use an optimised Rust harness with local debug dependencies and two Rayon threads. Start with 8,000 × 8,000 RGB16 pixels in memory. Generate each channel from the top 16 bits after updating an unsigned 32-bit seed (initially 1) with `seed × 1664525 + 1013904223` modulo 2³². Compare expansion, range validation and scalar box averaging with the parallel packed reducer. Alternate order, discard one warm-up pair and require identical pixels on all five timed pairs per size. Median time fell from 1,669 to 366 ms for Fit and 1,668 to 222 ms for the filmstrip. These timings exclude LibRaw and presentation. Run `cargo test --locked -p kehpt --bin kehpt -- packed_previews` to compare every output channel with the original float route across odd, thin and unscaled grids.

**[Packaged Linux trial at `8534d9b`](https://github.com/a45674567/kehpt/actions/runs/53241810593/job/164878610541).** Before the release timer was added, an external XTest driver timed pointer input through to captured pixels on the Debian software display above. Use the 64 MP generated DNG, a warm disk cache, a fresh worker per run and an 800 px drag preview. The cold worker took 54.34 s for the first reply, including 52.14 s decoding, with a 300 px thumbnail job for the same file running concurrently. The warm worker's first reply took 837 ms.

| 100 events per row | Median | p95 | Worst |
| --- | ---: | ---: | ---: |
| First visible change while held | 179 ms | 471 ms | 599 ms |
| First visible change in separate drags | 241 ms | 366 ms | 406 ms |
| Release to exact Fit in separate drags | 417 ms | 754 ms | 869 ms |

The held sequence matched all 100 edits. The 38 texture hits still took 124 ms median to appear, despite a median 0.1 ms from accepted edit to paint submission. The 62 new requests took 217 ms median to appear. During the sweep all 240 motions went out by 996 ms. Eleven of twelve accepted revisions were superseded. The first second showed seven interim photo changes. The final draft appeared at 1,185 ms. After a pause, release to Fit took 569 ms and switching versions took 164 ms to the thumbnail and 562 ms to the exact result.

For the separate drags, begin at the current thumb. Alternate right and left of centre. For each pair numbered 0 to 49, move by `2 + (17 × pair mod 50)` pixels from centre. This spacing avoids repeating a cached snapped value. Release immediately after observing the exact draft. All 100 pairs matched the same edit and version, with one process launch, a warm base from disk and 200 resident replies. In 55 pairs the five sampled pixels did not change on release, so the marker was essential. Only 12 releases met 300 ms. Repeat on a physical display with camera RAWs. These virtual display timings miss the first milestone.

**[Repeat at `a908fa0`](https://github.com/a45674567/kehpt/actions/runs/53243509107/job/164884027689).** Use the same synthetic DNG, screen sampler, 800 px preference and input sequences with overlapping scope measurements and hidden plots skipped. This package predates the desktop transfer buffer change. Across the 62 new renders in the held sequence, median histogram time fell from 55.1 to 14.8 ms. The 38 texture hits also varied, from 124 to 84 ms median on screen. Compare these as single runs on a shared CPU.

| 100 events per row | Median | p95 | Worst |
| --- | ---: | ---: | ---: |
| First visible change while held | 150 ms | 353 ms | 576 ms |
| First visible change in separate drags | 237 ms | 375 ms | 429 ms |
| Release to exact Fit in separate drags | 447 ms | 679 ms | 889 ms |

All 100 held edits matched. The sweep sent the final motion at 996 ms, superseded 12 of 13 revisions and showed ten interim changes in the first second. The exact draft appeared at 1,176 ms. Release after a pause took 445 ms. The alternate version appeared at 194 ms and matched at 649 ms. The held session recorded one launch and 78 resident replies.

The separate drags matched all 100 revision pairs and all five sampled values on every draft and full frame across builds. One launch supplied 200 resident replies without a new decode. The held p95 improved by 25%, while the separate drag p95 increased by 2%. Release p95 fell by 10%, but only six releases met 300 ms. Keep the 100 ms, 30 fps and 300 ms checks open.

**R13-01 wider sweep baseline.** The earlier 240 motions spanned only 62 screen pixels. To send distinct positions on the Linux software display, open the 1,220 × 800 window and set the Develop inspector to 410 points. With the synthetic 64 MP DNG and warm disk cache, hold Exposure at x = 849, y = 445 until the 800 px draft is exact. Move to x = 1,089 in 240 one-pixel steps over one second. Release at 1.2 s. Repeat in a fresh session with 24 ten-pixel steps. Count changes in the five sampled photo pixels separately from the marker. Include both ends of the first second in the longest gap.

| Linux package at `a908fa0` | Last motion | Accepted edits | Superseded | Visible changes in 1 s | Longest gap | Release to exact Fit |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 240 positions | 996 ms | 10 | 9 | 7 | 254 ms | 602 ms |
| 24 positions | 967 ms | 13 | 12 | 10 | 148 ms | 1,159 ms |

Each session used one worker, switched to the alternate version without decoding again and showed the same final samples. Both runs missed the initial throughput and settlement goals. These are single sweeps, not p95 estimates.

### Experimental linear colour shader

To compare the two routes on the same installed desktop, enable `KEHPT_PREVIEW_TRACE=1` and `KEHPT_PREVIEW_MARKER=1`, set `KEHPT_DRAG_EDGE=800` and launch a fresh process for each trial. Set `KEHPT_GPU_EXPOSURE=0` for the CPU control, then `KEHPT_GPU_EXPOSURE=1` for direct drawing with the existing OpenGL renderer. This opt-in trial requires desktop OpenGL 3.2 or later on a little-endian host. The default renderer and preference file stay unchanged.

1. Open the generated DNG above in Develop Fit with Linear enabled, Histogram selected and clipping off. Keep the linear controls at their defaults and clear all other adjustments except Exposure. Wait for the exact 1,600 px image and its readings. Leave the pointer up. On the shader route expect one 800 px linear transfer and one `gpu upload` before the first edit. Redrawing the same photo must not transfer the image again.
2. Drag Exposure through a unique set of values in one second, pause and release. After upload, the preview worker rechecks the original and replies with the request ID and status only. Expect `bytes=0` for these confirmations, one resident texture across the active strip and loupe, and no full-frame readbacks. Measure actual screen changes separately from confirmations. Repeat with Warmth, Tint and highlight roll-off, including a sampled white balance. The shader applies the channel gains and highlight shoulder per source pixel. It follows the desktop renderer’s interpolation space and uses fractional Fit coordinates. It does not supply a histogram. Check that readings wait for a matching CPU result.
3. Compare the exact frame after release and the next virtual copy against the CPU control. Check a crop, film negative, overlay, clipping and waveform separately. Unsupported recipes and views keep using the CPU. Repeat with the worker stopped during a drag and verify that the CLI can finish the edit. With a missing or changed original, require explicit rejection. A shader setup or draw failure disables the trial for the session. Verify recovery on physical devices separately.
4. Run `cargo test --locked -p kehpt --test portable -- preview_worker::verified_gpu_drafts` to check the upload, subsequent confirmations, invalid token, changed source, colour math and final CPU pixels. Run `cargo test --locked -p kehpt-desktop -- darkroom::pictures::` for desktop protocol and selection checks. The worker tests exercise the protocol. Run the offscreen test below to check the graphics driver.

**Linux debug trial.** With a two-CPU quota and software OpenGL on Xvfb, warm the disk cache for the 64 MP DNG. Use a 1,220 × 800 window and 410-point inspector. Wait eight seconds after the first exact Fit, then hold the initial drag value for 1.5 s after its draft arrives. Send 240 distinct pointer positions over one second and release at 1.2 s. Count changed photo samples, ignoring marker-only changes. One session per route gave the following results.

| Route | Distinct changes in one second | Release to exact Fit | Extra RAW decodes |
| --- | ---: | ---: | ---: |
| CPU draft | 0 | 4.72 s | 0 |
| OpenGL draft | 4 | 3.40 s | 0 |

The OpenGL session uploaded 7,680,000 bytes once at idle and confirmed nine drafts without returning pixels. Both routes launched one worker and matched all five screen samples after release and after switching to the alternate. The held initial drafts differed by up to one level at those samples. An earlier exploratory shader run overlapped scope generation and showed zero changes during the sweep. Record that workload separately. Repeat with release builds and hardware graphics. This trial missed the interaction targets and covers neither CPU/GPU parity over the full image nor device loss.

**White balance and highlight edge check.** To separate colour changes from resolution changes, generate an 800 × 600 RGB TIFF. For pixel (x, y) starting at zero, use red = floor(255x/799), green = floor(255y/599) and blue = 77 × ((floor(x/128) + floor(y/128)) mod 4). Start at +0.35 EV with gains [1.25, 1.04, 0.91], warmth 8, tint 12 and roll-off 30. In the same Linux debug setup, collapse Light and open Colour. Drag Warmth to the right, Tint to the left and roll-off to the right. For each, capture the confirmed draft and settled Fit at the same slider value. Compare the 706 × 528 interior at screen position (29, 66), excluding UI chrome.

On software OpenGL, all three adjustments shared one 5,760,000-byte upload and received three confirmations with no pixel payload. With fractional coordinates and linear interpolation on sRGB textures, the 99th percentile absolute channel difference was 1/255 and the maximum was 2/255 for each pair. Before correcting both, the maximum at a colour boundary was 81/255. Repeat on hardware with scaled displays, including the non-sRGB fallback. This chart does not cover detail loss from reducing a larger RAW.

**Colour mixer and Vibrance.** Use the same 800 × 600 chart with Red Hue +65, Magenta Saturation +30, Blue Luminance −50 and Vibrance +21. Drag Vibrance to +61. Then work through Red, Orange, Yellow, Green, Aqua, Blue, Purple and Magenta. For each band, drag Hue, Saturation and Luminance in turn, alternating negative and positive values. Keep previous adjustments active. Wait for a confirmed shader draft before every release. Compare the same 706 × 528 area against the CPU result once the full Fit frame settles.

On the Linux debug desktop with Mesa software OpenGL, all 25 controls changed the image. One 5,760,000-byte upload served 50 worker confirmations with zero image bytes. All 25 releases settled. Each comparison had a 99th percentile absolute channel difference of 1/255 and a maximum of 2/255. This checks the displayed image after scaling. The shader is optional and does not provide measurements, exports or final pixels.

**On-photo mixer.** Start again from the same chart with Vibrance +21. In Fit, open **Colour mixer → Lum → On photo**. Wait for the crosshair. In the 1220 × 800 Linux window with a 410-point inspector, drag from (150, 260) to (150, 385). Check the saved version while holding the button, after pressing Escape and after releasing a second drag. Undo once and compare the saved settings to the starting version.

In the local software OpenGL run, the first drag highlighted Aqua and Blue. The saved settings stayed unchanged while held and after Escape. Repeating and releasing changed only Aqua Luminance to −2 and Blue Luminance to −100. Undo restored the original settings. With a 270-point inspector, crop edges [0.14, 0.08, 0.92, 0.86], the GPU trial off and `KEHPT_DISABLE_PREVIEW_WORKER=1`, the same screen coordinates sampled a different point. The settings changed to Aqua −1 and Blue −100. Escape and Undo passed again. The picker uses a separate Fit render with the downstream controls at defaults. Check neutral patches, fine boundaries and rotated edges on real files as well.

For a one-to-one comparison without scaling, run the [offscreen test](../kehpt-native/src/darkroom/pictures/gpu/shader/offscreen.rs) on Linux with Mesa EGL. It reads back a small synthetic test surface. The desktop drag path has no readback.

```sh
EGL_PLATFORM=surfaceless LIBGL_ALWAYS_SOFTWARE=1 cargo test --release --locked -p kehpt-desktop --bin kehpt-desktop -- darkroom::pictures::gpu::shader::offscreen::mixer_matches_cpu_on_a_resident_texture --ignored --exact --nocapture
```

The test draws 28 cases over a single 256 × 64 texture, including all 24 mixer controls, a combined edit, Vibrance in both directions and a return to neutral. Check every RGB channel against the Rust mixer. On the local Mesa debug run, all 458,752 pixel comparisons stayed within one level out of 255. All 256 neutral greys matched exactly in every case. Repeat on physical GPUs before evaluating interaction speed or changing defaults.

**Hold the worker during a drag.** After the idle upload, pause only the test worker before moving each of the three sliders. Keep the pointer down and capture the provisional draft while verification is pending. Require `exact=false`. Resume the worker, capture the confirmed draft and then release. At `025cf43` the pending frame still showed the prior grade. With immediate drawing, the 706 × 528 interior matched the later confirmed draft byte for byte on all three sliders, including sharp edges. Change the source identity, switch versions and inject an invalid edit separately. Never count a provisional frame as verified or use it for local tools, proofing or export.

A single repeat of the 64 MP debug sweep on software OpenGL showed six changes in the first second, a longest gap of 255 ms and 3.51 s from release to Fit. It used one upload, one worker and zero repeat decodes. All five settled and alternate-version samples matched the earlier trial. This run includes the colour shader changes. It misses the interaction targets and does not establish hardware throughput.

**[Packaged Linux sweep at `bae9780`](https://github.com/a45674567/kehpt/actions/runs/53257602543).** The Linux package includes the immediate draw and colour shader. Use the two-CPU Xvfb setup, warm 64 MP cache, initial pauses and 240 distinct positions described above. Start a new session each time. Alternate the order of the CPU and OpenGL launches. Of six pairs, exclude the second because a separate container test exhausted workspace disk space during the pair. The replacement pair ran after space was freed. Report medians over five sweeps per route. First change starts at the first motion and counts a difference in the sampled photo, including a provisional draw. The submission interval starts at the app’s release event. The screen interval starts at the external pointer-up.

| Route | First visible change | Changes in 1 s (range) | Longest observed gap | Release to Fit submission | Release to visible Fit (worst) |
| --- | ---: | ---: | ---: | ---: | ---: |
| CPU | 245 ms | 11 (8–11) | 280 ms | 195 ms | 406 ms (939 ms) |
| Software OpenGL | 132 ms | 13 (12–15) | 162 ms | 255 ms | 460 ms (603 ms) |

All 177 captured marker events, including the starting frames, matched paint records. Of 64 accepted CPU edits, 59 were superseded before an exact paint. For OpenGL that count was 68 of 74. A provisional draw can show the new adjustment before its confirmation. Each OpenGL session uploaded the 7,680,000-byte image once and the 74 sweep confirmations transferred no pixels. Every session used one worker with zero new RAW decodes. All five samples matched at the settled edit and again at the alternate version across routes.

Direct drawing reduced the median first wait, but median settlement took longer. Keep it opt-in. Both routes missed 30 visible updates per second and 300 ms median settlement. Five sweeps cannot establish the single-edit p95. Repeat with hardware OpenGL and capture 100 separate adjustments before evaluating that gate.

**100 held edits at `bae9780`.** Use the same package, inspector and warm-up as the sweep. Keep the pointer down at y = 445. For pairs 0 through 49, move right then left of x = 969 by `20 + 2 × (17 × pair mod 50)` pixels. After each move, wait for the exact 800 px draft on screen, then pause 40 ms. Poll the marker and five photo samples together with a 3 ms sleep between polls. Measure from sending the move. Use the 95th sorted value for p95. Run one session per route, OpenGL first. This tests isolated edits during a drag. Each session has only one pointer release.

| Route | First visible change, median / p95 | Within 100 ms | Confirmed draft on screen, median / p95 | Median worker time |
| --- | ---: | ---: | ---: | ---: |
| CPU | 150 / 284 ms | 0 of 100 | 150 / 284 ms | 19.6 ms |
| Software OpenGL | 102 / 185 ms | 48 of 100 | 178 / 310 ms | 1.35 ms |

All 200 inputs matched a visible change and a confirmed draft for the same revision and version. None were superseded. In 99 OpenGL edits the provisional draw appeared first. All 100 confirmations returned zero pixel bytes and matched the first visible samples. Across routes 94 of 500 draft samples differed by one level out of 255, with no larger difference. The settled edit and alternate version matched at all five positions. Each session launched one worker without a new RAW decode.

Both routes missed the first-change p95 target. OpenGL reduced that wait but took longer to show confirmation. With the worker taking a median of 1.35 ms on that route, measure input handling and graphics presentation on physical hardware before attributing the remaining delay to RAW processing.

### Canvas and filmstrip redraws

**R13-02.** The original window cleared its framebuffer and then painted solid rectangles under the canvas and filmstrip. Compare that desktop at `bd8c16a` with one that clears directly to the canvas colour. Both use debug desktop builds and the same `bae9780` Linux release engine. Repeat the 100 held edits above with software OpenGL, a warm 64 MP base and the inspector at 410 points. Run the original first, then reverse the order in the second pair. Track the desktop process’s user and system CPU time during each sequence, excluding the worker.

| Pair | Desktop | First change median / p95 | Worst | Within 100 ms | Desktop CPU |
| --- | --- | ---: | ---: | ---: | ---: |
| 1 | Original | 239 / 407 ms | 596 ms | 2 of 100 | 52.25 s |
| 1 | Single clear | 101 / 238 ms | 331 ms | 49 of 100 | 31.02 s |
| 2 | Single clear | 91 / 144 ms | 176 ms | 64 of 100 | 28.13 s |
| 2 | Original | 148 / 459 ms | 900 ms | 9 of 100 | 46.37 s |

Across 200 edits per build, median first change fell from 199 to 97 ms and p95 from 419 to 201 ms. All five photo samples matched on every confirmed draft, on release and on the alternate version. Each session launched one worker with zero repeat RAW decodes. Compare full screen captures at 1,220 × 800 in Develop and at 640 × 480 in Develop and Library. All six pairs matched outside the diagnostic marker. Only the second compact Develop pair had different marker bits.

Repeat the 240-position sweep with the same builds. The first control sent its last motion at 1,002 ms, so repeat both sessions in reverse order. In the repeat, the last motions went out at 999.74 and 995.94 ms. The original showed 11 changes with a longest gap of 140 ms. The single clear showed 15 changes with a longest gap of 104 ms. Release to visible Fit took 979 and 888 ms respectively. All three targets remain open. The virtual display shares its CPUs with rendering. Repeat on optimised builds and hardware graphics before estimating performance on a photographer’s computer.

### Replay the Linux display benchmark

Use the [external sampler](../script/rust/benchmark_display.py) on a trace-enabled development build with its matching engine and LibRaw library. It requires Python 3.10 or later for testing, Rust, Xvfb, xauth, xdotool, libX11, libXtst and Mesa software OpenGL. Provide at least 350 MiB in an executable temporary directory. The sampler creates a private virtual display, a fresh home and a generated 64 MP Bayer DNG with two versions. It does not use the current project. RC 12 predates the frame marker. Keep its earlier pixel-only measurements separate.

From the repository root, point `app` to the unpacked Linux binary. Run with default preferences first. Keep the JSON reports outside the checkout.

```sh
app="$PWD/build/unpacked/usr/lib/kehpt/kehpt-desktop"
out="$(mktemp -d)"
export RAYON_NUM_THREADS=2 LP_NUM_THREADS=2
python3 script/rust/benchmark_display.py "$app" > "$out/fit.json"
KEHPT_DISABLE_AVX2_PREVIEW=1 KEHPT_NEON_PREVIEW=0 python3 script/rust/benchmark_display.py "$app" --expect-encoder scalar > "$out/scalar.json"
KEHPT_NEON_PREVIEW=1 python3 script/rust/benchmark_display.py "$app" --expect-encoder vector > "$out/vector.json"
python3 script/rust/benchmark_display.py "$app" --steps 0 --motions 24 > "$out/historical.json"
KEHPT_SHARED_PREVIEW=1 python3 script/rust/benchmark_display.py "$app" > "$out/shared.json"
KEHPT_GPU_EXPOSURE=1 python3 script/rust/benchmark_display.py "$app" --edge 800 > "$out/shader.json"
```

The 1,220 × 800 window uses a 410-point inspector. The sampler warms the first held edit, sends 100 distinct Exposure changes, then replays 240 positions over one second and holds the button another 200 ms. The last action switches to a −1.5 EV version. Compare the same input sequence on each build. Run the 24-position comparison separately. The fixed coordinates depend on the current layout.

- Run the encoder pair on AVX2 or NEON hosts with a build that reports `vector_pixels`. Unset any inherited AVX2 override first. The sampler checks the actual count on every measured CPU reply against the RGB frame size. Scalar runs require zero. Vector runs require all complete eight-pixel groups. Missing counters fail either check.
- Inspect `steps` for first change and exact frame times. Each accepted step must match one edit revision. Calculate p95 on at least 100 steps. The first change can be an unconfirmed shader draw.
- Linux builds with `mono_us` use the same monotonic clock as the sampler. For the first changed photo in each step, `timing` splits `first_ms` at the edit handler and at the photo paint request. `first_intervals` reports the median and p95 for each interval. Older builds leave both fields null. Reject incomplete or out-of-order timestamps. Add intervals within a single step only. Percentiles across steps need not add up.
- Inspect `sweep.summary` for accepted edits, superseded revisions, missing exact paints, missed exact captures, visible changes in the first second, longest gap including the two boundaries, and time from pointer release to the matching 1,600 px Fit. A held frame already confirmed at release contributes zero settlement time.
- Compare `changes_in_first_second` with `exact_changes_in_first_second`. The latter counts only new sample values in confirmed frames for edits received during the sweep. A draft can change the photo before confirmation. Confirming identical pixels adds no visible change.
- For comparable runs the sampler requires the last motion within 1,000 ms and button release between 1,200 and 1,220 ms. It exits with an error for late input, no change before release, missing worker timings, another worker launch or a repeat decode. Keep failed reports for diagnosis. A successful run still needs comparison with the roadmap targets.
- Use `trace` for queue, worker and paint timings. The GPU trial requires `--edge 800`. The sampler rejects a different renderer on a confirmed held step or an 800 px sweep confirmation. A shared-memory trial requires at least one RGB transfer and `shared` must equal `transfers`. Investigate fallback before comparing performance. Record CPU, resource limits, storage, build SHA and environment separately. Virtual screen capture measures sampled software presentation, including polling delay. Repeat on hardware with a physical display for qualification.

**Baseline on [Linux release build 121ee4a](https://github.com/a45674567/kehpt/actions/runs/53267808871/job/164961214572).** Use the unpacked Debian package on Debian 13.7 x86-64 with a Xeon Platinum 8573C, two-CPU quota, 8 GiB memory limit, tmpfs and software OpenGL. This build predates the shared buffer and on-demand Fit scopes. The 1,400 × 940 Xvfb screen has no physical scanout. Each row is one warm 100-step run followed by one sweep. Times are milliseconds. Each run uses one worker with no repeated RAW decode.

| Path | First change median / p95 | Exact frame p95 | Within 100 ms | Edits superseded / received | Changes in 1 s | Worst gap | Release to Fit | Version switch first / exact |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| CPU, 1,600 px | 411 / 660 | 660 | 0 | 9 / 10 | 4 | 299 | 186 | 245 / 599 |
| Software OpenGL, 800 px | 69 / 246 | 335 | 74 | 12 / 13 | 11 | 195 | 332 | 166 / 424 |

The final motions went out at 997 and 996 ms. Both runs matched all 100 first changes to the correct edit. Every exact paint revision during the sweeps was captured. The 800 px path showed matching samples at first change and confirmation for all 100 adjustments. Both paths agreed at all five positions after release and again on the alternate version. They differ in both renderer and resolution. Neither met the 100 ms p95 or 30 updates per second targets.

The default CPU worker round trip took 156 ms at the median. The asynchronous histogram stage took 277 ms at the median and can overlap the next render. With the shader, the median worker confirmation took 1.49 ms. Keep worker and display timing separate. The 24-motion historical check showed one change in the first second and settled 404 ms after release. An earlier 24-motion run released at 1,226 ms and was excluded.

**R13-02 shared buffer on Linux release build afa5117.** Repeat the CPU test above with the [same package](https://github.com/a45674567/kehpt/actions/runs/53268947320/job/164964816265) in both runs. Change only `KEHPT_SHARED_PREVIEW`. Times are milliseconds for 100 warm 1,600 px edits and one 240-position sweep per mode. The shared run came first. Exclude an earlier pipe sweep with a late release at 1,225 ms.

| Transport | Worker median | First change median / p95 | Superseded / received | Changes in 1 s (exact) | Worst gap | Release to Fit | Version switch first / exact |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Pipe | 140 | 361 / 657 | 11 / 12 | 4 (0) | 326 | 290 | 203 / 620 |
| Shared buffer | 121 | 347 / 711 | 7 / 10 | 5 (2) | 333 | 251 | 205 / 400 |

All five samples agreed between runs for every settled edit, after release and on the alternate version. Both traces had a resident base, no repeat launch or decode and no missing worker timings. All 109 shared transfers used the buffer. During the sweep, some changes showed a previous edit while the current one was still pending. The counts in parentheses include only changed frames matching the current revision. Neither mode met the display targets. The [worker comparison](#linux-desktop-trial) favours shared memory, but the display p95 increased in this pair. Keep the trial opt-in pending repeated hardware measurements.

**R13-02 on-demand scopes on [Linux release build b487358](https://github.com/a45674567/kehpt/actions/runs/53270023132/job/164968214431).** Repeat the pipe run above with the same engine binary and the new desktop. Keep Histogram selected. This build predates the compact sRGB table. The median background histogram time fell from 253 to 60 ms. It overlaps editing, so the difference does not translate directly to a shorter wait. Across 100 edits, the first change took 329 ms at the median and 600 ms at p95. No step reached 100 ms. The median worker round trip took 121 ms.

The last motion went out at 996 ms. The desktop superseded 11 of 13 edits. Six changes appeared in one second, one exact, with a longest gap of 247 ms. Release to Fit took 147 ms. The version switch took 218 ms to first change and 595 ms to confirmation. All five samples matched the previous pipe run on each settled step, release and version switch. The trace recorded 110 resident requests, no repeated decode or launch and no missing stages. This single virtual display run still misses both interaction targets.

**R13-02 software OpenGL on b487358.** Repeat with `KEHPT_GPU_EXPOSURE=1` and `--edge 800`. An earlier run with the flag and a 1,600 px edge used CPU rendering throughout. Exclude it from shader results. All 100 held adjustments in the 800 px run showed a confirmed shader frame. The first change was provisional in 99 cases. All five first samples agreed with confirmation on all 100 edits. The final Fit and version switch also agreed with the CPU run.

| Stage | Median | p95 |
| --- | ---: | ---: |
| App edit to first changed frame submission | 0.25 ms | 2.16 ms |
| Worker confirmation round trip | 1.05 ms | 10.69 ms |
| Pointer injection to first observed change | 65.70 ms | 190.58 ms |
| Pointer injection to confirmed frame | 122.99 ms | 355.26 ms |

The intervals overlap. The external times include input delivery, software rendering and screen polling. Eighty edits changed within 100 ms. During the sweep, 13 provisional changes reached the screen in one second with a 148 ms worst gap. Fourteen of 15 edits were superseded. The final release took 259 ms to reach Fit and the alternate version took 201 ms to first change and 685 ms to confirmation. There were no repeated decodes, worker restarts or missing timings. Both interaction targets remain open.

**R13-01 synchronized timing check.** Run the same shader command on Debian with the instrumented debug desktop (SHA-256 prefix `53d0f657cd3f01ad`) and the b487358 release engine. Keep this development measurement separate from package qualification. The three intervals summed to the observed time within one microsecond on all 100 edits. Each first sample set agreed with the later confirmation.

| First change interval | Median | p95 |
| --- | ---: | ---: |
| Pointer injection to edit handler | 29.32 ms | 91.14 ms |
| Edit handler to photo paint request | 2.08 ms | 6.83 ms |
| Paint request to observed pixels | 45.46 ms | 125.50 ms |
| Whole step | 78.10 ms | 192.01 ms |

The final interval was longest on 90 steps. It includes remaining UI work, drawing, presentation and polling. Repeat on an optimized desktop and hardware graphics before attributing that delay to any one stage. Seventy-one edits reached 100 ms. The sweep showed 16 changes, two exact, with no repeated launches, decodes or missing worker timings.

**R13-02 CPU colour conversion on [Linux release build 61767bc](https://github.com/a45674567/kehpt/actions/runs/53275610730/job/164986203213).** On the same Debian virtual display and two-CPU quota, use the packaged engine and desktop at 1,600 px with the normal pipe. Run first with `KEHPT_DISABLE_AVX2_PREVIEW=1` and then with automatic selection on the AVX2-capable host. This package predates `vector_pixels`, so omit `--expect-encoder` for that revision. Each row compares the same 100 held edits. Times are median / p95 milliseconds.

| Interval | Forced scalar | Automatic |
| --- | ---: | ---: |
| Worker adjustment | 83.65 / 160.18 | 35.22 / 129.07 |
| Worker round trip | 124.60 / 328.11 | 84.19 / 247.81 |
| Edit handler to paint request | 212.17 / 402.61 | 173.63 / 397.90 |
| Paint request to observed pixels | 88.42 / 141.13 | 89.56 / 187.42 |
| Input to observed pixels | 321.33 / 619.38 | 296.30 / 633.01 |

All five sample locations matched on every settled step, on release and after switching versions. Neither run needed a repeat decode or launch. No step met 100 ms. Scalar showed six changes in the first second, zero matching the current revision. Automatic showed five, two matching. Release to Fit took 138 and 98 ms respectively. Exclude an earlier automatic sweep whose last motion arrived at 1,017 ms. This pair shows a smaller median worker cost with no improvement in display p95. Repeat on hardware before attributing the tail to the encoder. Keep the 30 fps and 100 ms targets open.

**R13-02 discarded inspector trial.** In a separate debug build, compare a clipped OpenGL clear with the normal solid fill behind the inspector. The 40-edit pair used 13.07 CPU seconds for the normal fill and 10.75 for the clear. Reverse the order for 60 edits and the figures were 16.91 and 19.08 respectively. The normal fill showed 14 changes in both sweeps, the clear 12 and 13. All wide and compact screen captures matched outside the frame marker. Keep the normal fill.

### Match a Fit frame to a screen capture

For diagnostic runs only, set both `KEHPT_PREVIEW_TRACE=1` and `KEHPT_PREVIEW_MARKER=1` before launching the desktop. In Develop Fit, disable clipping, pins, overlays and comparisons. Use a public or generated fixture. Keep the input driver and external screen sampler independent and timestamp both with the same monotonic clock. The marker is a temporary overlay on the canvas. It never enters a recipe, thumbnail, saved photo or export.

1. Capture the centre scanline of the visible canvas. Beginning four physical pixels from the left edge of the canvas, read the centre of each of 48 three-pixel cells. White is one, black is zero, least significant bit first. Require an opening byte of `A5`, four little-endian bytes of frame number and a final byte of `5A`. Ignore captures with missing guards. Sample several unobstructed photo pixels on the same scanline outside the marker.
2. Match the frame number to `paint` on standard error. `revision` links to the accepted UI change and `version` is the local row index. `texture` links to the producing `fit` line, including a cached frame from an earlier revision. Join its `request` to `queue` and the nonzero `worker` to the preview process ID field within that session. Queue revision zero means a render without a matching pending Fit input, including prefetch. A texture hit needs no new request.
3. Count only changes to photo pixels. Record the first changed image separately from the first exact result. Read `source` to distinguish a reused image (`placeholder`), a camera JPEG or FlashRaw preview (`quick`), a shader draw awaiting verification or refinement (`gpu-draft`), a matching shader draft (`gpu-confirmed`) and a matching CPU result (`cpu`). The first three have `exact=false`. The `edge` field is the requested size, so a quick preview with `edge=1600` still cannot settle the request. A superseded input can lack a matching paint. Count missing capture matches separately from `unmatched` inputs and cancelled renders. The internal microsecond clock ends at paint submission. Use external timestamps for display latency. Unset both flags after capture.

A synthetic Linux debug check on the virtual display above sent 240 motions in 995.91 ms. Eight distinct edit revisions reached the UI during the sweep and seven were superseded before an exact paint. The marker advanced on held textures while the five sampled pixel values remained unchanged. A version switch showed its thumbnail before the trial ended. This validates the distinction between input, paint and visible changes. Repeat in release mode with at least 100 isolated adjustments and the RAW fixture before computing acceptance statistics.

Use a second version with visibly different framing. Switch versions during a render, then change photos and return to the first version. Check the histogram and preview together. Clear workspace previews and watch for a fresh process on the next adjusted Fit request. Original views, 1:1, thumbnails and mask overlays use separate paths.

## Desktop and browser checks on main

Compare the [peregrine icon](../kehpt-native/assets/app-icon/kehpt-256.png) with the installed app in Finder, the Windows Start menu and the Linux launcher. Follow the [installed icon checks](../ROADMAP.md#installed-app-icons) for clean installs, upgrades, pinned launchers and running windows. Record screenshots, desktop, package version, display scale and session type.

For Linux, run `bash packaging/linux/check-icons.sh deb build/unpacked` after extracting the DEB. For the AppImage, run `--appimage-extract` from an empty folder and pass the resulting directory to `bash packaging/linux/check-icons.sh appimage /path/to/squashfs-root` from the repository. Both packaging scripts check launcher fields and every hicolor asset. The AppImage check also verifies the root desktop entry, PNG and `.DirIcon`. Repeat the visual checks under GNOME and KDE on X11 and Wayland and record any XWayland fallback.

- Check the sidebar, paths, form labels, keyboard focus, warnings and disabled actions in light and dark modes. Repeat with increased contrast.
- Open an empty folder, a long path and a disconnected drive. Check that each state explains what to do next. Import a test card and confirm the progress text and final result stay visible.
- Navigate with the keyboard at the minimum window size and on a high-density display. Increase text size and check that controls remain reachable and icon-only actions have accessible names. Verify the confirmation and cancellation paths for replacing project preferences.

Open Review, Develop, Library and a transcript with the network disconnected. Copy the proof HTML and JPEGs to a separate folder. Open the page directly, save a list of favourites and load it in Deliver. Confirm that the browser makes no external requests.

Check [preview reuse](LIGHTROOM.md#choose-preview-settings) on a folder with warm grid thumbnails. Change exposure, toggle Original while Fit is still loading and switch to Compare. Check that the original never borrows the adjusted version. Try a mask overlay and verify that the temporary preview ignores brush and colour picker input. Repeat with each memory budget and after clearing previews. Use the [RGB resize benchmark](../CONTRIBUTING.md#local-checks) to isolate filtering costs.

An optimized Linux harness compared the two Rust filters over five alternating runs per size. It checked exact RGB equality before reporting each median. For the synthetic 6000 × 4000 frame, a 300-pixel preview took 1,026 ms with the reference path and 185 ms with the project path. At 1,600 pixels the medians were 1,318 ms and 265 ms. For 4000 × 6000 the corresponding pairs were 1,052 ms and 195 ms, then 1,394 ms and 300 ms. These timings cover resizing on one machine. RAW decoding, linear processing, JPEG encoding and display are separate.

For an end-to-end output check, run `kehpt project preview` on the seven [Apollo 11 JPEGs](#noise-reduction-checks) in an isolated home. Compare a fresh 300-pixel grid and its cached repeat, a 224-pixel preview with +0.5 EV, and an unedited 800-pixel preview against the previous build. All 28 JPEG outputs matched byte for byte on Linux.

Run `cargo test --locked -p kehpt --test portable -- pick_check::` to check [variation pairs](LIGHTROOM.md#compare-variations) on a synthetic shoot. The test changes brightness, colour, composition and aspect ratio independently, includes a rejected candidate and a byte-identical copy, and compares the 10% and 100% targets. On real shoots, record which pairs represent deliberate creative changes. Check that the candidate stays on the right when the earlier frame is outside the current filter. Compare original and edited views at Fit and 1:1. Undo a rating and leave the queue to verify that a manual pin resumes.

A Linux debug build rendered the seven [Apollo 11 JPEGs](#noise-reduction-checks) with default settings and again at +1.5 EV. In ascending frame order, name the pairs `IMG_0010.jpg` and `IMG_0011.jpg` through `IMG_0070.jpg` and `IMG_0071.jpg`. Run `kehpt project suggest PROJECT --genre landscape` with `--target 20` and then `--target 80`. Both runs showed the same five brightness pairs with the correct references and no unrelated matches. The two missing pairs (5875 and 5902) had full-image mean brightness changes of about 33 and 28 levels on a 0–255 scale. The brightness check requires more than 36 levels on the preview grid. These are synthetic edits of public photos. They do not measure recall on camera bursts.

For [saved clock alignment](LIGHTROOM.md#save-and-restore-clock-alignment), run `cargo test --locked -p kehpt --test portable -- alignment::` and `cargo test --locked -p kehpt-desktop -- clocks::saved::`. Save a correction, reopen the project and check that the order changes only after confirming the verified versions. Repeat after moving the project and restoring an archive. Rename one original, replace another with a same-size file and change a version’s capture time. Check skipped counts, cancel a replacement and confirm a second window cannot overwrite a newer save. Remove the saved set and verify that current offsets remain until reset. Compare original and sidecar checksums.

On Linux, put the seven [Apollo 11 JPEGs](#noise-reduction-checks) in two camera folders with synthetic times. A −3.375 s correction to four versions exchanged the third and fourth grid positions. Reopening started with the recorded times. All four versions verified and the centres of all seven thumbnails matched the saved order pixel for pixel after restore. Original and edit file bytes stayed identical.

To check version matching separately from disk throughput, save 10,000 synthetic version IDs against one JPEG, each with a different offset. Reverse their order and change a path, version ID and timestamp on three distinct rows. The Linux engine returned the expected indices and offsets for 9,997 versions, skipped three and hashed one original per pass. Repeat on separate RAW originals to assess real drive performance.

Run `cargo test --locked -p kehpt-desktop -- clocks::drift::` for [clock drift correction](LIGHTROOM.md#correct-clock-drift). Match a shared event near each end of a shoot and check a third, independent event near the middle. Repeat in reverse order. Check the nearest offset before and after the measured interval. Try an unrelated camera, reused virtual copy, clock reset and equal offsets. Verify that cancelling a second pair keeps the first and that clearing the measurement leaves the photos unchanged.

In the Linux desktop trial, seven public Apollo 11 photos had synthetic times in two folders. Two matches about an hour apart gave offsets of −3.375 and −3.775 seconds. The middle frame moved from fourth to third as expected. Applying just the first offset would have kept it fourth. **Reset all offsets** returned the original thumbnail order. The original and sidecar bytes stayed unchanged. These were simulated clock readings. Check actual accuracy against independent photographs of the same events.

For [camera clock alignment](LIGHTROOM.md#align-camera-clocks), use two cameras recording the same flash, then two bodies of the same model in separate folders. Pin one frame, select its counterpart and compare the measured offset with an independent time reading. Check the scope counts with virtual copies, hidden frames and a subfolder. Confirm a group containing the reference cannot be shifted. Apply a negative fractional offset across midnight, check both sort directions, reset and compare source and sidecar checksums. Repeat with **Esc** and an interrupted model scan. Verify all actions are reachable at small window sizes.

Run `cargo test --locked -p kehpt --test portable -- capture::` and `cargo test --locked -p kehpt-desktop -- ordering::` for [photo order](LIGHTROOM.md#sort-photos). Mix two cameras with synchronized clocks, virtual copies, one missing timestamp and a date with an offset. Stop a scan, retry, reverse the order and verify that undated files remain last. Rate a frame with auto-advance, undo and check that the correct version stays selected. Check the grid, filmstrip and keyboard navigation before and after a stack or burst. Confirm sorting on its own leaves all files unchanged.

Run `cargo test --locked -p kehpt-desktop -- filters::` for [photo filters](LIGHTROOM.md#filter-by-rating-flag-and-colour-label). In a folder with virtual copies, combine a text search, exact rating, multiple flags and a label. Change a label to remove one version, then undo. Check the selected photo, filmstrip and delivery count. Enter a stack, return and reset the filters. Confirm the search and folder remain selected. Check keyboard access and selected marks in both themes at narrow and wide sizes.

Run `cargo test --locked -p kehpt --test portable -- locate_catalog::` and `cargo test --locked -p kehpt-desktop -- locate_catalog::` for [moved Lightroom catalogs](LIGHTROOM.md#locate-a-moved-lightroom-catalog). With photo drives offline, check a renamed catalog in a completed and a paused project. Verify that cancelling or providing a different catalog leaves the project unchanged. Save the matching location, reopen and compare the historical list of missing originals. Reconnect the drives and confirm that a fresh check is required before copying.

Run `cargo test --locked -p kehpt --test portable -- missing::` and `cargo test --locked -p kehpt-desktop -- missing::` for [missing Lightroom originals](LIGHTROOM.md#review-missing-originals). Move a completed copy and disconnect both the catalog and a source drive. Check that Library can still search and copy paths. Locate one of two roots sharing a path, reconnect the catalog and verify the new check only redirects the selected root. Confirm that cancelling leaves the saved list unchanged.

Run `cargo test --locked -p kehpt --test portable -- refresh::` and `cargo test --locked -p kehpt-desktop -- stacks::` for [Lightroom stack browsing](LIGHTROOM.md#browse-lightroom-stacks). Exercise the stack list on a closed catalog with a virtual copy on top and a member on a disconnected drive. Compare the visible order after reconnecting and refreshing. Check that a filter, a rating and undo follow the correct version. Confirm that browsing leaves the source catalog and portable sidecars unchanged.

A Linux debug build opened the seven [Apollo 11 JPEGs](#noise-reduction-checks) with three synthetic stacks. In **Shift+S**, searching for `5875` matched the third member of stack 17. **Enter** displayed 5902, 5878 and 5875 in that order with 5875 selected. **S** restored the seven-photo grid. All seven originals and their sidecars remained byte-for-byte unchanged.

Run `cargo test --locked -p kehpt --test portable -- preset_review::` to check the [example report](LIGHTROOM.md#version-1-examples) and a relocated project. Check the [preset review](LIGHTROOM.md#review-preset-compatibility) on an installed collection with repeated names, nested groups, mask-only presets and profiles. Compare the selected source files with the resulting project. Check skipped fields against the Lightroom settings and compare photos with reference exports.

A Linux debug build scanned a synthetic collection twice. For each of 1,024 unique titles, the collection contained one Evening template, two identical copies of Daylight and a Daylight variant with only the unsupported profile. Both runs produced the same report with 1,024 entries in each of the usable, duplicate, partial and unsupported categories. This checks classification and repeatability. Measure elapsed time on a release build with real installed collections separately.

Open [Preview settings](LIGHTROOM.md#choose-preview-settings) by keyboard at 640 × 480 and on a high-density display. Try each budget. Scroll a dense contact sheet and return to a settled grid. Watch for repeated thumbnail loads. Clear previews and verify that selection, crop and ratings survive. Save Luma, restart and press H to cycle channels on a colour chart. Verify that clipping warnings and the exported pixels remain identical.

Run the [scope checks](../CONTRIBUTING.md#local-checks). In Fit, switch scopes with Shift+H and return to the histogram with H. Check a neutral ramp and colour bars. Compare an inverted mask with its original selection after cropping, flipping and straightening. Check that showing the overlay leaves the readings unchanged. Move a slider while measuring, switch photos before completion and check for stale traces. Compare skin tones and greys with a calibrated chart on each supported platform.

**R14-02 · [Floating scopes](LIGHTROOM.md#float-scopes-over-the-photo).** Start with a clean Fit preview in Develop. Press **F7**, choose **4** and wait for the spatial measurements. The first switch from histogram-only mode can request one full set of bins. With `KEHPT_PREVIEW_TRACE=1`, record the last `queue` and `stages` lines before moving the panel. Drag it across the photo, resize from each edge and switch back to the inspector. Check for no additional render requests, RAW decodes or sidecar changes. Repeat with a brush selected and check for stray strokes. Verify **Alt + Home** restores a reachable header after shrinking the canvas.

Check the grey ramp, clipping, red, green and blue patches and a selected mask in each layout. Keep the panel still and press **O** to toggle the pink highlight. Compare the plot interiors separately from the photo. On the Linux virtual display, the four-plot test using a synthetic 800 × 600 TIFF and a Point Colour selection covering 9.0% of the preview changed 42,267 pixels in the sampled photo region and none in the sampled plot region. Docking and moving the panel left the edit settings intact. Repeat on calibrated hardware.

**64 MP drag check.** Use the generated Bayer DNG above, Linear colour, +0.35 EV and the four default plots. On Linux with software GL, two CPU threads, the debug desktop at 1,220 × 800 and `KEHPT_GPU_EXPOSURE=1`, the switch to four plots reused the worker base with `decoded=false`. For each run send 240 pointer movements across 220 pixels in one second after pressing the title. Count changes to a sampled horizontal screen line through the title bar within the first second. The three alternating sweeps showed 4, 9 and 10 changes. The worker trace contained zero extra render requests or decodes across all three sweeps. The 60 fps target remains open. Repeat in a release build on GPU hardware and separately measure visible edit to matching plot latency.

**R14-02 · [Point Colour](LIGHTROOM.md#point-colour).** Run `cargo test --locked -p kehpt --test portable -- colour_range::`. The synthetic TIFF includes two identical blues, a nearby blue and a red patch. Compare Fit at native size with full detail and check every pixel outside the selection. With preview tracing enabled, expect a fresh base when switching from the JPEG cache to Point Colour, then a resident hit for the next shift. Repeat on a large RAW and record first selection time separately from later shifts.

In Develop, limit a brush to one blue object, exclude the nearby shade and lower luminance. Compare the mask view with **Measure selected mask**. Toggle **O** and check for identical readings and exported pixels. Undo, redo, reopen and compare the saved samples, limits and shifts. Sync **Mixer** to another photo and check that both photos retain their own local masks. Repeat on a neutral ramp and across the red hue boundary.

Check [manual lens correction](LIGHTROOM.md#correct-lens-distortion) on real grid charts at wide and telephoto settings. The synthetic tests check both directions within one pixel in Fit, detail and JPEG. Measure residual curvature on the real charts. Check the corners for empty pixels after straightening and flipping. Place a repair, mask and RGB pin near an edge, reopen and compare with the JPEG and working TIFF. Sync only the correction to another crop and verify that **Zero distortion** restores the original view.

Exercise [Archive Project](LIGHTROOM.md#archive-and-restore-a-project) on a disposable shoot with two snapshots. Change a sidecar, rename one photo and remove another from the working copy. Confirm the transfer estimate counts only new content. Interrupt a transfer on a test drive, reconnect and recheck. Restore both snapshots into different empty folders and compare relative names and bytes, including masks, XMP and Greycard copies. Verify that a different existing file blocks restore without replacement.

A Linux source-build check used 2,000 synthetic files with 1,250 distinct contents on temporary storage. Changing five small edit files transferred 70 bytes of new content plus the snapshot list. All 2,000 restored names and contents matched. A separate 32-file transfer stopped after its first verified copy, resumed and restored every file. Replacing a directory during a 16-file transfer stopped the operation and left the replacement empty. Returning the original directory allowed a fresh check and completion. Physical disconnects and large RAW files still need field testing.

In [Cull](LIGHTROOM.md#compare-across-bursts), analyse a shoot with two bursts. Filter the shortlist, pin a reference, switch bursts with the bracket keys and check linked 1:1 panning. Click the left pane and rate a candidate. Confirm only the right photo changes. Return to the queue and verify the search, star filter and rating after the switch.

In [Review rejects](LIGHTROOM.md#review-rejected-photos), include two edits of the same photo, a pinned reference and a rejected version outside the search. Check that **Cancel** leaves all flags in place. Clear the rated versions, undo and redo. Wait for saves to finish and reopen the folder. Verify the ratings, excluded versions and original bytes.

Use a shoot with both orientations and a burst. Verify that cached previews fit the native panel without stretching. Return from Review with Esc and check the active thumbnail and scroll position. In Develop, compare both sides with B, hide the inspector and filmstrip with P and F, and switch between RGB, luma and waveform. Check undo, redo, saving and reloading, then repeat on a narrow viewport with reduced motion. Confirm the three sizes of the inspector remain scrollable.

## Native application

Follow [NATIVE.md](../NATIVE.md) on each supported platform. Run `cargo fmt --all --check`, `cargo test --locked --release --workspace` and `cargo clippy --locked --release --workspace --all-targets -- -D warnings`. Stage the release build with `bash script/rust/package_native.sh` using jq. The packaging script installs the staged binary in a temporary folder with an empty PATH, compares it byte for byte and checks startup. The Rust tests exercise an installed copy through guided culling, local review and editing, a proof return and offline browsing. They also check a project without the taste score column and with older five-control edits. Verify hashes and notices, then test the staged executable on a clean machine with no Python runtime. Repeat the media, review, export, install and recovery checks with a copy of an existing project. Record missing features and comparison results in the release evidence.

The **Tests** workflow builds and checks desktop installers independently of the **Python reference** workflow. Both remain required for the legacy PyPI build. The desktop scripts rerun the Rust integration tests against the mounted macOS app, extracted Linux package and installed Windows app. Each workflow invocation starts Kehpt with an empty PATH. The package suite includes a generated DNG, reads it through the bundled LibRaw, edits and moves the shoot, compares the delivered JPEG with the editor download, checks XMP fields and verifies original bytes. The DNG has reduced red sensitivity and lacks a white balance tag. The exported middle grey must remain neutral. To reproduce after the initial workspace tests, set `KEHPT_TEST_PACKAGE` to the absolute directory containing the packaged engine and run the following command from the checkout.

```sh
cargo test --locked --offline --release --workspace --test installed --test workflows -- --include-ignored
```

### Linux AppImage

After `bash packaging/linux/linux.sh`, run `bash packaging/linux/appimage.sh` with squashfs-tools installed. It repackages the tested amd64 DEB. Run `bash packaging/linux/test-appimage.sh` with Docker to check the CLI, engine and desktop window in Fedora 44 as an unprivileged user without FUSE. On a desktop, also launch the file normally and test the file chooser, external drives and browser handoff.

For new releases, generate `.github/desktop/SHA256SUMS` from the verified workflow artifacts in publication order with `sha256sum Kehpt-macOS-arm64.dmg Kehpt-Windows-x64.exe Kehpt-Linux-amd64.deb Kehpt-Linux-x86_64.AppImage Kehpt-Docker-amd64.tar.gz`. RC 7 added the [Fedora-tested AppImage](https://github.com/a45674567/kehpt/actions/runs/49698000617) after publication. Its [separate checksum](../.github/desktop/Kehpt-Linux-x86_64.AppImage.sha256) preserves the original three-file manifest.

### Browser integration on Linux

Build the Rust release engine, install FFmpeg with libx264 and AAC, and use Node.js 20 or newer with Chrome or Chromium that supports H.264. From the repository root, run the following commands. Set `CHROME_BIN` to your browser executable.

```sh
cargo build --release --locked -p kehpt
npm ci --prefix frontend/browser --ignore-scripts --no-audit --no-fund
CHROME_BIN=/usr/bin/chromium npm test --prefix frontend/browser
```

This checks the Develop controls, guided subject masks, freehand strokes, linear and radial masks, keyboard navigation, exposure bracket review, synchronised detail crops and video player against the running Rust engine. The test generates a studio image, a 4,000-frame review project and an MKV clip. It checks scrolling to the last photo, returning by keyboard, filtering, changing decisions and playing across a video section boundary. It removes the catalogue after the run.

### Repeatable large-shoot check

The Linux package test generates 4,000 small JPEGs in 1,000 four-frame bursts. It runs a fresh cull, a second cull using the cache and two selection passes in separate processes. It checks the number of groups, keepers and previews and compares each frame’s group, pick, star rating and reason across passes. It prints timings, a decision fingerprint and the sizes of the database and previews.

```sh
cargo test --locked --release -p kehpt --test scale -- --ignored --nocapture
```

Set `KEHPT_TEST_PACKAGE` to the absolute directory containing an installed engine to test that build. Adjust `KEHPT_BENCH_FRAMES` in multiples of four. Allow room for both originals and previews. Alternate builds on the same machine and compare median timings and the decision SHA-256. A fresh cull starts without a project database. The operating system may still cache file reads.

These 96 × 72 images exercise catalogue work with the Haar backend. Repeat on backed-up camera files for realistic decode costs, memory use, browser latency and culling quality.

#### Local checks ahead of RC 5

On a Linux workspace limited to two CPUs, three alternating runs of the 4,000-frame workload compared the build at `48a0447` with the change in `74d5916`. The decisions matched across the six runs. These medians describe that machine and workload. Use your own camera files to estimate production throughput.

| Operation | Before | After |
| --- | ---: | ---: |
| Fresh cull | 5.24 s | 5.04 s |
| Cached cull | 326 ms | 176 ms |
| Selection only, two passes per run | 536 ms | 85 ms |

The Linux engine also repeated the same decisions over four passes on 8,000 generated frames. A separate manual check used one Canon EOS 40D sRAW CR2, one Nikon D3S NEF and one Sigma SD9 X3F. Each original produced a 320 × 320 focus crop. With guided subject masks and edge refinement enabled, brush strokes and both gradient types on each photo, full-size editor JPEGs matched the corresponding saved-edit deliveries byte for byte. The originals retained their SHA-256 hashes. Rescanning a catalogue with missing Sigma metadata restored the camera details and reused all three previews.

A separate check applied a synthetic linear RGB input ICC to those three RAW files with the packaged Linux engine. At a 1,600-pixel long edge, each proof matched its delivery byte for byte. Changing the profile curve changed each JPEG. The manifests recorded the selected profile digest and the original file hashes stayed unchanged. The package test also checks the neutral ramp in a generated DNG, rejects display profiles and stops mixed-model or non-RAW batches before creating a destination.

After importing the same three files and one test XMP to a library and backup, the Linux package verified all eight files against a separate copy of the summary with both destination folders moved and the card path unavailable. The backup-only check verified four files. Automated checks also cover a lost XMP, truncation, a same-length byte change and duplicate source photos.

This checks file handling on three examples. The matching files establish that the render paths agree. Mask accuracy around hair and other difficult boundaries still needs visual review. Orientation across camera settings, colour accuracy, focus ranking, bracket recognition and keeper recall still need representative shoots. No camera files are included in the repository as part of these checks.

#### Additional RAW formats

The packaged Linux engine read these seven CC0 samples from [raw.pixls.us](https://raw.pixls.us/). Each download matched the repository’s SHA-256. The engine culled each photo on its own, read the camera model and produced matching JPEGs through proof and delivery at a 1,400-pixel maximum edge. The same comparison passed at 960 pixels with a synthetic RGB input profile. All source hashes stayed unchanged.

| Sample ID | Camera | Format |
| --- | --- | --- |
| 1582 | Sony ILCE-7S | ARW |
| 4659 | Canon EOS R6 | CR3 |
| 2726 | Fujifilm FinePix S5000 | RAF |
| 1803 | Olympus E-3 | ORF |
| 1395 | Panasonic DMC-LX3 | RW2 |
| 2239 | Pentax K10D | PEF |
| 8172 | Pentax K-r | DNG |

Rescanning restored the missing camera models for CR3, RAF, ORF and RW2 and kept the cached previews. A separate file listed as DNG (3839) began with a JPEG header and failed RAW decoding. It is excluded from the seven successful checks. Single files cannot establish model-wide compatibility, white-balance accuracy or culling quality.

#### RAW preview recovery

Follow the [camera preview test instructions](../CONTRIBUTING.md#local-checks). Compare the first request, the next request with a warm cache and a request after truncating the cache entry to four bytes. The timings include engine startup. The first request uses an empty project cache and may benefit from the operating system’s file cache.

A Linux debug build using the packaged LibRaw 0.22.0 decoder checked the ten public samples above at a 300-pixel long edge. For every file the cached and repaired JPEGs matched the first render byte for byte. Every original retained its SHA-256 digest. Before the fix, truncating the Canon EOS 40D cache entry produced a successful four-byte response. The same check now returns the complete 28,835-byte JPEG. These are single-file recovery checks. Test larger shoots and physical drives separately.

New project preview entries bind the JPEG checksum to the original path, file size, modification time and preview edge. Earlier plain JPEG thumbnails have no checksum. Kehpt bounds and decodes those files before reuse. A structurally valid older JPEG can still contain the wrong picture. The preview check does not rehash an original or replace [import verification](LIGHTROOM.md#check-imported-files-in-library).

#### RAW framing

A Linux engine staged with the current LibRaw 0.22.0 extension opened the ten public samples above with generated XMP. To repeat, set TIFF orientation 5 and crop the original from 21% to 44% across and 35% to 58% down. For the Pentax K-r DNG, use its 4,288 × 2,848 default rectangle starting at (10, 10) within the active image. Compare the transposed crop of the unedited decode with the full-resolution project detail output.

Nine files matched across all 3,781,190 output pixels. The FinePix S5000 RAF produced a skipped framing warning. The package tests also exercise eight synthetic DNG orientations with an inset crop, an XMP override and a catalog refresh after losing access to the decoder. Compare against independent Lightroom exports before claiming camera-specific framing accuracy.

The Linux source build after RC 11 opened copies of all ten RAW samples with generated XMP containing only `LensManualDistortionAmount`, alternating +43 and −30. Each photo kept its correction through a save and reopen, rendered at a 300-pixel long edge and retained the original RAW and XMP bytes. The test used the RC 10 Linux LibRaw library. Repeat the synthetic geometry and catalog checks with `cargo test --locked -p kehpt --test portable -- manual_lens_correction`. Real Lightroom reference renders are still needed to compare correction strength.

#### Film negative conversion

Run `cargo test --locked -p kehpt --test portable -- negative::` and `cargo test --locked -p kehpt-desktop -- film_`. The simulated strip covers an orange mask, dust on a clear border, clipped and uneven samples, neutral balance on the positive, preview averaging, disabled adjustments and proof comparison. Check that syncing a base alone preserves each destination’s white balance.

On Linux an independent fixture used a 1,536 × 1,024 RGB ramp with a clear border. Each channel’s transmission was its base divided by `(1 + light × (2^(range / gamma) − 1))^gamma`. The base was (0.78, 0.382, 0.167), range 4.5 stops and gamma 0.8. The scan was encoded as an LZW-compressed 16-bit sRGB TIFF. Kehpt measured the border, saved the conversion and reopened the project. Across 4,718,592 channel values read back with libtiff, the maximum absolute linear error against the ramp was below 0.00019. The 16-bit export differed from the sRGB encoding of the float export by at most one code value. The original file was unchanged.

These checks exercise the conversion math. Compare colour casts, skin tones, shadow grain and dense highlights with reference scans of real film. Check sampling on a rotated scan, across frames from a single roll and after changing light sources.

#### Working TIFFs from a folder project

Run `cargo test --locked -p kehpt --test portable -- working_tiff:: crop:: linear_colour linear_ramps` to exercise 1,024 distinct ramp levels, recovery of over-white values after reopening a 32-bit file, ICC profiles, framing, finishing-edit warnings and destination safety.

For an independent check, open a copy of each RAW, turn on Linear colour, set Warmth to +10 and Tint to −6, add two stops of exposure and leave roll-off at zero. Save both [working TIFF formats](LIGHTROOM.md#save-a-working-tiff). Check the dimensions, sample type and embedded ICC header with a separate TIFF reader. Clamp a copy of the linear samples to 0–1, apply the standard sRGB transfer function and round to the nearest 16-bit value. Compare every sample with the 16-bit export and verify the original file digests.

On Linux, libtiff read all six Deflate-compressed outputs and their ICC headers. Across all three photos, the independent conversion differed by at most one 16-bit level per channel. All source digests matched. These checks measure output consistency. Colour accuracy still requires a calibrated target.

| RAW sample | Dimensions | Channel samples above white in the float TIFF |
| --- | ---: | ---: |
| Nikon D3S NEF, NASA ISS030-E-122639 | 4,284 × 2,844 | 79,901 |
| Canon EOS 40D sRAW CR2 | 1,944 × 1,296 | 754,368 |
| Sigma SD9 X3F | 2,266 × 1,510 | 0 |

The Nikon and Canon checks used the system LibRaw. The system decoder could not open this X3F and a stock LibRaw 0.22 build lacked usable camera white balance for it. The Sigma check passed with the Linux package’s LibRaw 0.22 extension and automatic fallback.

#### External editor round trip

Run `cargo test --locked -p kehpt --test portable -- retouched::` to check duplicate returns, saved decisions, reconnected Lightroom virtual copies, ambiguous originals, project moves, over-white TIFF values and rejection of corrupt or mismatched files. The Unix test uses a local stand-in to check that the editor receives exactly one new file path. Run `cargo test --locked -p kehpt-desktop -- delivery::` to check Compare, source identity and inspector widths.

A Linux trial used 2,000 small JPEGs of identical size across 20 folders. Each file had the same pixels and a unique fixed-length JPEG comment. After moving one original, stopping the search left no new edits. The next comparison found the correct photo, importing the result again reused the one saved copy and adding an exact twin blocked the next comparison. Repeat with full-size RAWs on external storage to measure search time.

On Linux a public Canon 40D sRAW copy was developed with Linear colour, Warmth +10, Tint −6 and +0.4 EV. A test editor received a single 16-bit TIFF path containing spaces and an ampersand. ImageMagick rewrote it as an LZW-compressed TIFF. The imported copy matched the external result byte for byte, retained five stars and a keyword and started unflagged. After renaming the RAW and reconnecting its sidecar, importing the TIFF again reopened the same copy. The original RAW, its sidecar and the external result stayed unchanged. After moving the project and taking the external file offline, Kehpt found the renamed source and exported the retouch as a 1,944 × 1,296 JPEG. Check file pickers, application launch and actual editing in desktop retouching applications on each platform.

#### Mixed-camera and pairing trials

On Linux, **Capture time** matched ExifTool 13.25 on all ten public RAW samples below. The Nikon NEF retained its 0.06-second fraction. The Canon CR3 time of 12:21:21.92 at UTC+02:00 became 10:21:21.920 UTC. Repeating the ten inputs across 20,000 version requests gave the same sequence with ten original lookups. Supplying the ten resolved project dates required no original lookups. All file checksums stayed unchanged. Repeat with a full day from several synchronized cameras to check chronology across an actual event.

The Linux engine saved a distinct synthetic clock correction for each of the ten public RAW files. After moving the folder, opening it again, rereading the capture times and reversing the verification request, all ten offsets followed their originals. Every RAW checksum matched and no edit sidecars were created. This checks project portability. It does not establish timing accuracy between camera bodies.

The optional model scan returned the same model names as ExifTool 13.25 for all ten samples. It also produced identical dates and model names for 20,000 requests repeating those files. In a Linux desktop trial, seven public Apollo 11 photos were assigned synthetic times and split between two folders. Matching a selected frame to a pinned reference produced a −3.375-second correction for four versions in the second folder. Applying and resetting the correction left all originals and edit files byte-for-byte intact. This checks the controls and calculation. Real synchronized exposures still need to be compared.

The Linux package processed all ten public RAW files together. Auto-exposure proofs and delivery JPEGs matched byte for byte at an 800-pixel maximum edge. A mixed-camera ICC batch stopped before writing. A 100-file run with ten links per original gave identical scores, ratings and decisions on repeat. This measures repeatability on ten distinct inputs.

For the paired trial, place an 800-pixel JPEG render beside each RAW under the same stem. With `--count 10`, separate file review picked six distinct captures. With `--pair-raw-jpeg`, the same target covered all ten. A staged 50% selection kept five. Export wrote ten sidecars with zero skips. Copying with `--rename "Client-{seq}"` preserved the hashes of all twenty originals and ten sidecars under ten stems. The installed-package test uses a generated DNG and JPEG to exercise ratings, sidecar conflicts, collision suffixes, retry, damaged or absent companions and unpairing.

For [paired import](../NATIVE.md#keep-raw-and-jpeg-together-during-import), run `cargo test --locked -p kehpt --test workflows -- import_pairs::` and `cargo test --locked -p kehpt --bin kehpt -- stopping_after_the_raw`. Check that a stop after the RAW finishes both files and their edits on both drives. Resume must keep the reviewed names and refuse a new stem conflict.

On Linux with the packaged LibRaw decoder, the public CR2, NEF and X3F samples each used the name `IMG_0042` in separate card folders. Each had an 800-pixel JPEG render, a shared XMP and two file-specific XMPs. A selected import with `--pair-raw-jpeg --rename "Shoot-{seq}"` into one folder produced three stems. Cull recognised all three pairs. All 15 files in each destination matched the source hashes, a retry copied zero files and verification passed after moving both destinations and taking the card folder offline. The JPEGs and XMPs were generated. Repeat with camera-written pairs and interrupt a slow physical drive during a write.

Run `cargo test --locked -p kehpt --test workflows -- import_greycard::` for [Greycard file preservation](../NATIVE.md#preserve-greycard-edits-during-import). Repeat the three-camera trial with `--greycard`. Give each of the six photos a unique binary `.gcd` and `.gcd.other` beside it and in `.greycard`. The Linux trial found 24 Greycard files, including 12 alternate edits, in addition to the nine XMPs. All 39 files in each destination matched their source hashes. A fresh retry and a saved selection resume copied zero files. All 78 copies verified after both destinations moved and the source folder went offline. These generated files test preservation only. Check a real project in Greycard before relying on renamed internal references.

Run `cargo test --locked -p kehpt --test workflows -- import_review::` and `cargo test --locked -p kehpt-desktop -- import_check::` for the [Library check](LIGHTROOM.md#check-imported-files-in-library). In a Linux trial the same CR2, NEF and X3F had identical XMP contents and distinct hidden Greycard files. Both destinations moved after a sequence rename. With the card offline, removing the CR2 edit and changing the NEF XMP without changing its length produced exactly two issues and 16 verified files. Each issue pointed to the correct renamed photo and verified backup path. The read-only check left the files untouched. Restoring just the missing CR2 edit from the backup produced 17 verified files and one remaining issue. The newer NEF XMP, all existing files, both sets of RAWs and the logs retained their checksums.

Run `cargo test --locked -p kehpt --bin kehpt -- transfer::verify::restore` to simulate a stop or an edit appearing during staging. For the [restore workflow](LIGHTROOM.md#restore-a-missing-imported-edit), repeat the review with a changed backup, a changed original and a conflicting filename. Each must prevent publication. On a physical drive, interrupt a check and confirm no stale badge or verified result survives the interruption.

A separate test grouped each JPEG with two blurred variants at one-second intervals, with fifteen seconds between sets. A ten-pick cull kept all ten sharp frames. Removing capture metadata from those filenames produced 30 separate groups and nine sharp picks. These are artificial labels. Measure keeper recall against photographers’ choices separately.

For style transfer, use each of the ten auto-exposure renders as input and its Warm render as the reference. Train on nine pairs and hold the remaining camera out, rotating through all ten cameras. Mean CIEDE2000 across the ten trials fell from 3.13 to 1.29 with global curves and 1.28 with adaptive curves. This checks recovery of a built-in look. It gives little evidence of an adaptive advantage or calibrated colour accuracy.

An independent synthetic reference used the 27 COCO photos in the [search trial](#offline-library-trials). Generate a lossless TIFF from each JPEG using ImageMagick with `-colorspace sRGB -sigmoidal-contrast 4x45% -modulate 100,90,100 -channel B -evaluate multiply 0.94 +channel -strip -depth 8 -compress lzw`. Sort by source row, number from zero and split by the remainder after division by three. Train on 18 pairs and evaluate on the other nine, rotating the held-out group. Mean CIEDE2000 was 5.01 before learning, 1.14 with global curves and 1.11 with adaptive curves. All 27 adaptive results improved over the original. Only 14 improved over the global curves. This measures a single fixed colour transform. A photographer's edits could vary substantially across scenes.

#### Noise reduction checks

Run `cargo test --locked -p kehpt-render noise::` and `cargo test --locked -p kehpt --bin kehpt edit::detail::`. Check catalog, preset, 1:1, proof and export agreement with `cargo test --locked -p kehpt --test portable --test installed -- presence --test-threads=1`.

A Linux trial used seven public Apollo 11 JPEGs at a 1,280-pixel long edge (AS11-40-5875, 5878, 5902, 5903, 5927, 5931 and 5948). Decode to 8-bit RGB. For each photo start with a 32-bit unsigned state of 90421. For every channel in raster order update the state with `state = state * 1664525 + 1013904223` modulo 2³². Add `((state >> 16) % 33) - 16` to the sample and clamp to 0–255. Run `kehpt_render::noise::apply` with `[70, 50, 10, 80, 50, 50]`. Compare with the decoded originals before any JPEG re-encoding.

All seven improved. Across 11,230,720 pixels, pooled RGB PSNR rose from 29.10 to 33.63 dB. This measures added uniform noise. Check high-ISO RAW shadows, skin and fabric at 1:1 against independent reference edits before drawing conclusions about sensor noise or Lightroom rendering.

#### Dehaze checks

Run `cargo test --locked -p kehpt-render dehaze::` and the Presence integration tests above. A Linux trial used the same seven [Apollo 11 JPEGs](#noise-reduction-checks). For each decoded RGB channel `c`, round `c × (1 − a) + 255 × a` to the nearest 8-bit value. Apply `kehpt_render::dehaze::apply` at +100 and compare with the decoded original before re-encoding. Pool the squared errors across the seven images.

| Added white haze | RGB PSNR before | RGB PSNR after |
| --- | ---: | ---: |
| 12% | 20.96 dB | 30.17 dB |
| 32% | 12.45 dB | 26.32 dB |
| 8% at the left edge increasing linearly to 44% at the right | 13.59 dB | 17.49 dB |

All 21 comparisons improved. At 12% haze, mean squared error fell by only 25% on AS11-40-5878 versus 88% across the set. The global estimate was less effective with uneven haze. Check real fog, backlight, shadow colour and natural gradients independently against Lightroom exports.

For a separate Linux compatibility check, give each of the ten [public RAW samples](#mixed-camera-and-pairing-trials) a fresh XMP with global `Dehaze="+35"`. Open the folder, confirm the imported value and compare 640-pixel Fit previews at +35, 0 and −35. With the RC 8 desktop LibRaw build all ten produced distinct previews and kept both source and XMP checksums. With the system `libraw.so.23` nine passed. The Sigma SD9 X3F returned −2 at open. Kehpt now reports the missing format support as a possible cause. This checks application of the slider, without assessing camera colour accuracy.

#### Subject edge checks

Run `cargo test --release --locked -p kehpt --bin kehpt fine_strands_on_patterned -- --nocapture`. The test measures mean absolute opacity error near a synthetic wavy boundary with diagonal strands. It compares **Refine edges** with and without **Patterned background** at widths of 512, 1,024, 2,048 and 4,096 pixels. Opacity ranges from 0 to 1.

| Background | Local Linux result |
| --- | --- |
| Three checkerboards at four widths | Mean across 12 cases fell from 0.195 to 0.013. All improved. |
| Two flat backgrounds at four widths | Same error with both settings in all eight cases. |
| Continuous texture at four widths | Three improved. At 512 pixels the error rose from 0.010 to 0.023. |

These patterns isolate edge behaviour. Test actual hair, low contrast and similar foreground and background colours before relying on automatic separation. A preview may sample a different pattern from the full-resolution image.

**Portrait cutout comparison.** A local Rust test composited five public photographic cutouts onto synthetic backgrounds. Compare the upper third of each cutout with its existing alpha channel. Include a pixel if the alpha crosses 50% in any of the four cardinal directions at a distance of three pixels per 512 pixels of long edge, rounded to the nearest pixel. Average absolute opacity errors equally across images. Lower values are better.

| Background | Refine edges | Patterned background | Solid background |
| --- | ---: | ---: | ---: |
| Light grey-beige | 24.2% | 24.2% | 5.7% |
| Dark grey | 38.4% | 38.4% | 7.4% |
| Light with noise | 21.9% | 21.9% | 5.8% |
| Dark with noise | 36.3% | 36.3% | 7.4% |
| Light with noise and a brightness gradient | 24.6% | 24.6% | 22.7% |
| Two-colour checkerboard | 33.0% | 26.8% | 50.8% |

Use RGB (220, 209, 194) and (70, 71, 73) for the plain backgrounds. For checks, alternate the light tone with (135, 124, 103) at the sampling distance above. Add up to five code levels of noise per channel on noisy cases and a 32-level horizontal ramp on the gradient. Place both markers at 20% height, the background at 10% width and the subject at 50% width (44% on the last two portraits). Use 40% feather for both refinement modes and 60% tolerance for the solid colour key. Treat these as development examples. The cutouts helped tune the settings. Their manually edited boundaries do not establish accuracy on original hair, shadows or reflected light.

The [Houlihanmartin](https://commons.wikimedia.org/?curid=140856704) (CC BY 3.0), [Zachary McCune](https://commons.wikimedia.org/?curid=121249578) (CC BY-SA 4.0), [Stansfield PL](https://commons.wikimedia.org/?curid=121249485) (CC BY-SA 3.0), [Eva Rinaldi](https://commons.wikimedia.org/?curid=85636326) (CC BY-SA 2.0) and [Ada de Luca](https://commons.wikimedia.org/?curid=98594786) (CC BY-SA 4.0) file pages give credits and licences. A sixth image had no opaque subject sample and was excluded before scoring. No portraits ship with Kehpt.

#### Mask inspection on main

Run `cargo test --locked -p kehpt --bin kehpt project::inspection` for the linear-light blend and overlapping layers across render strips. Run `cargo test --locked -p kehpt --test portable inspection::` for Fit and native resolution, inversion, cropping and byte-identical exports. The desktop tests in `darkroom::local::inspection` exercise the [view picker and shortcuts](LIGHTROOM.md#inspect-mask-edges).

Two local Linux checks measured display accuracy with public photographs.

- **Lightness and compositing.** Use NASA AS11-40-5903 at 1,280 × 1,249 pixels. The JPEG tested had SHA-256 `24bf4ce093822101801f5ba3cad3f84525a5c6a42927b0a29579581c13c691ce`. Select lightness 25–70 with fade 20, exposure +0.5, saturation −20 and opacity 75%. Independently calculate CIE L* from the unedited sRGB pixels and apply a cubic smoothstep to each fade. All 1,598,720 coverage values agreed exactly, including 327,250 partially selected pixels. Blend the edited sRGB pixels against black and white in linear light using the displayed 8-bit coverage. Each background matched the independent calculation across all 4,796,160 channel values.
- **Saved opacity.** Sample the five portrait alpha channels above at pixel centres on grids with long side 512 and short side rounded to the nearest multiple of 32. Save each grid in a temporary project, reopen it and compare the mask view to independent double-precision bilinear interpolation with clamped borders. Across 4,898,039 pixels, including 70,087 partially selected pixels, the largest difference was one level out of 255. The project preserved all five saved grids byte for byte.

These checks use known selections. Assess automatic subject detection, hair separation and colour spill independently on held-out portraits.

#### Camera profile assessment

Compare the 16-bit RGB input transform before JPEG encoding on a 33 × 33 × 33 RGB grid spanning 0–65535. A local Linux trial used Little CMS 2 with relative colorimetric intent and optimisation disabled as the independent sRGB reference. The two synthetic input profiles used sRGB primaries. For a linear curve, the largest 8-bit channel difference was one level. With a gamma 1.8 test curve, 46 of 107,811 channels differed by two levels. These checks isolate the conversion step. Calibrated camera response, white balance and rendering intent on real scenes remain open.

**DCP decision.** Keep DCP application disabled. [Adobe’s DNG specification 1.7.1.0](https://helpx.adobe.com/content/dam/help/en/photoshop/pdf/DNG_Spec_1_7_1_0.pdf#page=100) describes separate camera calibration, white balance, illuminant interpolation, D50 conversion and hue/saturation mapping steps. The ICC path currently receives white-balanced camera RGB without the full calibration and neutral data needed to reproduce that sequence.

ExifTool inspection of [five public profile files](https://github.com/Beep6581/RawTherapee/tree/ed85e6628fdc7a7ef305cb8c32c7075f70111abf/rtdata/dcpprofiles) found hue/saturation maps in all five. The Nikon D3S and Pentax K-r examples use one illuminant and no forward matrix. The Canon EOS 40D, EOS R6 and Pentax K10D examples use two illuminants with forward matrices. The 40D and K10D also include look tables and large tone curves. Applying a single matrix would drop colour adjustments in every example. No profiles are bundled.

For a first validation case, use the K-r DNG (8172) and a matching profile. Verify as-shot neutral and analog balance, compare the D50 transform and hue/saturation map separately with an independent renderer, then test the dual-illuminant path. Reject unsupported tags that affect rendering and mismatched camera models before output.

### Photo film revisions

Run `cargo test --locked -p kehpt --test workflows -- film`. With FFmpeg and FFprobe available, run `cargo test --locked -p kehpt --test video -- film --ignored` to check recording duration. In **Deliver → Film**, check a two-shot dissolve. Move the shots onto the same track and confirm the conflict names both shots. Resolve it, play the draft and save a new revision. Check that the selected recording remains attached for this session, the range resets and the original timeline still opens. Repeat on a narrow window.

A Linux test used two alternating 32 × 32 RGB PNGs across 1,000 shots of 216 frames each at 60 fps. Reverse their start positions in one revision and swap their track numbers. The draft stream matched the saved cut byte for byte across 216,000 timeline frames. All 1,000 picture runs ended at the expected frame, and the original JSON remained byte-identical. This checks long-timeline ordering and timing with static shots. Real-time playback with full-size photos, mixed-rate footage and sound still needs validation.

### Mixed frame rates

Run `cargo test --locked -p kehpt-render -- camera_rates` to check every frame boundary over one hour at each supported fractional rate. The Film workflow test covers cut rounding and dissolves. With FFmpeg and FFprobe, run `cargo test --locked -p kehpt --test video -- film_fractional --ignored`. Two adjacent ProRes ranges ending at frame 107,892 of a 30000/1001 timeline should cover exactly 48,048 audio samples across their 30 frames.

With Bloodshot on PATH or selected via `KEHPT_BLOODSHOT`, run `cargo test --locked -p kehpt --test bloodshot -- --ignored`. Use an FFmpeg build with libx264 and `reset_sar`. Three 1.001-second clips recorded at 24000/1001, 30000/1001 and 60000/1001 should form a 90-frame 30000/1001 film. Export frames 25 through 64. The test expects five red frames, 30 blue frames and five green frames.

A longer Linux check with Bloodshot 0.1.1 and FFmpeg 9.1 used three 64 × 64 videos with the same colours and respective frame rates. Each lasted 1,001 seconds. The assembled film contained 90,000 frames over 50 minutes and three seconds. Twenty-frame exports beginning at 29,990, 59,990 and 89,980 preserved the expected colours on every sampled frame and the exact output rate. This covers constant-rate source files and late seeks. Check motion cadence, variable-rate footage and recorded sound separately on real camera files.

### Recording playback

With FFmpeg and FFplay on PATH, run `cargo test --locked -p kehpt-desktop --bin kehpt-desktop -- --ignored preview_seeks_the_recording`. The test uses SDL’s dummy audio output. It seeks 400 ms into a stereo WAV with a single impulse at 500 ms. Check that the impulse lands at sample 4,800 in the 48 kHz preview and that the audio clock reaches the selected end. The extra half second of silent buffering belongs only to playback.

A Linux check with FFmpeg 7.1.5 compared the decoded stereo preview with PCM extracted from ProRes exports of the same range. A 750 ms recording contained a single impulse at 500 ms, and each export ended at one second. The selected audio matched sample for sample in all four cases, excluding the player’s extra silent buffer.

| Input | Frame rate | First frame | Cue position at 48 kHz |
| --- | ---: | ---: | ---: |
| FLAC | 24 | 6 | 12,000 |
| WAV | 25 | 10 | 4,800 |
| MP3 | 30 | 12 | 4,800 |
| AIFF | 60 | 18 | 9,600 |

On a physical audio device, attach a recording with a known cue and place a cut at the cue. Test **Preview sound** on a saved range and after moving the shot in **Edit Shots…**. Pause, change the playhead and resume. Check the cue against a rendered ProRes range. Leave Film while playing and confirm the sound stops. Remove the recording and check that **Play** still works without FFplay.

### Camera video checks

Run `cargo test --release --locked --workspace --test video -- --ignored` on Linux with FFmpeg and FFprobe. Use a build with libx264, 10-bit libx265, ProRes, DV, MPEG-2, AAC, MP2, AC-3, bwdif and libvidstab. Generated clips cover a 20-second seek into interlaced H.264 AVCHD, progressive export with audio, 10-bit SDR HEVC and ProRes conversion, and refusal of PQ and HLG tags. Repeat with camera recordings, including long takes and fast motion, before claiming field coverage.

The widescreen test generates a DV file and an MPEG-2 transport stream with 720 × 576 frames, a 16:9 display ratio and opposite field orders. A black rectangle alternates between fields. Average brightness differences between adjacent rows in its centre must exceed 50 levels before processing and fall below 5 in both preview and export. Check the 640 × 360 thumbnail, audio, progressive output, display ratio and unchanged source. The small MPEG-2 file tests the M2T container. Repeat on actual HDV captures before claiming full HDV compatibility.

A separate Linux check used 720 × 480 NTSC DV with 8:9 pixel aspect ratio and 4:1:1 chroma sampling. The JPEG measured 640 × 480. FFprobe reported 4:3 display, progressive H.264 at 30000/1001 frames per second and AAC audio in the MP4. The source SHA-256 matched after export.

On main, run the video test named `synced_roll_correction` with FFmpeg 6.1 or newer and the sendcmd and rotate filters. The 24 fps chart rotates by 0.04 radians at 2 Hz. The variable-rate case drops one in five frames. A 200 Hz GCSV log starts 125 ms before the clip. Check the mean absolute difference between successive greyscale centre crops, the frame times, picture duration, audio presence, log hash and unchanged originals. An offset beyond log coverage must stop before publishing. On Linux with FFmpeg 7.1.5 the mean frame difference fell from 1.454 to 0.503 levels for the 72-frame clip and from 1.713 to 0.418 for the 57-frame clip. The picture durations remained 3.000000 and 2.958333 seconds, respectively. Dropping the first clip into the desktop app displayed a 4:3 source frame, 320 × 240, H264 and 0:03. This simulates pure roll with known alignment. Check mounting, sensor drift, lens distortion and other axes on a real camera.

Automatic timing compares roll measured on 128 × 128 centre crops with integrated gyro rates. It tests 1 ms offsets from 0 to 2,000 ms that cover the entire clip. It requires at least 24 usable frame pairs, comparable motion amplitudes, a correlation of at least 0.85 and a lead of at least 0.10 over candidates 50 ms or more away. These are experimental cutoffs. The score is a correlation coefficient, not a probability.

The Linux engine matched the 125 ms offset on both charts. A separate trial used two generated photos in 180-frame clips, 1,280 × 720 and 720 × 1,280 at 30000/1001 fps. Sum three sines at 2.13, 3.81 and 8.2 Hz with respective amplitudes 0.021, 0.011 and 0.006 radians. Add a steady 0.001 rad/s roll. Write a 200 Hz log with orientation `YZx` and the negated angular velocity on sensor X, starting 200 ms early. The match recovered 200 ms on both. All four automatic MP4s matched the corresponding manually timed outputs byte for byte. A deliberately unrelated translation clip stopped without creating a delivery folder. Setting the offset manually to 300 ms increased measured jitter on both photographic examples. Test real sensor noise, drift and moving subjects before relying on this mode.

#### Three-axis correction

Run `cargo test --locked -p kehpt --test video -- three_axes:: --ignored --nocapture` with FFmpeg 6.1 or later, including perspective, v360, sendcmd, libx264 and AAC. The test projects rays onto a stationary chart using an independent rotation formula. The GCSV axis order is `Yzx` and the log starts 125 ms early. The 320 × 240 source has a 90° horizontal field of view. Check that picture timing, sound and source checksums survive, the output has no black edges and invalid or excessive crops publish nothing.

On Linux with FFmpeg 7.1.5, the mean absolute difference between successive 240 × 160 greyscale centre crops was as follows. The percentages give the total fraction removed from each dimension.

| Chart | Frames | Before | With v360 | With perspective | Crop |
| --- | ---: | ---: | ---: | ---: | ---: |
| Pitch | 48 | 18.200 | 0.429 | 0.437 | 9.74% |
| Yaw, variable rate | 38 | 20.006 | 0.526 | 0.533 | 8.92% |
| Combined rotation, variable rate | 38 | 16.524 | 0.389 | 0.416 | 10.70% |

The renderer changes after 512 frames, or earlier for images under 65,536 pixels. The lower limit is one frame per 128 pixels. This limits FFmpeg’s cost of parsing all eight coordinate expressions on every frame. The colour-bar test at 192 × 128 reaches that limit at 192 frames. Check that a 193-frame export switches from `perspective` to `v360`, keeps the same crop and differs by less than three levels on average over the shared YUV420 samples. On Linux the average difference was 1.18 levels. Both exports should contain only the movie and manifest.

A separate 96-frame test used a 480 × 300 calibration chart at 24 fps. Apply yaw, pitch and roll in that order with sine amplitudes of 0.032, 0.025 and 0.037 radians, frequencies of 2, 4 and 3 Hz, and phases of 0, 0.3 and −0.4 radians. Use the body rates of that combined rotation in an XYZ log at 200 Hz, starting 300 ms early. With a 90° horizontal view, Kehpt kept 81.09° after a 14.45% crop per dimension. Two coloured markers still showed some residual tilt. The standard deviation of their angle fell from 1.50° to 0.32° across the 96 frames.

Repeat on a rigidly mounted camera with measured horizontal view and a static background. Check that steady pans continue through the first and last frames, inspect straight edges for warping and compare with roll only. Test wide and narrow lenses and known sensor orientations. The synthetic check does not establish performance on real handheld footage.

#### Calibrated fisheye export

For [lens profile import](../NATIVE.md#use-a-gyroflow-lens-profile), run `cargo test --locked -p kehpt --bin kehpt -- video::gyro::profile` and `cargo test --locked -p kehpt --test video -- lens:: --ignored --nocapture`. Use FFmpeg with PGM decoding, movie, scale, remap, perspective, libx264 and AAC. Check that wrong dimensions, malformed coefficients, digital lens settings, a changed profile or a request combining a profile with an explicit field of view cannot publish an export.

The Linux test generates a fisheye recording of a stationary chart with the optical centre offset from the image centre. The test camera solves the distortion equation numerically. The renderer projects in the opposite direction using the four coefficients from a local profile. Compare every output luma sample against an ideal rectilinear chart at the reported final angle. With FFmpeg 7.1.5 the average absolute error across 19 variable-rate frames at 192 × 128 was 0.98 levels with perspective and 2.60 with v360. The horizontal view after stabilisation was 77.90°. Check both chroma planes, edge fill, audio, a full one-second picture duration and unchanged clip, sensor log and profile bytes.

A separate compatibility check used the public [Hawkeye SplitV5 profile](https://github.com/gyroflow/lens_profiles/blob/f93bef657d34fa5700a9fc68f5db00bbc370d0b2/Hawkeye/Hawkeye_SplitV5_2K.json) with three uniform 2560 × 1440 frames at 60 fps and a generated yaw log. The rectified view was 95.29° and the final view was 92.81°. All 11,059,200 luma samples measured 205, including the corners. This checks profile parsing and edge coverage. No camera recording or calibration data ships with Kehpt. Repeat on real footage with straight lines across the field, checking the exact recording mode, edge curvature, colour fringes and export time.

#### OpenCV Standard export

Run the same lens unit and export tests as for fisheye. Check four, five, eight and twelve coefficients against OpenCV 4.10 `cv::projectPoints` with identity pose. The unit fixture supplies two off-axis rays, one central ray and an off-centre camera matrix. Reject conflicting model declarations, unsupported coefficient counts, invalid radial limits and calibrations that fold or become singular inside the minimum view.

The Standard export test constructs a 192 × 128 chart with twelve coefficients. It solves for the incoming rays by fixed-point iteration and compares every rendered luma sample with an ideal chart. On Linux with FFmpeg 7.1.5, the 19 variable-rate frames retained a 75.34° horizontal view with an average absolute error of 0.91 levels. Verify the one-second picture duration, audio, colour planes, unchanged sources, model name and absence of temporary files. A calibration with a pole in the image must leave no output folder.

A separate four-second test used OpenCV 4.10 `undistortPoints` to generate all 144,000 rays for a 480 × 300 Standard lens with twelve coefficients. Reprojecting them with OpenCV gave a maximum difference below 0.000001 pixels. In the 96-frame side-by-side clip, the standard deviation of the marker angle fell from 1.50° to 0.31°. The final horizontal view was 64.63°. Repeat on real camera footage before relying on this result.

#### Compare three-axis render times

Time the complete CLI export, including verification, with the same input files and separate empty destinations. First use stock FFmpeg. Then use a local test wrapper that reports the perspective filter as unavailable during the two-frame probe and forwards all other calls to the same binary. Check that `gyro.renderer` changes and the rest of the gyro manifest stays identical.

One paired run on a two-vCPU Linux worker with a debug build and FFmpeg 7.1.5 gave these wall times. Treat them as a diagnostic. Retest a release build on the target machine before estimating throughput.

| Synthetic input | v360 | Perspective |
| --- | ---: | ---: |
| 96 frames at 480 × 300, fisheye chart with simultaneous pitch, yaw and roll | 16.90 s | 6.67 s |
| 3 frames at 2560 × 1440, uniform field with the Hawkeye profile | 8.65 s | 5.16 s |

On the 96-frame chart, mean absolute change between successive centre crops fell from 30.84 levels to 8.34 with perspective and 8.35 with v360. Some residual tilt remained. The three-frame test checks setup cost and coverage only.

#### Linear clock drift

Run `cargo test --locked -p kehpt --test video synced_roll -- --ignored --nocapture` with FFmpeg and FFprobe. The drift test generates a 30 fps chart with three varying roll frequencies, drops one frame in five and keeps 385 frames spanning 16 seconds. A 500 Hz log starts 200 ms before the first frame. Compare a fixed offset, a manually supplied change in offset and an automatic match. Check that the log and source are unchanged, all timestamps agree to within 1 ms, audio remains present and invalid settings produce no destination.

The optional matcher samples up to 121 frames in each of three separate windows near the start, middle and end. Each motion match must pass the same correlation and ambiguity checks as single-offset matching. The middle offset must agree with the line between the outer matches to within 10 ms. After fitting both endpoints, all three correlations must be at least 0.85 and the fitted offsets must stay within 10 ms of the independent matches. The allowed rate difference is at most 5,000 parts per million, capped at 1,000 ms total drift.

On Linux with FFmpeg 7.1.5, the matcher recovered the 200 ms start and both changes exactly. The table shows the mean absolute change between successive greyscale centre crops. Lower values indicate less movement on this chart.

| Log drift | Uncorrected | Fixed offset | Manual drift | Matched drift |
| --- | ---: | ---: | ---: | ---: |
| −60 ms | 1.188 | 1.014 | 0.425 | 0.425 |
| +60 ms | 1.188 | 1.006 | 0.427 | 0.427 |

A separate Linux trial used a public Apollo 11 photograph (AS11-40-5903) animated with the same roll function, 640 × 480 square pixels and all 481 frames retained. The match recovered 200 ms at the start and +16 ms of drift. The input clip and log hashes were unchanged. Adding an 80 ms offset jump to the middle section of that log stopped delivery without publishing a folder. A separate chart run with synchronised clock rates reported zero drift.

Repeat with real sensor timestamps and handheld camera footage. Check for timing jumps between the sampled windows, subjects moving independently of the camera and digital stabilisation already applied by the camera.

### Full-resolution rendering

The Rust installer suite culls and develops landscape and portrait JPEGs at 48 megapixels, with LightCraft vibrance, shadows, highlights, vignette and grain enabled. It compares original bytes, dimensions, channel order and edge darkening. Both orientations run serially. Each render uses a fresh process with an empty PATH. No Python interpreter or renderer helper is required.

To repeat only this check against an installed build, set `KEHPT_TEST_PACKAGE` to the absolute folder containing the installed engine. Use the Rust toolchain from the repository root.

```sh
cargo test --locked --release -p kehpt --test installed full_resolution_delivery -- --ignored --nocapture
```

The printed times include decoding, adjustments, encoding and delivery to disk. They exclude chart generation and culling. Check representative RAW files and measure peak memory separately on each target workstation.

### Desktop upgrade and rollback

After building each installer, `packaging/common/prepare-upgrade.sh` downloads the published Desktop RC 1, RC 3, RC 4 and RC 9 installers and verifies their pinned SHA-256 digests. It stages all four previous installers, the new installer and a standalone Rust test executable under `build/upgrade`. A failed checksum stops the job before the previous package runs. Keep this baseline independent of the desktop publication manifest.

The native workflow exercises upgrade, rollback and reinstallation separately for each baseline. A disposable project persists across all four phases of each cycle. The Rust check requires the expected engine version at every step. It creates a DNG, a human rating, a saved edit, a gallery and a tagged catalogue album in the starting version. Each version must preserve the original bytes, read the other version’s XMP, find the tagged album and render the returned proof selection exactly like the editor. Repeating the same version must produce the same JPEG. After removing the app, check that the photo and both databases remain.

Each phase also creates a fresh chart project with a sharp frame, a blurred version and two clipped exposures. The only keeper must be the sharp frame. The harness compares the decoded RGB values after exposure, shadows and vignette adjustments against the baseline render. A mean absolute difference greater than one 8-bit level fails the check. The chart catches pipeline regressions. Keeper recall on client shoots and camera-specific colour still need independent validation.

- On macOS the check copies the signed bundle to a private Applications directory, ejects the DMG and opens a window after each change. The signature is ad hoc. Gatekeeper and Apple notarization still require separate validation.
- On Windows a disposable GitHub-hosted runner runs the per-user installers and uninstaller. The desktop startup check verifies the engine. Each installer, startup check, project test and uninstaller has a 60-second limit. If one stalls, check the baseline, phase and executable in the job log. Installer failures also print the last 25 lines of the Inno Setup log when available. Interactive window behavior, file dialogs, SmartScreen and signing still need a Windows workstation.
- On Linux a fresh Ubuntu 24.04 container uses APT to install both packages and remove Kehpt. The test runs the app as an ordinary user on a virtual display, checks that Python is absent and runs both installed workflow suites after upgrading. RC 3, RC 4, RC 9 and the candidate must find their bundled RAW decoders without an environment override. To reproduce after staging, run the following from the repository root.

```sh
for baseline in rc1 rc3 rc4 rc9; do
  docker run --rm -i -e KEHPT_UPGRADE_BASELINE="$baseline" \
    -v "$PWD/build/upgrade:/trial:ro" ubuntu:24.04 \
    bash -se < packaging/linux/upgrade-linux.sh
done
```

## Desktop distribution

Only publish desktop previews from a verified main commit. Use a dedicated `desktop-*` prerelease tag, download the three desktop artifacts for that commit, verify the installers and attach individual DMG, EXE, DEB, AppImage, Docker archive and SHA256SUMS files. The PyPI workflow only verifies version tags beginning with v. Check installation and removal on clean machines, GUI launch, file permissions, RAW compatibility and update recovery before promoting a release. Apple Developer ID signing, notarization and Windows signing remain release gates.

## Reproduce the Python reference on a clean checkout

Use a fresh environment, Python 3.10 or 3.12, and the native libraries listed in the README.

```sh
python -m pip install --upgrade pip build twine
python -m pip install ".[dev]"
python -m pip check
KEHPT_FACE_BACKEND=opencv python -m pytest -q
python -m build
python -m twine check --strict dist/*
```

Repeat in a separate environment with `.[dev,phase2,search,speech]`. Test the wheel outside the checkout, including `kehpt --version`, `kehpt library browse` and a gallery export. Inspect the library, transcript, editor and proof templates in the installed package. Confirm a tag matches the package version, including the leading v, before any GitHub Release. The release workflow runs the test matrix and Twine checks before the PyPI trusted publishing job. Publishing requires the repository's PyPI environment and trusted publisher registration.

### Optional Python reference renderer checks

Run these only to check the legacy Python-to-Rust RGB pipe. Install Rust 1.83 or later with rustfmt and clippy. Run these checks from the project root.

```sh
cargo fmt --all --check
cargo test --locked -p kehpt-render
cargo clippy --locked -p kehpt-render --all-targets -- -D warnings
cargo install --locked --offline --path crates/lib/kehpt-render
python -c "from kehpt.native import executable; assert executable() is not None"
python -m pytest -q tests/test_develop.py
```

Open a project edited before the Rust stage was introduced. Check the saved look, exposure, contrast, saturation and face softening. Compare a browser preview and JPEG download with `--saved-edits` and try `--match-edit ID`. Test low and high resolution, both orientations, neutral settings and extreme slider values. Verify a missing helper blocks only the effects that require it. Measure memory usage with large sensor files, including the host's RGB buffers. Confirm binary hashes and license notices in the per-platform CI artifacts. The standalone Python reference still requires the renderer for advanced controls.

From an installed checkout run `python script/rust/benchmark_renderer.py 8000 6000` and repeat with the dimensions reversed. Run each in a new process to isolate the high-water mark. The numbers include the Python process, input, output and transfer buffers. They exclude the separate Rust process, RAW decoder and JPEG encoder. Linux and macOS report peak resident memory. Record elapsed time and memory separately for an entire shoot on the target machine.

## Optional native model checks

1. Install the [native optional dependencies](../NATIVE.md#format-and-model-dependencies) for ONNX Runtime, FFmpeg, FFprobe and whisper.cpp. Run `kehpt setup --search --speech` online, then disconnect network access. Use a temporary catalogue via `KEHPT_CATALOG` and a copied test source. Include a few distinctly different photos renamed to neutral filenames, a spoken recording, a video with speech and a silent clip.
2. Run `kehpt library scan SOURCE --name Test --depth light --semantic`. Repeat with `kehpt library index-photos` and verify zero additions. Search by description with `kehpt library find "a cup of coffee" --semantic --save Coffee` and rerun with `kehpt library find --bin Coffee`. Record top results and incorrect matches against known subjects.
3. Run `kehpt library transcribe Test` twice. Verify speech and silence counts and cache reuse. Search for a known phrase. Open the corresponding transcript in the browser and check playback from a timestamp. Review word errors, alignment, memory use and processing time for long clips in the intended languages.
4. Disconnect the source and repeat both searches. Verify transcripts and cached previews work offline. Reconnect, change a test file and rescan. Confirm its old result disappears before reindexing. Check interrupted indexing, a damaged model, a file without audio and a missing decoder.

### Offline library trials

A local Linux trial used three sample photos (cat, coffee and rocket) and six labelled CLIP descriptions. All six ranked the expected photo first. The report was identical after disconnecting the source. With only three candidates, this tests the workflow and gives little evidence about search quality on a real drive.

A larger local check used the first 100 rows of the [COCO-Caption validation split](https://huggingface.co/datasets/lmms-lab-encoder/COCO-Caption), retaining all 27 photos with licence ID 4 or 5. Use numeric row filenames and the first five reference captions per image. Score each prompt against its originating photo using semantic search with `--k 5`. The intended image ranked first for 102 of 135 captions and in the first five for all 135. Results were identical offline. This small collection has few similar scenes and only one labelled match per prompt.

A separate run used Whisper Tiny with English selected and five English sentences synthesised with FFmpeg’s Flite voices. Each voice read the same 47 words. The transcription contained 59 word errors out of 235 reference words (25.1%). Errors varied by voice, with 3 for slt, 21 for kal, 2 for rms, 2 for awb and 31 for kal16. Treat transcripts as search aids and check the recording before quoting it. Natural speech, noise and People rankings need separate evaluation.

A separate English speech test used the 73 FLAC files and transcripts in the [LibriSpeech clean validation subset](https://huggingface.co/datasets/hf-internal-testing/librispeech_asr_dummy/tree/5be91486e11a2d616f4ec5db8d3fd248585ac07a/clean) from [LibriSpeech ASR, Panayotov et al.](https://huggingface.co/datasets/openslr/librispeech_asr) ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)). The Linux package with Whisper Tiny and `--language en` returned 141 word edits over 1,169 reference words (12.1%). Twenty clips matched exactly after tokenisation. All 73 had output, all were cached on repeat and the evaluation was unchanged with the source disconnected. This is one reader in three chapters. It does not estimate performance on conversations, music, room noise or other languages.

Concatenating the same clips in filename order within each chapter produced three recordings of 145, 135 and 201 seconds. There were 108 word edits (9.2%). Adding pink noise at a 10 dB signal-to-noise ratio raised this to 195 edits (16.7%). Generate mono 16 kHz pink noise with FFmpeg's `anoisesrc`, seeds 500 through 502 in chapter order. Scale each recording to 80% amplitude, set noise RMS to the scaled recording RMS divided by √10 and check the mix for clipping. Both reports repeated offline. This controlled comparison leaves room echoes, cross-talk and music untested.

For a desktop batch check, use a fresh catalogue with three photos and five short recordings. Choose the tool files directly, use a batch size of two and repeat both actions. The remaining preview counts should be 1, 0, 0. Remaining speech counts should be 3, 1, 0, 0 with 0, 2, 4 and 5 cached. Verify the search results, then disconnect the source and repeat the searches. Use a deep scan with FFprobe to test the video-only skip separately.

On an isolated loopback WebDAV server, rclone read a JPEG and a 7.7 MB H.264 clip. Three byte ranges matched the source exactly, including a range crossing 4 MiB. Chromium displayed the photo and resumed playback after seeks to 21, 1 and 17 seconds. No catalogue was created. Repeat against live accounts to assess provider limits, latency and reconnect behaviour.

A separate authenticated loopback WebDAV trial confirmed that a stopped server and revoked credentials blocked access. After rotating the password in the local rclone configuration, refreshing the same session returned the original preview and invalidated the old media handles. No catalogue was created. This only exercises password authentication. Provider-managed OAuth renewal still needs a live trial.

For an offline People check, render five tonal variants each of two public-domain paintings (*Mona Lisa* and *Girl with a Pearl Earring*). Haar detected the ten expected faces plus two background regions. After manually excluding those regions and labelling the crops by painting, the top result matched the painting in all ten cases. Rankings repeated with the source disconnected. This small near-duplicate test cannot measure identity recognition on photographs.

A live read-only trial used the anonymous Internet Archive rclone backend and [Big Buck Bunny](https://archive.org/details/BigBuckBunny_328) (`BigBuckBunny_512kb.mp4`). Three 1,024-byte ranges starting at offsets 0, 34,068,700 and 4,051,234 matched direct downloads. Chromium resumed at 23, 451 and 125 seconds without creating a catalogue. Account sign-in and token renewal remain untested.

## Review and delivery checks

1. Open a kept frame in review, choose Develop, compare to the original, save and reload. Test a stale save from a second tab. Download a JPEG and compare it with `kehpt develop SHOOT Individual --saved-edits`. The preview and face smoothing can vary with render resolution.
2. Export a second batch using `--match-edit ID`. Check unedited frames and previously edited frames. Confirm individual project settings did not change.
3. Create a proof gallery with `--saved-edits`. Open it with `kehpt proof PROOFS`. Favourite a subset, reload and download the list. Run `kehpt develop SHOOT Delivery --saved-edits --favourites favourites.json`. Compare delivered IDs and hashes against the selected photos. Try an unrelated gallery, a forged filename and a changed original on a disposable copy. Verify each fails before output.
4. Track a repair across a burst containing small movements, a turned subject, a flat wall and a frame with saved edits. Inspect the matched positions in the delivery manifest and compare the JPEGs with an untracked run. Check all proposed changes at full resolution.
5. Compare project RAW and sidecar hashes before and after editing. Preserve the project database for future proof returns.

## Before general availability

- Confirm the Linux, macOS and Windows CI jobs for the exact release commit. Test on a clean Mac and Windows workstation, including MediaPipe setup, browser launch, file permissions and editor hand-off.
- Use a backed-up real shoot from each supported camera family. Compare orientation, white balance, focus ranking, blink false positives and keeper recall with a photographer's delivered files. Record the camera, sample size and [strict evaluation](../NATIVE.md#measure-a-shortlist-against-delivered-photos) for the same shortlist target with and without variation protection. Include low light, mixed RAW/JPEG and rotated TIFFs.
- Import from removable media to separate primary and backup volumes. Check the manifests against independent hashes. Exercise cancellation, unplug, duplicate filenames, case-insensitive volumes, low disk space and a resumed run. Compare source and foreign XMP hashes before and after.
- Benchmark cold and incremental scans, peak memory, disk usage and browser latency at the largest intended library size. Check that offline browsing still works after disconnection. Test reconnection at the original mount point.
- Open exported XMP in the target Lightroom and Capture One versions. Verify star, label and pick interpretation. Inspect developed images and proofs for colour shifts, unwanted smoothing, metadata and privacy. Review the entire client folder before sharing.
- Review native component and model licensing, dependency advisories and installer signing before distributing bundled binaries. The desktop preview includes LibRaw. Account-based hosting remains unavailable.

## Recovery verification

Repeat [the move procedure](../NATIVE.md#move-a-shoot-or-reconnect-a-drive) with a backed-up project and a deep-scanned catalogue. Compare IDs, ratings, corrections, saved edits, returned favourites, previews, albums, tags and transcripts. Replace one test file with a different file of equal size and timestamp. Confirm the check fails and stored paths are unchanged. Restore the original. Stop a location check and verify no backup or updated links appear. Check again, compare the displayed paths and file counts, then change the destination and confirm Reconnect disappears. With a second disposable catalogue, rescan after removing one original and confirm the previous dry run’s `--expect` token fails before creating a backup. Repeat with a current check, reconnect and try restoring the SQLite snapshot on a separate copy.

## Operational limits and recovery

Close all Kehpt processes before backing up a project or catalogue. Preserve the project directory, including hidden databases, local profiles, sidecars and any SQLite WAL files. Preserve the catalogue directory separately. Use stable project paths. Manual decisions and catalogue tags are keyed to files by path, so avoid replacing a photo with a different one of the same name. Only open trusted projects and local model files.

On a disposable card, include a repeated frame, two sidecar styles and different files that would receive the same name. Confirm a dry run writes nothing. Change a reserved backup path after the plan is shown. Confirm the import stops, the existing file survives and `copy_log.csv` identifies the error. Compare both CSV headers with the reference importer. Retry and verify that earlier copies pass SHA-256 checks and the backup conflict gets a separate name.

For an interrupted verified transfer, inspect the manifest and source hashes, fix the storage problem, then rerun. Import and gather reuse identical files. Keep the original card until independent copies are confirmed. A failed development run can leave a partial output folder with `completed: false`. Choose a fresh destination on retry. If reverting, install the previous known-good revision in a new environment and restore the pre-upgrade project backup. Keep new exports and the separate library until verified.

To publish an approved desktop preview, update the notes and SHA256SUMS under `.github/desktop` from the verified installers in macOS, Windows and Linux order. **Updating preview.json on main requests public prerelease publication.** Set the source commit and successful Tests push run ID, a new desktop tag and title. The desktop preview workflow verifies the source and file hashes before creating the release. A manual run retries the current manifest. Published releases are never overwritten.

If the workflow cannot create a tag for an earlier commit, push the verified source tag, create a prerelease draft with the exact manifest title and specify its numeric `draft_id` in the preview manifest. This mode requires the tag to point directly at the tested commit. It can resume missing uploads. It checks every remote digest and refuses extra or replaced files. Omit `draft_id` for the next new release.

## XMP reader checks

On Desktop RC 2, ExifTool 13.25 read these values after three successive manual decisions on the same frame.

| Decision | Rating | Label | xmpDM:pick |
| --- | --- | --- | --- |
| Keep | 5 | Green | 1 |
| Reject | 0 | Empty string | -1 |
| Rate again | 4 | Green | 1 |

GExiv2 0.14.3 with Exiv2 0.28.5 returned `-1` for the empty reject label through `get_tag_string`. Changing the adjacent pick value to `0` made the reported label change to `0`. The sidecar itself contained an empty label. Confirm the results in Lightroom Classic and Capture One, including clearing an existing colour label, before marking that round trip verified.

### Lightroom XMP folder import on main

On Linux, the public [Lightroom 4.4 XMP example from JPhotoTagger](https://github.com/ebaumann/jphototagger/blob/6e5eb843f31ce9c204a2d6011ecef21776cbe6ba/DeveloperSupport/xmp/Lightroom_4.4.xmp) was paired with a generated JPEG to check metadata independently of RAW decoding. The title, caption, original capture time with offset, three-star rating, accented label and both keywords matched the source. The flat and hierarchical keyword lists produced two entries in total. Exposure came through at −2.90 EV. The seven calibration values matched, including shadow tint at +18, red hue at −27 and blue saturation at +48. After a pick and reopen, those fields and the pick were intact. The JPEG and XMP remained byte-for-byte unchanged.

Kehpt reported 40 skipped fields for this pairing, including lens corrections, profile information and framing. This check covers metadata and slider values only. Compare renders using the matching original and an independent Lightroom export before judging colour or crop fidelity.

Run `cargo test --locked -p kehpt --test portable -- xmp::` for synthetic checks covering multiple RDF subjects, translated preset labels, conflicting decisions and an XMP change during the first edit.

### Legacy Lightroom preset checks on main

On Linux, ten public Develop presets were imported under unrelated filenames. Six came from [Fredrik Averpil’s legacy Lightroom presets](https://github.com/fredrikaverpil/photography/tree/9350e95d0fc80af4687ec6c112fb9350d4d36759/Lightroom/Presets/Legacy) and four from [xguox’s Lightroom collection](https://github.com/xguox/Lightroom-Presets/tree/8ce03ba2332e2c8e5936a82b7e5d04faff3177bb). Each displayed title and Clarity value matched the source, as did all 40 point curves across the RGB, red, green and blue channels. Moving the project and removing access to the source presets preserved the imported settings. All ten presets produced distinct 320-pixel previews on a copy of NASA’s Nikon RAW frame ISS030-E-122639 with the system LibRaw library. For each preset, the preview before saving matched the reopened preview byte for byte. Both RAW checksums stayed unchanged.

Nine templates supplied all seven Calibration adjustments. Each of the 63 values matched the source. Disabling Calibration changed the RAW preview for both presets with nonzero adjustments. Each template had 3–26 skipped fields.

A separate check applied just the seven values from the Lightroom 4.4 example to a fresh copy of the same NASA RAW. At 1:1 (4,284 × 2,844), the edited RGB pixels differed from the initial render and matched exactly after save and reopen. Turning off Calibration restored the initial pixels exactly. Neither RAW file changed. This verifies consistency within Kehpt. Compare actual photographs with Lightroom exports before judging visual fidelity.

Run `cargo test --locked -p kehpt --test portable -- partial::` for the synthetic catalog and preset tests, including quoted text, nested corrections, damaged colour curves and project moves. Run `cargo test --locked -p kehpt-desktop -- preset_search` to check keyboard selection between presets that share a title.

### Automatic mask checks on main

Run `kehpt setup --subject --matting` with curl installed. Use a trusted ONNX Runtime shared library supporting API 20. For the [five credited cutouts](#subject-edge-checks), composite each onto RGB (220, 209, 194) and onto the motorcycle photo in row 18 of the COCO validation subset from the library trial. Fit the portrait to a maximum long edge of 1,300 pixels, stretch the background to those dimensions and write JPEGs at quality 96. Keep reference alpha channels outside the project.

On Linux, the Rust editor processed each JPEG through automatic selection and then edge refinement. Decode each saved alpha plane, scale the reference alpha to its dimensions by bilinear interpolation and compare opacity in percentage points. Boundary pixels are those with both sides of the 50% reference threshold in a clipped 7 × 7 neighbourhood. Average the mean absolute errors equally across images.

| Five portraits per background | Whole frame, initial | Whole frame, refined | Edges, initial | Edges, refined |
| --- | ---: | ---: | ---: | ---: |
| Plain | 0.27 | 0.19 | 4.34 | 3.13 |
| Motorcycle scene | 2.14 | 1.88 | 10.78 | 9.27 |

Edge error fell in all ten examples. The worst busy-scene result still had 22.67 points of boundary error. The test uses five foregrounds with pre-existing hand-edited outlines. It does not measure accuracy on unedited hair or generalise to other scenes. The 512-pixel CPU model was chosen after a 1,024-pixel experiment exhausted the 8 GiB test environment. The smaller standalone trial used about 2.1 GiB of peak resident memory.

The live browser test exercised both models, Undo, Redo, a local exposure change, saving, reopening without a working runtime, a failed second selection and JPEG download. The batch JPEG matched the download byte for byte.

A separate offline render check used the ten public RAW files in the [mixed-camera trial](#mixed-camera-and-pairing-trials). Reuse a saved portrait matte solely to check rendering, alternate inversion and add paint and erase strokes. Set local exposure to +0.68 and saturation to −25. On Linux, all ten full-size downloads matched saved-edit batch JPEGs after reopening. The original checksums were unchanged. This checks the two export paths independently of subject detection.

The regular browser suite supplies synthetic planes to exercise these controls without downloading models. Rust tests cover malformed streams, opacity scaling, manual corrections, inversion, missing models and offline export. Repeat the live check on clean Mac and Windows installations before general availability.
