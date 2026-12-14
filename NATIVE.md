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

### Install, update and roll back the executable

Verify the download against the checksum from the trusted workflow first. Run the following from the extracted folder, replacing BIN_FOLDER with a dedicated folder you control. Keep the extracted license notices with the installation. The optional `--sha256` argument takes the expected 64-digit digest.

```sh
./kehpt install BIN_FOLDER
BIN_FOLDER/kehpt --version
```

To upgrade, close the application and run the newer downloaded binary with the same install directory. To restore the previous binary, run `./kehpt install BIN_FOLDER --rollback` from the extracted folder. The installer retains verified binaries under `.kehpt-versions` and refuses to replace an unmanaged or modified executable. It leaves PATH, projects, catalogues and separately installed libraries alone. On Windows use `kehpt.exe` and close the installed executable before upgrading.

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

Run without arguments to choose a shoot, genre and target interactively. Use `kehpt import --list-cards` to look for mounted DCIM folders. A backup retains the original card folder structure even if primary copies are renamed. Use `--no-xmp` to exclude sidecars during import or pick delivery.

Culling uses two decode workers and four scoring workers by default. Reduce `--workers` and `--score-workers` for high-resolution shoots on memory-constrained machines. Run individual steps with `--stages ingest,cluster,score,select`. A run without the selection stage leaves decisions and exports alone. The review reasons distinguish blinks, soft focus, poor exposure, weaker duplicates and frames below the cutoff. A group winner can still carry a focus or blink warning.

Replace the example date with an imported folder. Use separate destinations for the library, backup and deliveries. Inspect the import manifest and verify both disks before reusing a card. Import never erases a card. Culling normally writes XMP. Existing foreign sidecars are protected by default. The explicit overwrite option makes a verified backup. Review listens on loopback. Use `--no-browser` to open the printed address manually. Press Ctrl+C to stop it.

The editor checks for changes to originals and refuses stale saves from another tab. Reload the editor before retrying a conflict. A full-resolution download uses the same JPEG encoder and quality as a saved batch edit. To open originals externally, pass the full path of a trusted executable or a macOS application bundle to `review --editor`.

Keep the SQLite project alongside its originals. Back up the whole directory with both applications closed, including hidden files. Use one version at a time. Changing the root path requires restoring the original location. A re-cull replaces automated calls and preserves human decisions. Try `kehpt taste train SHOOT --project` after reviewing at least six frames. The local model activates on subsequent culls. Use `--no-taste` to bypass it. Keep a separate copy of trained models before retraining.

## Format and model dependencies

- JPEG and TIFF work with the built-in decoders. RAW development loads the LibRaw C library. Install LibRaw locally. If detection fails, set `KEHPT_LIBRAW` to the absolute path of a trusted shared library. The tested Linux build used LibRaw 0.22 with X3F tools. Camera support varies by build.
- Face scoring works offline with the built-in OpenCV Haar classifier data. For landmarks and blendshapes, run `kehpt setup` and set `KEHPT_MEDIAPIPE_1_4` to an absolute path to the trusted MediaPipe Tasks **1.4.0** C shared library. Use only that ABI. Linux testing used libmediapipe.so with EGL and GLESv2. Use `KEHPT_FACE_BACKEND=haar` to force the built-in detector or `mediapipe` to require landmarks.
- For content search, set `ORT_DYLIB_PATH` to an absolute trusted ONNX Runtime shared library supporting API 20. Run `kehpt setup --search` with curl installed. Kehpt verifies and reuses the CLIP tokenizer and both encoders under the user's .kehpt/models directory.
- For audio and video metadata, install FFprobe. For speech install FFmpeg and whisper.cpp's `whisper-cli` on PATH, or specify the executable with `KEHPT_WHISPER`. Run `kehpt setup --speech` to install the verified multilingual GGML Tiny model. Prior CTranslate2 weights are a different format. Existing transcripts remain readable. New transcription writes temporary PCM to disk, so allow roughly 115 MB per hour of audio plus working space.
- A trusted local RGB ONNX encoder can group frames by pose with `cull --moment-model MODEL --similarity 0.96`. To add its features to preferences, use `taste train SHOOT --project --onnx MODEL` and set `KEHPT_EMBEDDER_ONNX` to the same model file for subsequent predictions and culls. Both features require ONNX Runtime. New extended taste models record the encoder digest.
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

The native CLI emits JSON for reports. Use subcommand help to check supported flags. Rust supports both the 24-feature preference model and models extended with ONNX features. Embedded RGB and grayscale ICC profiles are converted to sRGB. Validate rankings, camera colour and full RAW output against reference shoots. Do not assume identical rankings or identical JPEGs across engines.

This candidate uses a serial local server. Long renders can delay other browser requests. Validate throughput on large shoots and long media before deployment. The previous implementation remains in the checkout for compatibility testing. To roll back, close Kehpt, restore the pre-migration project and catalogue backups in their original locations, and launch the previous executable. Signed installers, clean-machine upgrade and recovery trials, real-shoot benchmarks, Lightroom Classic and Capture One round trips remain release gates.
