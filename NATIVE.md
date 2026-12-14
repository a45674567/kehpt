# Kehpt for Rust

The native candidate runs the photography application in one Rust executable. It embeds the review, editor, gallery and library templates, SQLite and the LightCraft finishing code. It requires no Python installation, virtual environment or renderer process. Use a backed-up copy of a shoot during evaluation.

## Install

Use the matching native artifact from the Tests workflow on main or build from this checkout with current stable Rust and the platform C toolchain. The first build fetches the locked dependencies. On Windows use the MSVC toolchain.

```sh
cargo build --locked --release -p kehpt
./target/release/kehpt --version
./target/release/kehpt --help
```

The executable is named `kehpt.exe` on Windows. On macOS and Linux, run `chmod +x kehpt` if extracting the workflow ZIP removes execute permission. Compare the executable hash with SHA256SUMS. The builds are unsigned. Keep the included license notices. To avoid ambiguity with an existing installation, invoke the new binary by its full path. The examples below assume that `kehpt` resolves to the Rust executable.

## Work through a shoot

```sh
kehpt import CARD LIBRARY --backup SECOND_DRIVE --dry-run
kehpt import CARD LIBRARY --backup SECOND_DRIVE
kehpt cull LIBRARY/2026-12-14 --genre wedding --target 20 --no-export
kehpt review LIBRARY/2026-12-14
kehpt export LIBRARY/2026-12-14 --dry-run
kehpt export LIBRARY/2026-12-14
kehpt gallery LIBRARY/2026-12-14 PROOFS --saved-edits
kehpt develop LIBRARY/2026-12-14 JPEG --saved-edits --favourites favourites.json
kehpt copy-picks LIBRARY/2026-12-14 DELIVERY --tiers --by-scene
```

Replace the example date with an imported folder. Use separate destinations for the library, backup and deliveries. Inspect the import manifest and verify both disks before reusing a card. Import never erases a card. Culling normally writes XMP. Existing foreign sidecars are protected by default. The explicit overwrite option makes a verified backup. Review listens on loopback. Use `--no-browser` to open the printed address manually. Press Ctrl+C to stop it.

Keep the SQLite project alongside its originals. Back up the whole directory with both applications closed, including hidden files. Use one version at a time. Changing the root path requires restoring the original location. A re-cull replaces automated calls and preserves human decisions. Try `kehpt taste train SHOOT --project` after reviewing at least six frames. The local model activates on subsequent culls. Use `--no-taste` to bypass it. Keep a separate copy of trained models before retraining.

## Format and model dependencies

- JPEG and TIFF work with the built-in decoders. RAW development loads the LibRaw C library. Install LibRaw locally. If detection fails, set `KEHPT_LIBRAW` to the absolute path of a trusted shared library. The tested Linux build used LibRaw 0.22 with X3F tools. Camera support varies by build.
- For content search, set `ORT_DYLIB_PATH` to an absolute trusted ONNX Runtime shared library supporting API 20. Run `kehpt setup --search` with curl installed. Kehpt verifies and reuses the CLIP tokenizer and both encoders under the user's .kehpt/models directory.
- For audio and video metadata, install FFprobe. For speech install FFmpeg and whisper.cpp's `whisper-cli` on PATH, or specify the executable with `KEHPT_WHISPER`. Run `kehpt setup --speech` to install the verified multilingual GGML Tiny model. Prior CTranslate2 weights are a different format. Existing transcripts remain readable. New transcription writes temporary PCM to disk, so allow roughly 115 MB per hour of audio plus working space.
- Setup is the only model download step. Inference runs locally. Run locally installed tools from trusted paths and review media permissions before indexing a shared drive.

```sh
kehpt library scan FOLDER --name Archive --depth deep
kehpt library index-photos --drive Archive
kehpt library find "coffee on a table" --semantic
kehpt library transcribe Archive --language en
kehpt library browse
```

Use `KEHPT_CATALOG` or `kehpt library --store FOLDER` to isolate a trial catalogue. Preview, text, vector and transcript searches can use cached data with the source disconnected. Gathering requires reconnecting the original at its registered path. Deep scans record content hashes.

## Compatibility and release status

The native CLI emits JSON for reports. Use subcommand help to check supported flags. The built-in face, blink and smile estimates use OpenCV Haar classifier data. MediaPipe landmark inference, custom visual ONNX taste features and exact numerical agreement with the reference scorer are pending. The standard 24-feature preference model is supported. Camera profiles, ICC handling and full RAW output still require comparison with reference renders. Do not assume identical rankings or identical JPEGs across engines.

This candidate uses a serial local server and synchronous processing. Validate throughput on large shoots and long media before deployment. The previous implementation remains in the checkout for compatibility testing. To roll back, close Kehpt, restore the pre-migration project and catalogue backups in their original locations, and launch the previous executable. Signed installers, clean-machine upgrade and recovery trials, real-shoot benchmarks, Lightroom Classic and Capture One round trips remain release gates.
