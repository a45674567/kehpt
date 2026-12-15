# Kehpt Desktop RC 5 candidate and Python reference 0.5.0rc1

[Desktop RC 4](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.4) shipped from 0c7556b with the Native edition interface. [Installer checks](https://github.com/a45674567/kehpt/actions/runs/49447512473) passed on macOS, Windows and Ubuntu.

[Desktop RC 3](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.3) shipped from e6b1346 with the Horizon identity. [Desktop RC 2](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.2) shipped from a6bfa44. [Desktop RC 1](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.1) remains available for upgrade and rollback tests. See [setup](NATIVE.md), [feature coverage](GOALS.md) and [field checks](RELEASE.md).

## Native candidate

The Rust engine and desktop app now use 0.5.0-rc.5 on main. RC 4 remains the published preview. The [new editing and library tools](NATIVE.md#editing-and-library-tools-on-main) need field checks on mixed lighting, real camera files and large disconnected catalogues. The Python reference retains its original version. The [upgrade checks](RELEASE.md#desktop-upgrade-and-rollback) use pinned RC 1, RC 3 and RC 4 installers, a generated camera file and a four-frame chart. Treat this as compatibility evidence for the tested workflow. A signed Mac and Windows release and testing with representative client shoots are still outstanding.

See [native setup](NATIVE.md). Rust embeds the browser templates and calls the LightCraft library directly. Linux validation covered reading prior projects, saving edits in Rust and opening them in the reference version, three RAW formats, offline CLIP search on four images, local speech recognition and timestamp playback on FLAC and MP4. Linux checks also exercised the MediaPipe Tasks C ABI with no interpreter on PATH, custom ONNX burst grouping and extended taste model interoperability. The installer upgraded and rolled back between two real builds, restoring the original SHA-256. An installed Rust executable with an empty PATH loaded prior CR2, NEF and X3F edits. Full editor downloads matched saved batch JPEGs byte for byte and SHA-256 checks confirmed all six originals and sidecars were unchanged. Repeat on representative client work and clean machines before release.

After RC 1, the Rust [Recovery workflow](NATIVE.md#move-a-shoot-or-reconnect-a-drive) was exercised on Linux with a relocated copy of the three-camera project. All three renders matched the release output byte for byte. The desktop drive test also preserved four indexed images. Automated checks cover dry runs, missing and changed files, rollback after a simulated second-row failure and SQLite snapshots with committed WAL records.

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
