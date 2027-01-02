# Implementing the Rust performance roadmap

[Roadmap](../ROADMAP.md#rust-dependency-roadmap) · [Metadata](#13-metadata-inspection) · [Resizing](#14-preview-resizing) · [RAW](#15-bayer-dng-decoding) · [AI](#16-image-embeddings)

These are proposed patches. Start with the slowest measured part of a photographer’s workflow. The [release sequence](../ROADMAP.md#proposed-release-sequence) schedules early resizing and metadata experiments before broader dependency changes.

## Measure the current build first

1. Reproduce one slow action on a fixed public or synthetic shoot. For a preview, assign a request ID in [`Cache::fetch`](../kehpt-native/src/darkroom/pictures.rs). Carry it through the [desktop engine call](../kehpt-native/src/darkroom.rs) and back to the displayed photo. Record elapsed times per process, cache hits, dimensions, bytes copied and cancelled requests. Keep paths, coordinates and image data out of traces. Keep CLI output compatible.
2. Split the first change into a reference test, an improvement to the current code and an optional replacement. Give tests a way to force either path. Keep production defaults unchanged during comparisons. Use separate disposable caches and catalogues per run so one implementation cannot serve another’s results.
3. Run the commands below from the workspace root with [the normal build prerequisites](../CONTRIBUTING.md#local-checks). They exercise existing behaviour. Add a test that proves the candidate actually ran and a second that forces fallback. Use release builds and the [benchmark protocol](../ROADMAP.md#benchmark-protocol) for timings.

## 13. Metadata inspection

**First patch — count helper calls during a deep scan.** In [`library/scan.rs`](../crates/desktop/kehpt/src/library/scan.rs), instrument `run` around `read_exif` and `probe`. Count cache hits and time hashing, thumbnail creation and FFprobe separately. In Studio, measure [`probe::inspect`](../services/studio/src/media/probe.rs) and the ExifTool call in [`details`](../services/studio/src/media/index.rs) separately. Desktop photos already use a [Rust EXIF reader](../crates/desktop/kehpt/src/photo/raw_exif.rs).

1. Save expected field values for a small JPEG, a RAW file, a constant-rate MOV and a variable-rate MP4. Compare each consumer with its own existing output. Preserve stream timecode precedence in Studio and fractional rates such as `30000/1001`.
2. Start with one missing photo field or one supported MOV layout. Limit offsets, bytes read and nesting depth. Return an explicit unsupported result for unknown layouts. Fall back to the existing helper when required fields are incomplete. Compare against one ExifTool invocation per bounded group of files in Studio. Keep exact frame timing on the current path.
3. Include parser version, scan depth and location permission in cache validity checks. Preserve deep-scan digest checks even when size and timestamp match. Rescan with location disabled and verify old coordinates disappear. Cancel mid-scan and assert the previous catalogue survives.

```sh
cargo test --locked -p kehpt --bin kehpt -- library::scan:: photo::raw_exif::
# Linux only
cargo test --locked -p kehpt-studio --test vault -- media::frame_boundaries_and_tag_evidence
```

[Phase 13 decision](../ROADMAP.md#phase-13-native-metadata-and-media-inspection) · Compare elapsed time for 10,000 files against the faster helper baseline. Report missing fields and fallback counts by format, including when helpers are unavailable.

## 14. Preview resizing

**First patch — isolate one hot loop.** Split the cache-miss expression in [`project_cache::render`](../crates/desktop/kehpt/src/photo/project_cache.rs) into timed decode, resize and JPEG encode steps. Keep the source stamp checks and JPEG quality unchanged. If resizing dominates, work in [`preview::resize`](../crates/desktop/kehpt/src/photo/preview.rs).

1. Keep the current scalar implementation as the reference. It already reuses a floating-point scanline. Extract the vertical channel accumulation into a small function and check whether the release compiler already vectorises it.
2. If needed, dispatch once per image to an AVX2 or NEON implementation on supported CPUs. Process contiguous channels in groups, finish the tail with the scalar loop and preserve tap order, overshoot and final rounding. Compare pixels before JPEG encoding.
3. Count live bytes in source, scratch and output buffers. If repeated allocations dominate, reuse bounded scratch space per worker. If full-frame intermediates dominate, test strips with enough neighbouring rows for the filter. Repeat with an odd width and a one-pixel edge to expose boundary errors.

```sh
cargo test --locked -p kehpt --bin kehpt -- photo::preview:: photo::project_cache::
cargo test --locked --release -p kehpt --bin kehpt photo::preview::tests::preview_profile -- --exact --ignored --nocapture
```

[Phase 14 decision](../ROADMAP.md#phase-14-simd-image-processing-and-memory) · The existing profile times a 24 MP resize. Extend the fixture to 64 MP and measure first sharp display and peak live bytes separately. A faster resize alone cannot establish either gain.

### Linear preview colour

**R13-02.** Exposure and white balance multiply each linear channel by a gain. The [AVX2 encoder](../crates/desktop/kehpt/src/project/linear/encoding/avx2.rs) handles eight interleaved pixels at a time on supported x86-64 hosts. Each group uses the same sRGB rounding table as the scalar renderer. The last partial group, highlight roll-off and other architectures use scalar Rust. Set `KEHPT_DISABLE_AVX2_PREVIEW=1` before starting Kehpt to force scalar conversion. Unset it and restart to restore automatic detection.

```sh
cargo test --locked --release -p kehpt --bin kehpt -- project::linear::encoding::
cargo test --locked --release -p kehpt --test portable -- preview_worker::compare_linear_workers --ignored --exact --nocapture
```

The second test starts two workers for each odd-sized RGB TIFF (797 × 799 and 1,599 × 1,597). One worker forces scalar conversion. After warming both, alternate request order for 100 exposure and warmth changes. Require a resident hit and byte-identical results for each request. Report median, p95 and maximum round trip in microseconds. On a machine with `avx2_available=false`, both workers use scalar code.

**Isolated conversion check.** On Linux x86-64 with a Xeon Platinum 8573C and a two-CPU quota, compare the scalar loop from eb5af41 with automatic selection. Use one thread, `rustc -O`, 4,096-pixel chunks and preallocated square RGB buffers. Use the same 32 alternating pairs per pattern as the [linear encoding check](release-checklist.md#persistent-preview-checks). Each cell gives median milliseconds for converting a whole buffer.

| Input | 800 px scalar | 800 px AVX2 | 1,600 px scalar | 1,600 px AVX2 |
| --- | ---: | ---: | ---: | ---: |
| Repeating ramp | 4.44 | 0.95 | 20.31 | 10.84 |
| Squared uniform noise | 4.38 | 0.81 | 20.36 | 11.04 |
| Bright noise with clipping | 7.44 | 1.41 | 18.29 | 11.10 |
| Near black | 3.43 | 0.91 | 19.68 | 10.42 |

All 256 timed pairs matched byte for byte. A separate optimized test compared every single-precision input from 2⁻¹³ through 1 at unity gain. A row-by-row check used synthetic linear RGB at 6,001 × 4,001, 8,003 × 6,001, 9,505 × 6,313 and 10,007 × 6,401 and repeated each case with width and height exchanged. All 392,191,752 pixels matched the scalar reference across four grades. This check covered conversion only and streamed the rows to limit memory.

Tail timings varied on the shared host. At 1,600 px the p95 rose from 22.50 to 41.68 ms on bright noise and from 29.18 to 83.07 ms near black. Repeat the [64 MP display benchmark](release-checklist.md#replay-the-linux-display-benchmark) with acceleration disabled and enabled on the same package before drawing conclusions about interactive latency. ARM acceleration and hardware display qualification remain open.

## 15. Bayer DNG decoding

Keep a copy of the unpacked sensor samples for the [camera profile and denoising trials](../ROADMAP.md#rc-15-camera-profiles-and-raw-denoising). Check exact sample agreement and active-area offsets before enabling any learned processing. Compare decoder speed with enhancement disabled. Then isolate the effect of [Raw Details](../ROADMAP.md#rc-16-raw-details-and-large-images) using the same mosaic and downstream colour pipeline.

**First patch — unpack a known sensor array in a test.** Use [`test_negative` and `framed_negative`](../test_data/image/dng.rs). The fixture stores a 160 × 120 Bayer mosaic in one little-endian, uncompressed strip with 16-bit samples and a white level of 4095. Compare every unpacked value with the generator’s expected pattern before trying to render colour.

1. Introduce a decoder selection point at [`decode_raw`](../crates/desktop/kehpt/src/photo.rs). Initially allow only the tested layout. Validate strip length, dimensions, offsets and allocation limits with checked arithmetic. Return unsupported modes to LibRaw. Fail safely on truncated input and leave originals untouched.
2. Carry the mosaic, Bayer pattern, levels, active area and crop together. Cross-check [`raw_frame`](../crates/desktop/kehpt/src/photo/raw_frame.rs) and test all eight orientations with and without the inset. Use a CPU reference for black subtraction, demosaicing, white balance and camera colour conversion. Keep custom profiles on the existing path until independently verified.
3. Once CPU output passes, prototype a compute shader using the [Studio wgpu setup](../crates/desktop/kehpt/src/studio/grade.rs). Compare it against the CPU at tile edges and saturated highlights. Force device loss and retry from the same mosaic on CPU. Include decoder identity in preview cache keys to prevent stale renders.

```sh
cargo test --locked -p kehpt --bin kehpt -- photo::raw_frame::
cargo test --locked -p kehpt --test portable -- manual_lens_correction
```

[Phase 15 decision](../ROADMAP.md#phase-15-native-raw-decoding-and-gpu-demosaicing) · Follow the [packaged framing tests](../crates/desktop/kehpt/tests/installed/raw_framing.rs) with the current LibRaw extension. Use public full-size files for timing. Report cold preview and TIFF export separately. Keep the candidate opt-in until the [camera checks](release-checklist.md#raw-framing) pass.

## 16. Image embeddings

**First patch — measure one complete indexing pass.** [`models::index`](../crates/desktop/kehpt/src/models.rs) already opens one ONNX session per indexing run. It fetches up to 128 rows at a time but calls `image_vector` once per photo. The current `batch_size` limits work per run. Changing it alone does not batch inference.

1. Extract preprocessing from `image_vector` and test the exact 224 × 224 Catmull–Rom crop, RGB channel order and normalisation constants. Time decode, preprocessing, tensor creation, inference, normalisation and `store` separately. Keep the existing 512-value finite-vector check.
2. Inspect the model’s input and output shapes. For a model that supports batching, test a small batch and a short final batch with ONNX Runtime first. Pair each output with its original asset ID and preview. Change a preview mid-run and verify its stale vector is rejected. For a fixed batch of one, compare both backends at one.
3. Feed the same inputs and weights to the Rust candidate at identical precision. Record throughput through the final database write. Extend [the evaluation code](../crates/desktop/kehpt/src/library/evaluation.rs) to compare vector differences and top-20 overlap on fixed, filtered queries. For each query with 20 reference matches, divide the number of shared IDs by 20, then average across queries. Track labelled relevance separately. Isolate incompatible vectors by model and preprocessing version. Test fallback on an unsupported operator and exhausted device memory.

```sh
cargo test --locked -p kehpt --bin kehpt -- models::search_tests:: library::evaluation::
```

[Phase 16 decision](../ROADMAP.md#phase-16-native-inference-and-hardware-kernels) · The [seeded search benchmark](../ROADMAP.md#reproduce-the-search-check) measures ranking with existing vectors. Run a separate indexing trial with the model installed and an empty vector index for each backend. Include startup, peak device memory and photos indexed per second.

## Report the result

Copy this table into the pull request. Include the commit IDs, hardware, build profile, fixture description, cache state and number of runs. Record missing measurements as untested. Link the relevant phase target and explain how to force the reference path after an upgrade.

| Measurement | Current build | Improved integration | Rust candidate |
| --- | --- | --- | --- |
| Whole workflow time or throughput | | | |
| Changed step and its share of elapsed time | | | |
| Interactive p95 and worst stall | | | |
| Peak memory and bytes copied | | | |
| Quality checks and fallback counts | | | |
| Package size and new licence obligations | | | |

Adopt a change only when its end-to-end target and correctness checks pass. If the improved integration performs as well as the replacement, keep the simpler implementation and document what the experiment ruled out.
