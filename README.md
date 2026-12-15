# Kehpt

Local-first AI photo culling and hash-verified card ingest — runs entirely on your machine without subscriptions, cloud uploads, or black-box decisions.

Kehpt (pronounced *"kept"*, renamed from `fixxer` at v0.3.0) scores RAW, JPEG and TIFF shoots for sharpness, exposure, blinks, and expression, writes non-destructive XMP sidecars for Lightroom Classic and Capture One, and verifies every card import and pick delivery with SHA-256 checksums.

## Desktop app

Get the desktop preview from [GitHub Releases](https://github.com/a45674567/kehpt/releases). Choose the Apple silicon DMG, Windows x64 installer or Ubuntu 24.04 amd64 package. See [installation and first shoot](NATIVE.md#desktop-preview) for system requirements and verification. Test on a backed-up shoot. The preview lacks Apple notarization and a Windows publisher signature.

## Rust application

Build the native candidate with `cargo build --release --locked -p kehpt` and run `./target/release/kehpt --help` (Windows uses `kehpt.exe`). The Rust application includes import, culling, review, LightCraft editing, proofing, delivery, learning and the offline library. It runs without a Python interpreter. See [native setup and current limits](NATIVE.md) for RAW and optional inference dependencies, safe migration and rollback. Unsigned native builds are available from successful [Tests workflow runs](https://github.com/a45674567/kehpt/actions/workflows/tests.yml) on main.

The **Desktop RC 2 candidate** on main adds [verified recovery for moved shoots and drives](NATIVE.md#move-a-shoot-or-reconnect-a-drive), card import logs, local proof previews and improved camera white balance. [Back up your projects before upgrading](NATIVE.md#upgrade-or-restore-the-desktop-app). Verify older projects at the original location before moving them.

## Python reference installation

The Python reference remains at **0.5.0rc1**. Use a backed-up test shoot before working with client originals. See [release checks](RELEASE.md) and [feature coverage](GOALS.md).

Use Python 3.10–3.12 and ExifTool for RAW capture dates. The example uses macOS and Homebrew. On Linux or Windows install from a checkout with `python -m pip install .` in a fresh virtual environment. On Debian, install `libgl1`, `libglib2.0-0` and `libgles2` for native image and face processing. Avoid mixing OpenCV distributions in one environment.

1. Install Python, `exiftool`, and `pipx`, then install Kehpt:

   ```bash
   brew install python exiftool pipx
   pipx ensurepath
   pipx install git+https://github.com/a45674567/kehpt.git
   ```

   Open a new Terminal after `pipx ensurepath` so `kehpt` is on your `PATH`. Upgrade later with `pipx upgrade kehpt`.

2. Download MediaPipe's FaceLandmarker model (~3.8 MB) once while online and verify the install:

   ```bash
   kehpt setup
   kehpt --version
   # kehpt, version 0.5.0rc1
   ```

   Setup checks the downloaded SHA-256 before replacing a cached model. Skipping setup uses offline OpenCV detection. Culling never downloads a model.

3. Cull a shoot, review picks in the local browser UI, and copy verified keepers:

   ```bash
   kehpt cull ~/Desktop/MyShoot --genre wedding --target 20
   kehpt review ~/Desktop/MyShoot
   kehpt copy-picks ~/Desktop/MyShoot /Volumes/Drive/Picks --tiers
   ```

## Commands

Run `kehpt` with no arguments to launch the interactive guided mode (folder, genre, and target count).

| Command | Purpose |
| :--- | :--- |
| `kehpt` | Launch interactive guided mode |
| `kehpt cull <shoot>` | Group bursts, score frames, select keepers, and write XMP sidecars |
| `kehpt review <shoot>` | Open the local review UI at `http://localhost:7842` (`K` keep, `R` reject, `0`-`5` rate, `S` survey a burst side by side; a toolbar menu filters by minimum star rating) |
| `kehpt export <shoot>` | Re-write XMP sidecars after review edits while leaving foreign sidecars untouched |
| `kehpt status <shoot>` | Print project stats and scoring summary |
| `kehpt import <card> <library>` | Copy a card into date folders with SHA-256 verification and audit logs |
| `kehpt eval <shoot> <delivered>` | Measure precision, recall, and burst-aware recall against your own picks |
| `kehpt copy-picks <shoot> <dest>` | Copy keepers (and sidecars) with SHA-256 verification and JSON manifest |
| `kehpt insights <shoot>` | Compare your review calls with Kehpt's, suggest which scoring weight to change, and optionally apply it (`--apply`, `--reset`) |
| `kehpt taste <subcommand>` | Train a learned taste model from your review calls (`train`, `apply`, `status`, `predict`, `reset`) |
| `kehpt stats <shoot>` | Break down cameras, lenses, focal lengths, and ISO with keep rates |
| `kehpt config` | Show the active config file and merged defaults |
| `kehpt setup` | Download or refresh local ML models under `~/.kehpt/models/` |

## Core Workflows

### Burst Grouping, Multi-Camera Clocks, and Maybe Frames

Available genres for `kehpt cull --genre`: `general`, `wedding`, `portrait`, `event`, `sport`, `landscape`, and `documentary`.

| Genre | Sharpness | Exposure | Blink penalty | Expression |
| :--- | :--- | :--- | :--- | :--- |
| `wedding` | medium | medium | **high** | low |
| `portrait` | **high** | medium | **high** | — |
| `event` | medium | medium | medium | medium |
| `sport` | **high** | medium | low | low |
| `landscape` | **high** | **high** | none | none |
| `documentary` | low | medium | medium | **high** |
| `general` | medium | medium | medium | low |

Sport applies a low blink penalty for mid-action frames, and landscape ignores faces.

When shooting with two bodies whose clocks drift, pass `--time-offset CAMERA=SECONDS` (repeatable; case-insensitive partial or full camera name match):

```bash
kehpt cull ~/Desktop/MyShoot --genre wedding --time-offset "R6=-20"
```

Offsets apply to burst grouping only — stored capture times, XMP sidecars, renaming, and scene folders keep each camera's clock intact. Changing `--time-offset`, `--phash-threshold`, or `--timestamp-window` rebuilds groups on the next run while preserving manual `K`/`R` decisions from `kehpt review`.

Borderline group-best frames within `--maybe-margin` (default `0.05`; `0` disables) receive a yellow Maybe label in XMP and appear under the Maybe filter in `kehpt review`.

### Verified Card Ingest

```bash
kehpt import --list-cards
kehpt import /Volumes/EOS_DIGITAL ~/Photos/Library --dry-run
kehpt import /Volumes/EOS_DIGITAL ~/Photos/Library --backup /Volumes/Backup/Cards
kehpt import /Volumes/EOS_DIGITAL ~/Photos/Library --rename "{date}_{seq}_{camera}"
kehpt import /Volumes/EOS_DIGITAL ~/Photos/Library --cull --genre wedding --count 40
```

Files land in date folders (`Library/2024-03-05/IMG_0001.CR3`, customizable with `--folder-format '%Y/%Y-%m-%d'`).

`--rename TEMPLATE` renames the copies as they land (the card's own files are never renamed). Tokens: `{name}` (original name), `{seq}` (0001, 0002 ... within each date folder, carrying on after the photos already filed there), `{date}` (YYYYMMDD), `{time}` (HHMMSS) and `{camera}` (make and model from EXIF). The extension is kept, XMP sidecars take their photo's new name, and a name that would clash gets a numeric suffix instead of overwriting anything. Each file is copied to a temporary name, verified by SHA-256 against the source before placement (halting on mismatch), deduplicated by content across the library, and logged under `kehpt_import_logs/<run>/` (`scan_manifest.csv`, `copy_log.csv`, `summary.json`). XMP sidecars travel with their photos. Kehpt never deletes, moves, or modifies files on the source card.

`--cull` then culls every date folder that received new photos, exactly as `kehpt cull` would (add `--genre`, and `--target` or `--count` per folder; your config file supplies defaults). Folders that got nothing new are left alone, `--dry-run` lists the folders it would cull, and a failed cull is reported at the end without stopping the others. Review a folder afterwards with `kehpt review ~/Photos/Library/2024-03-05`.

### Verified Pick Delivery

```bash
kehpt copy-picks ~/Shoots/Wedding /Volumes/Drive/Wedding_Picks --tiers
kehpt copy-picks ~/Shoots/Wedding ~/Picks --by-scene --maybes --rename "{date}_{seq}_{name}"
```

Copies keepers without moving or altering originals, verifies SHA-256 before and after each transfer, and records every file and hash in `kehpt_delivery.json`. Flags:

- `--tiers`: sort into `Tier_A` (4–5 stars), `Tier_B` (3 stars), and `Tier_C`
- `--by-scene`: sort into `Scene_001`, `Scene_002`, ... using `--scene-gap` seconds (default `300`)
- `--rename TEMPLATE`: rename copies with `{name}`, `{seq}`, `{scene}`, `{date}`, `{time}`, `{camera}`, `{star}`, and `{tier}` (originals keep their names; sidecars follow)
- `--maybes`: copy Maybe frames into `Maybe/`
- `--min-stars N`: only copy frames rated `N` stars or more (0-5; default 0 copies every keeper). Because it applies to Maybe frames too, an unrated Maybe is left out when `N` is above 0
- `--dry-run`: preview copies without writing files

### Evaluating Against Your Own Edits

```bash
kehpt eval ~/Shoots/Wedding ~/Shoots/Wedding_Delivered
kehpt eval ~/Shoots/Wedding ~/Shoots/picks.csv --json
kehpt eval ~/Shoots/Wedding ~/Shoots/Wedding_Delivered --min-stars 4
```

Accepts a delivered export folder (matched by stem, so `IMG_0042.jpg` matches `IMG_0042.CR3`), a CSV with `filename` (and optional `keep`), or a one-filename-per-line text file. Reports precision, recall, burst-aware recall, and highest-scoring disagreements. `--min-stars N` (0-5, default 0) counts only Kehpt's picks rated at least `N` stars, the same filter `copy-picks` uses — unrated frames count as 0, so you can measure how well Kehpt's top-rated picks match your delivered set.

### Learning From Your Review Calls

```bash
kehpt insights ~/Shoots/Wedding
kehpt insights ~/Shoots/Wedding --json
```

Every keep or reject you make in `kehpt review` is recorded. `kehpt insights` compares the frames you **rescued** (Kehpt rejected, you kept) and **overruled** (Kehpt kept, you rejected) with the frames Kehpt kept untouched, on sharpness, exposure, expression and blink rate, and reports how often you agree with it. With at least 5 disagreements (and 3 or more frames in the group being judged) it adds plain-English suggestions such as "consider lowering the sharpness weight (now 0.35 for wedding)". A score that pulls both ways is reported as a mixed signal with no change suggested. Without a flag it only reads: nothing is changed.

To act on the advice:

```bash
kehpt insights ~/Shoots/Wedding --apply   # move each suggested weight one step (0.05)
kehpt cull ~/Shoots/Wedding               # re-score from the stored sub-scores (instant) and re-select
kehpt insights ~/Shoots/Wedding --reset   # back to the genre's defaults
```

`--apply` saves the weights now in force to `.kehpt_weights.json` in the shoot folder. Your keep/reject calls and ratings are never touched, and the next `kehpt cull` recalculates every frame's score from its stored sharpness, exposure, expression and blink flag without reopening a single image, then re-selects while keeping your own calls. A second `--apply` is refused until you have made at least 5 more review calls, so each change gets a fair test. You can also edit the file by hand; every key is optional and a missing one keeps the genre's value:

```json
{ "sharpness": 0.30, "exposure": 0.30, "expression": 0.10, "blink_penalty": 0.20 }
```

Each value is 0 to 1, and sharpness, exposure and expression can't all be 0. `kehpt status` shows when a project has custom weights.

### Learned Taste Model (Phase 2 ML)

While `kehpt insights --apply` tunes the four genre weights for a single shoot, `kehpt taste` learns your broader visual and technical preferences (centre-vs-edge sharpness, warmth, contrast, tonal range, saturation, EXIF, and IQA signals) from your `kehpt review` calls and applies them across shoots:

```bash
kehpt taste train ~/Shoots/Wedding1            # learns from your review calls -> ~/.kehpt/taste_model.json
kehpt taste status                              # inspect accuracy and strongest learned preferences
kehpt cull ~/Shoots/Wedding2 --taste            # blend learned taste (default weight 0.30) into scoring
kehpt taste apply ~/Shoots/Wedding2             # or attach .kehpt_taste.json to auto-enable for a shoot
kehpt taste predict ~/Shoots/Wedding2           # preview score shifts without changing the project
kehpt taste reset ~/Shoots/Wedding2             # remove .kehpt_taste.json (or --global for global model)
```

Every keep/reject override and rescue rating in `kehpt review` records a feature vector in `corrections.embedding_json`. Training uses `scikit-learn` when installed (`pip install -e ".[phase2]"`, with a built-in `scipy` solver fallback otherwise) and optionally appends L2-normalised visual embeddings from a local ONNX embedder (`--onnx PATH` or `KEHPT_EMBEDDER_ONNX` / `~/.kehpt/models/visual_embedder.onnx`) via `onnxruntime`. Use `--taste-weight W` (`0`–`1`) to control how strongly your taste model steers the score, or `--no-taste` to disable `.kehpt_taste.json` for one run.

## Sidecar Safety and Output Files

Kehpt never modifies original image files and leaves existing `.xmp` sidecars it did not write (such as Lightroom develop settings) untouched by default. Pass `--overwrite-sidecars` to `kehpt export` or `kehpt cull` to replace them; each replaced file is backed up to `<name>.xmp.kehpt-bak` and verified before replacement.

```text
MyShoot/
├── IMG_0001.CR3
├── IMG_0001.xmp           # star rating + pick flag
├── kehpt_selections.csv   # full scoring report
├── .kehpt_weights.json    # only if you ran `kehpt insights --apply` (or wrote it)
├── .kehpt_taste.json      # only if you ran `kehpt taste apply` or `--project`
└── .kehpt.db              # project database (delete to reset)
```

In Lightroom Classic, import as usual (or select existing photos and run **Metadata → Read Metadata from Files**), then filter by **Flagged** or **3+ stars**. In Capture One, DNG sidecars load automatically; for other RAW formats use **File → Import XMP** or enable XMP reading in session settings.

## Configuration

Store defaults in `~/.kehpt/config.json` (override path with `KEHPT_CONFIG`):

```json
{ "genre": "wedding", "target": 20, "workers": 8 }
```

Supported keys: `genre`, `target`, `count`, `workers`, `score_workers`, `phash_threshold`, `timestamp_window`, `maybe_margin`, and `taste_weight`. Precedence is CLI flags > `KEHPT_*` environment variables (such as `KEHPT_GENRE`, `KEHPT_TARGET`, `KEHPT_TASTE_WEIGHT`, and `KEHPT_FACE_BACKEND=opencv|mediapipe`) > config file.

## Troubleshooting and Privacy

- **Command not found**: run `pipx ensurepath` and open a new Terminal session.
- **No supported files or cloud I/O errors**: ensure iCloud, OneDrive, or Google Drive folders are downloaded locally (**Always Keep on This Device** in Finder).
- **Missing faces on shoots with people**: run `kehpt setup` so MediaPipe's model is installed instead of the OpenCV fallback.
- **Changed genre**: re-running `kehpt cull --genre <other>` re-scores existing frames with that genre's weights (instant, nothing is reopened) and keeps your review calls. Running `kehpt cull` without `--genre` means your config file's genre, or `general`, so set `genre` in `~/.kehpt/config.json` if you always shoot one kind.
- **Fresh re-cull**: re-running `kehpt cull` keeps manual review decisions; back up the project database with the server stopped before starting a fresh project. A reset discards manual ratings and correction history.

All scoring, database state, and the local review server stay on your machine; no photos, previews, or metadata leave your device.

## Review a shoot

Use `kehpt cull SHOOT --dry-run` to count supported files without creating a project. The first actual cull after upgrading may regenerate previews. Use `--no-export` to defer XMP and CSV output. The rating brush in `kehpt review SHOOT` applies a rating by click or drag to up to 250 frames at once. Press Esc to turn it off. One to five stars keeps a frame. Zero clears stars without changing the keep decision. Use `kehpt review SHOOT --editor /path/to/application` to enable **Open in editor** in the lightbox. Supply a trusted executable or macOS .app that accepts a photo path. This sends the original to that app, whose save behaviour is outside Kehpt's control.

For optional same-moment grouping, install the phase2 extras and run `kehpt cull SHOOT --moment-model /path/to/visual.onnx --similarity 0.96`. Supply a trusted RGB float32 image encoder using 0–1 inputs, NCHW or NHWC, and a feature vector as its first output. The threshold is cosine similarity against the first frame of a group within the timestamp window. Lowering it joins more frames. Without the encoder, grouping uses perceptual hashes. Compare a representative burst before using a model across a shoot.

## Build an offline library

```bash
kehpt library scan /Volumes/Archive --name Archive --depth light
kehpt library scan /Volumes/Backup --name Backup --depth deep
kehpt library browse
# Open http://127.0.0.1:7843
kehpt library find "wedding"
kehpt library label tag portrait 12 19
kehpt library find portrait --save Portraits
kehpt library find --bin Portraits
kehpt library find --similar 12
kehpt library label album Portfolio 12 19
kehpt library gather Portfolio /Volumes/Delivery --dry-run
kehpt library gather Portfolio /Volumes/Delivery
```

Replace the example file IDs with those returned by `find`. Use the same name, path and depth to refresh each source. Non-hidden regular files are indexed, including video and XMP. Symlinks are skipped. Search matches terms across paths, drive names, camera text and tags. Saved searches rerun on current catalogue data. Similarity uses perceptual hashes and colour, so it works offline without a model.

| Depth | Locally retained information |
| --- | --- |
| metadata (default) | Relative path, size and modification time |
| light | Metadata plus camera information when available, a 320 px photo preview and similarity features |
| deep | Light data with a 768 px preview and a SHA-256 for each file |

The catalogue and cached previews stay under `~/.kehpt/catalog`. Change this with `KEHPT_CATALOG` or `kehpt library --store PATH ...`. Keep that folder outside scanned sources. Cached previews persist even after disconnection or a lower-depth scan. Protect this folder like your originals. Choose a drive in the browser to navigate its cached folders, including while unplugged. Deep scans also read up to 2 MiB of matching UTF-8 SRT or WebVTT captions per audio or video file. Search matches the caption text. Speech recognition is a separate opt-in step. If `ffprobe` is installed, deep scans cache available codec, bitrate, frame rate, frame size, timecode and audio details. Local browser playback depends on the installed browser codecs and an attached drive.

Gather checks the full album for missing files before copying. Reconnect missing drives at their original paths. Gather uses per-drive subdirectories and preserves relative paths. Include sidecars explicitly in the album if needed. Every copy is SHA-256 verified and logged. A deep scan also lets gather compare the source with its indexed hash. If content changed, investigate and rescan before retrying. Files with unchanged sizes and modification times reuse the index.

### Search photo content and speech locally

Install either extra or both from a checkout in your virtual environment. The two setup switches explicitly download SHA-256 checked models to `~/.kehpt/models`. Photo search uses about 156 MB and speech uses about 78 MB. Run plain `kehpt setup` separately if you want the face model.

```sh
python -m pip install ".[search,speech]"
kehpt setup --search --speech
kehpt library scan /Volumes/Archive --name Archive --depth light --semantic
kehpt library find "a couple dancing at sunset" --semantic --save Dancing
kehpt library find --bin Dancing --limit 20
kehpt library find --similar 12 --semantic
```

For an existing light or deep scan, run `kehpt library index-photos` even if the drive is disconnected. Add `--drive Archive` to limit the work. Repeat after a rescan to index new and changed previews. Finished batches survive interruption. In the browser choose **Photo content** to search by description or **Similar subjects** under a photo to use it as the reference. These searches rank all indexed photos by similarity. Use short English phrases and check the results. The local CLIP model sees a square centre crop, can miss small details and can reflect training biases. Each vector uses 2 KiB plus database overhead. Saved searches preserve the search mode.

```sh
kehpt library transcribe Archive 22 31 --language en
kehpt library find "first dance"
kehpt library transcript 22
kehpt library browse
```

Replace the numbers with audio or video IDs. Omit IDs to process all supported media on that drive. Omit `--language` for automatic detection. Connect the originals for transcription. Kehpt processes the first audio stream on the CPU in two-minute windows with local voice detection. Repeating the command skips completed files with the same model and language setting. Use `--force` to retry them. Rescan after changing originals. Search with **Text & speech** and open **View transcript** even offline. With a compatible browser and the original connected, select a timestamp to play from there.

Transcripts are approximate. Music, overlapping speech, a change of language and window boundaries can cause mistakes. Verify quotes against the recording. Use only media you have permission to process. Text, times and photo vectors are stored unencrypted in the catalogue. Disconnecting a drive leaves its index available. No media or queries are sent to a hosted model.

## Develop and proof

Run `kehpt review SHOOT`, open a frame and choose **Develop**. The editor opens in a new tab. Adjust exposure, contrast, saturation, the look and optional face softening. **Show original** compares against the unadjusted render. The histogram describes the JPEG preview, which is limited to 1600 px. **Download JPEG** renders the current controls at full resolution. **Save edits** records adjustments and the source SHA-256 in the project database. It leaves ratings, originals and XMP alone. **Reset** returns the controls to neutral. Save again to persist that change.

```sh
kehpt develop SHOOT Individual --saved-edits
kehpt gallery SHOOT Proofs --saved-edits --title "Wedding proofs"
kehpt develop SHOOT Delivery --saved-edits --favourites favourites.json
kehpt develop SHOOT Matched --match-edit 12
```

Use `--saved-edits` to apply individual settings to edited keepers and command-line settings to the rest. Use `--match-edit` with the number in the editor header to apply that photo's saved settings to the whole export. Matching leaves all individual edits intact. Choose a single method per export. Learned styles are a separate workflow.

```bash
kehpt learn-style studio.json --pair before.jpg after.jpg --pair second.jpg second-edited.jpg
kehpt develop SHOOT JPEGs --style studio.json --exposure 0.3 --contrast 1.05 --min-stars 4
kehpt gallery SHOOT WarmProofs --look warm --title "Wedding proofs" --max-edge 1600
```

Use a new destination outside the shoot. These commands render keepers to new sRGB JPEGs and record output hashes in `manifest.json`. Development decodes the full RAW with camera white balance. Starter looks are `neutral`, `warm` and `mono`. Both commands accept exposure in stops, contrast and saturation multipliers, and an optional learned style. Each pair should show the same scene before and after editing. Learning fits three global colour curves. Local masks and subject-specific edits are outside that model. Experimental `--soften 0.25` uses a feathered face region with an edge-preserving filter. Inspect results before delivery.

With a native build from main after Desktop RC 1, run `kehpt proof Proofs` or choose **Deliver → Preview proof gallery** to open the gallery locally. For earlier versions, open the gallery’s `index.html` in your browser. Share only the proof folder through access-controlled hosting. The static gallery has no authentication or server-side storage. Anyone who can access the folder can download its JPEGs. Favourites stay in the viewer's browser. **Save list** downloads `favourites.json` for the viewer to return to you. Use `kehpt develop SHOOT Delivery --favourites favourites.json` with the same editing options as the proof export. Kehpt checks the returned list against a private record of the issued filenames, image IDs and original hashes in the project database. Unknown galleries, unissued photos, changed files or picks that are no longer eligible stop the export. Lists from older versions without a private record require manual matching. This check verifies membership. It cannot authenticate the sender. Confirm the client's choices before delivery. The list selects photos only. Later adjustments can change the result. No uploads, email or payments occur.

### Optional LightCraft editor controls for the Python reference

Kehpt uses a small native Rust component for a four-region tone curve, highlight-protecting vignette and film grain. The OpenCV and Python parts continue to handle culling, decoding and the basic editor. Choose one of the following ways to enable the advanced controls.

- **From source** with Rust 1.83 or newer. From the repository root run `cargo install --locked --offline --path crates/kehpt-render`. The crate has no external dependencies. Kehpt looks in Cargo's default installation directory (`$CARGO_HOME/bin` or `~/.cargo/bin`).
- **From GitHub Actions** for a matching build on [main](https://github.com/a45674567/kehpt/actions/workflows/reference.yml). Select a successful push for the same commit as your checkout, then download the `kehpt-render` artifact for your operating system and architecture. These are unsigned test builds retained for 30 days. After extracting, compare the executable's SHA-256 with the packaging step in the run log. Keep the notices with the binary. Set `KEHPT_RENDERER` to its trusted absolute path. GitHub may require sign-in to download artifacts.

For a downloaded binary on macOS or Linux, adapt the path below. On Windows use PowerShell and the path to the extracted executable.

```sh
chmod +x /path/to/kehpt-render
export KEHPT_RENDERER=/path/to/kehpt-render
```

```powershell
$env:KEHPT_RENDERER = 'C:\Tools\Kehpt\kehpt-render.exe'
```

Restart review in the same terminal. In **Develop**, expand **Tone curve**, **Vignette** or **Film grain**. The graph shows the actual tone curve applied by the native component. You can also apply the controls from the command line.

```sh
kehpt develop SHOOT Prints --shadows 25 --highlights -15 --vignette -20 --protect 60 --grain 12
kehpt gallery SHOOT Client --saved-edits
```

The renderer receives RGB pixels and settings through a local pipe. It handles SDR adjustments after the basic editor renders to 8-bit sRGB. This limits highlight recovery. Preview texture can differ from full-resolution texture. Edits from the previous editor open with neutral defaults. Exports that need unavailable native effects stop with a setup message. The base wheel does not include a native executable. See the [source and license notices](LICENSES-THIRD-PARTY.md#lightcraft-rendering-code).

## Development

```bash
git clone https://github.com/a45674567/kehpt.git
cd kehpt
pip install -e ".[dev]"
KEHPT_FACE_BACKEND=opencv pytest -q
```

Optional phase-2 dependencies (`onnxruntime>=1.15`, `scikit-learn>=1.3`) can be installed via `pip install -e ".[phase2]"`.

## License

MIT © Andre De Jager · See `LICENSE` and `CHANGELOG.md`.
