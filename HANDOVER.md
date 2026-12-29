# Kehpt Desktop RC 10 and Python reference 0.5.0rc1

[Desktop RC 10](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.10) ships from [4d58793](https://github.com/a45674567/kehpt/commit/4d58793b06b59a4c5f833d704b8845cbbcae9cb5). The [build and upgrade checks](https://github.com/a45674567/kehpt/actions/runs/52493196917) cover selective import, photo film creation and compatibility with the previous desktop release. See [the release guide](RELEASE.md) for RC 8 and RC 9 results.

[Desktop RC 7](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.7) shipped from [d87f6d3](https://github.com/a45674567/kehpt/commit/d87f6d3bcc353f8d25b21d1c01db7d4d76fb4bc7). The [installer checks](https://github.com/a45674567/kehpt/actions/runs/49545756398) cover macOS, Windows and Ubuntu. See [Studio and Library](docs/studio.md) for import retries, saved visual searches, duplicate review and new processing controls.

[Desktop RC 6](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.6) shipped from [f996de6](https://github.com/a45674567/kehpt/commit/f996de6ea5bab3513b33fbbbdab8bd08b599e87c). The [installer checks](https://github.com/a45674567/kehpt/actions/runs/49534844234) cover macOS, Windows and Ubuntu. The [Studio and Library guide](docs/studio.md) lists optional dependencies and current limitations.

[Desktop RC 5](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.5) shipped from [9558e85](https://github.com/a45674567/kehpt/commit/9558e85895936eda37889babccd19b2f1438fe42). [Installer checks](https://github.com/a45674567/kehpt/actions/runs/49500349930) passed on macOS, Windows and Ubuntu.

[Desktop RC 4](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.4) shipped from 0c7556b. [Installer checks](https://github.com/a45674567/kehpt/actions/runs/49447512473) passed on macOS, Windows and Ubuntu.

[Desktop RC 3](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.3) shipped from e6b1346. [Desktop RC 2](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.2) shipped from a6bfa44. [Desktop RC 1](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.1) remains available for upgrade and rollback tests. See [setup](NATIVE.md), [feature coverage](GOALS.md) and [field checks](RELEASE.md).

## Desktop preview

The Rust engine and desktop app use 0.5.0-rc.10. The [new editing and library tools](NATIVE.md#editing-and-library-tools) need field checks on mixed lighting, real camera files and large disconnected catalogues. The Python reference retains its original version. The [upgrade checks](RELEASE.md#desktop-upgrade-and-rollback) use pinned RC 1, RC 3, RC 4 and RC 9 installers, a generated camera file and a four-frame chart. Treat this as compatibility evidence for the tested workflow. A signed Mac and Windows release and testing with representative client shoots are still outstanding.

See [native setup](NATIVE.md). Rust embeds the browser templates and calls the LightCraft library directly. Linux validation covered reading prior projects, saving edits in Rust and opening them in the reference version, three RAW formats, offline CLIP search on four images, local speech recognition and timestamp playback on FLAC and MP4. Linux checks also exercised the MediaPipe Tasks C ABI with no interpreter on PATH, custom ONNX burst grouping and extended taste model interoperability. The installer upgraded and rolled back between two real builds, restoring the original SHA-256. An installed Rust executable with an empty PATH loaded prior CR2, NEF and X3F edits. Full editor downloads matched saved batch JPEGs byte for byte and SHA-256 checks confirmed all six originals and sidecars were unchanged. Repeat on representative client work and clean machines before release.

After RC 1, the Rust [Reconnect workflow](NATIVE.md#move-a-shoot-or-reconnect-a-drive) was exercised on Linux with a relocated copy of the three-camera project. All three renders matched the release output byte for byte. The desktop drive test also preserved four indexed images. Automated checks cover dry runs, missing and changed files, rollback after a simulated second-row failure and SQLite snapshots with committed WAL records.

### RC 5 validation on Linux

The Linux installer produced byte-identical editor downloads and batch exports for Canon CR2, Nikon NEF and Sigma X3F samples. All six original and sidecar hashes were unchanged. The installed package passed 30 installation tests and 32 workflow tests, including 48 MP JPEG delivery in both orientations. In the native workspace, Import checked 12 sample files, recognised nine repeats and copied three distinct photos. The dated folder carried over to Cull and Review. Chromium checks covered a 4,000-frame grid, rating brush, burst comparisons, masks, editor history, mobile proofs and video playback.

A separate 2,800-file import displayed progress throughout a duplicate-heavy source scan. Forcing ten unsupported exclusive renames on Linux still produced byte-identical primary and backup copies of three JPEGs and an XMP sidecar. All eight files passed an independent manifest recheck.

Still test physical card detection, menu visibility and Dock sizing on Apple silicon. Verify the exclusive-copy fallback on the external drive that reported macOS error 45. The unit checks cover verified creation and existing-file protection.

### RC 4 validation on Linux

The installed engine at [da9388c](https://github.com/a45674567/kehpt/commit/da9388c87b3732f2e2f965f5276a2c6168720455) passed all 30 installed workflow checks with an empty executable search path. The saved edits on the Canon CR2, Nikon NEF and Sigma X3F samples produced byte-identical JPEGs to RC 3. All six original and sidecar hashes were unchanged. A separate Chromium check covered transcript search and playback on FLAC and MP4 at a 390-pixel viewport.

A local scale check repeated the four chart images 250 times with distinct JPEG comments and timestamps ten seconds apart. The first cull took 7.43 seconds and the repeat took 0.08 seconds. Both selected all 250 sharp frames. A deep scan took 2.54 seconds, reused all entries on a second scan and returned all 1,000 records offline. These small synthetic files measure cache and selection behaviour. They cannot predict speed or keeper recall on a wedding shoot.

After moving that folder, changing one byte while retaining the file size and timestamp blocked both project and catalogue reconnection. Restoring the original allowed recovery with the same asset IDs, previews, hashes and selections. Export protected an existing 90,000-byte foreign XMP. Explicit replacement backed it up byte for byte and preserved all 1,000 original hashes.

## Python reference

- The local review server uses Waitress on loopback. The brush writes up to 250 ratings per transaction. A CLI-selected executable or macOS application can open an original from the lightbox.
- Culling handles TIFF, refreshes changed previews, supports an optional local visual ONNX encoder and saves groups and selections transactionally. Setup verifies the face model before caching it. OpenCV is the offline default without a verified model.
- The independent SQLite library under `~/.kehpt/catalog` stores named source paths and optional previews. It provides albums, tags, saved searches, perceptual similarity, optional local CLIP indexing, Whisper transcription, browser playback and verified gathering. Source identity is the registered path. Remount at that path.
- `kehpt develop` renders keepers, `kehpt learn-style` fits global tone curves and `kehpt gallery` builds static proof folders. The review editor saves adjustments in the project. Batch exports support `--saved-edits` and `--match-edit ID`. New galleries record proof membership and source hashes locally so `kehpt develop --favourites FILE` can check returned lists. Face smoothing is experimental. No cloud credentials, telemetry or hosting are needed.

## Verification

The Linux Python 3.12 test run with OpenCV passed 478 tests with the optional dependencies, up from 414 on the baseline. Headless Chromium exercised review, the rating brush, XMP export, library search, album membership, similar-photo browsing and proof favourites downloaded as JSON. The MediaPipe task loaded using the Linux GLES runtime. In addition to synthetic tests, public rawpy Canon CR2, Nikon NEF and Sigma X3F samples passed import, backup, culling, full RAW rendering, XMP and pick delivery on Linux. All nine copies and the originals were hash-checked. Optional FFprobe read a generated H.264 clip. The deep index supports searching existing SRT and WebVTT captions. With the original drive disconnected, Chromium returned the expected first result for four neutral filenames and four photo queries (astronaut, cat, coffee, rocket). Whisper Tiny found the same spoken phrase in a public 11-second speech recording and an MP4 with that audio. Chromium played both from a transcript timestamp and found the transcripts after disconnection. These are functional smoke tests. Browser edits of the three RAW samples survived reload. Downloaded full-resolution JPEGs and matched per-photo batch exports had identical decoded pixels. A returned list selecting one proof rendered only that keeper. Original and XMP hashes remained unchanged. Field validation on full shoots is still required.

## Native editor

The first Rust crate uses code from LightCraft 1d18535 and its pinned craft-libs b2d2a1e. Four Rust tests cover the RGB protocol, curve, vignette and grain. On Linux, a separate comparison with the pinned Rust functions matched 10,240 tone-curve entries and 2,501 samples each of vignette falloff and grain noise. The RAW browser and batch comparison above was repeated with shadows +32, vignette −57 and grain 34. Streaming the RGB data in roughly 1 MiB blocks reduced the Linux host process's measured peak memory from 659 MiB to 386 MiB for a synthetic 6000 × 8000 RGB frame. All three RAW exports remained byte-identical after the change. These checks cover specific SDR stages and samples. These measurements describe the earlier Python host with the optional Rust helper. See the [Rust goal](GOALS.md#4-full-rust-migration).

## Next priorities

Verify the CI matrix and real-device checks in RELEASE.md. Prioritize real shoot accuracy and recovery of individually renamed files before expanding model coverage. Advanced retouching, people and location browsing, remote providers, professional video codecs and hosted client services remain incomplete.
