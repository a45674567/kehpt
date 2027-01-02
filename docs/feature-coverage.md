# Kehpt feature coverage

## 1. Mission

Build one open-source, local-first desktop tool that does everything two commercial products do:

- **Aftershoot** (aftershoot.com): AI culling, style-learning edits, retouching, client galleries.
- **Diem** (downloaddiem.com): a searchable catalogue of every hard drive and cloud account, with AI search, albums and file gathering.

Kehpt (formerly Fixxer) currently covers the core culling pipeline, review & learning loop (`kehpt insights` + `kehpt taste`), XMP export, and verified card ingest/pick delivery. The table tracks remaining work against public product descriptions.

The [Greycard review and priorities](GREYCARD.md) cover all 14 workflow chapters. This branch adds persistent edit snapshots, mask names and local colour, preview scopes, and opt-in Greycard and XMP recovery. Library and import preflight remain follow-up work.

## 2. Ground rules

1. **Open source.** Every dependency, model and bundled asset must have a licence compatible with the repo's licence (MIT). Record each one in `LICENSES-THIRD-PARTY.md` when it is added.
2. **Local-first.** Processing happens on the user's machine. No cloud upload, no required account, no telemetry. Anything networked (cloud drives, hosted galleries) is opt-in and clearly marked.
3. **Non-destructive.** Never modify originals. Write XMP sidecars and a project database; back up anything we overwrite.
4. **Verified.** Every copy is SHA-256 checked, with a manifest.
5. **Clean-room.** Build from public product pages, public docs and our own design. Don't decompile or inspect the commercial apps, and don't copy their UI assets, names, or bundled content (for example their pro-made editing styles).
6. **Explainable.** A user can always see why a photo was kept, rejected or marked Maybe.

## 3. Parity map

**RC** means implemented in a candidate build pending field validation. This table includes [Desktop RC 12](../NATIVE.md). Other statuses are **SHIPPED** (in `v0.4.0`), **PARTIAL** (a foundation exists), **PLANNED**, **RISK** (licence or feasibility question, see section 5).

### 3a. Aftershoot parity

| ID | Capability | Status | Notes |
| :-- | :-- | :-- | :-- |
| CULL-01 | Automated culling pass | SHIPPED | `kehpt cull`. The source preview can [compare keep rates](LIGHTROOM.md#compare-keep-rates) with saved decisions hidden. |
| CULL-02 | Scoring: sharpness, exposure, blinks, expression | SHIPPED | MediaPipe FaceLandmarker + OpenCV `< 5` Haar fallback (OpenCV 5 issue fixed in `v0.4.0`) |
| CULL-03 | Genre-aware presets | SHIPPED | `--genre`, `--target`, `--count`; genre changes re-score from stored sub-scores (`v0.4.0`) |
| CULL-04 | Burst grouping | SHIPPED | pHash + timestamp window; handles `--time-offset` per camera |
| CULL-05 | Intent-aware duplicates (true duplicate vs creative variation) | PARTIAL | [Survey byte-identical originals](LIGHTROOM.md#review-exact-copies) across folders with separate edits and ratings. [Compare variations](LIGHTROOM.md#compare-variations) against the actual reference frame that caused a burst split. Review matching RAW and JPEG files together and copy both originals. Optional ONNX grouping and a second check for changes in composition, brightness, colour and aspect ratio. Optional shutter bracket protection keeps whole sets for review. Strict evaluation reports ordinary bursts with several reference picks. Intent accuracy needs representative shoots. |
| CULL-06 | AI-assisted review (keep/reject UI) | SHIPPED | Local browser UI (`kehpt review`) with Keep/Reject/Maybe/Uncertain filters, filmstrip, and XMP export |
| CULL-07 | Survey (compare) mode, one-click rating brush, grid and loupe views | RC | Survey, keyboard stars, loupe, grid and click/drag rating brush. Compare original detail at the same position across a burst. [Browse migrated Lightroom stacks](LIGHTROOM.md#browse-lightroom-stacks) with virtual copies and independent ratings. |
| CULL-08 | Learns the user's culling preferences over time | SHIPPED | `kehpt insights` (`--apply`/`--reset`) + Phase 2 learned taste model (`kehpt taste`, `kehpt cull --taste`, `corrections.embedding_json`, optional `onnxruntime` embedder) in `v0.4.0` |
| EXP-01 | XMP sidecars for Lightroom Classic and Capture One | SHIPPED | Foreign sidecars protected by default. ExifTool read the expected values. Check the [empty-label discrepancy](release-checklist.md#xmp-reader-checks) in Lightroom Classic and Capture One. |
| EXP-02 | One-click hand-off to Photoshop, Bridge, Photo Mechanic, Lightroom | PARTIAL | Select an app from Desktop and open a new rendered JPEG with saved edits or explicitly pass the original. Application-specific catalogue imports remain unverified. |
| EDIT-01 | Learn an editing style from the user's edited photos | RC | Learn global or per-photo adaptive RGB curves from paired examples in Deliver. Measure transfer with CIEDE2000 on held-out pairs. Real camera and lighting coverage remains open. |
| EDIT-02 | Import a preset and learn its look from a few samples | PARTIAL | Preview supported global Camera Raw XMP fields and skipped settings, apply presets in batches, learn from paired renders and import sRGB 3D LUTs. Edit RGB and channel point curves, vibrance and eight colour bands. The native workspace imports [manual lens distortion](LIGHTROOM.md#correct-lens-distortion) and [recovers independent adjustments](LIGHTROOM.md#check-imported-edits) from incomplete Lightroom edits and presets. It separates [curve regions](LIGHTROOM.md#adjust-tone-curve-regions) from basic tone controls and accepts [colour grading and split toning](LIGHTROOM.md#grade-shadows-midtones-and-highlights), [Texture and Clarity](LIGHTROOM.md#adjust-texture-and-clarity), [sharpening controls](LIGHTROOM.md#sharpen-edges), complete Lightroom split settings and [black-and-white mix values](LIGHTROOM.md#mix-black-and-white). Assign an input-device ICC separately to a single-model RAW delivery or proof gallery. XMP import still skips camera profiles, white balance and local masks. |
| EDIT-03 | Bundled starter styles | RC | Neutral, warm and monochrome. |
| EDIT-04 | Built-in RAW editor (preview, adjust, export) | RC | RAW development in review, [native colour scopes](LIGHTROOM.md#read-the-waveform-parade-and-vectorscope) and [mask measurements](LIGHTROOM.md#measure-a-mask), adjustments, saved edits and JPEG downloads. Batch rendering via CLI. Optional Rust controls use LightCraft rendering code. Edit exposure and saturation with up to eight brush, guided subject, linear or radial masks. Refine contrasting edges, sample repeating colours or select against a solid studio background. Paint and erase on existing gradients. Native Develop also supports [luminance masks](LIGHTROOM.md#select-a-luminance-range) and [sampled colour ranges](LIGHTROOM.md#select-a-colour-range) independently or as limits on other masks. |
| EDIT-05 | Per-frame exposure and adjustment transfer | RC | Meter highlights and midtones, reuse adjustments with or without exposure and preserve saved edits during batch metering. Scene-aware learning remains open. |
| RET-01 | Skin, stray hair, glasses glare | PARTIAL | Experimental face smoothing and manual Heal and Clone spots. Automatic stray-hair and glare correction remain open. |
| RET-02 | Background replacement, distraction removal, clothing creases | PARTIAL | Replace a connected plain backdrop with a solid colour and repair small distractions using Heal or Clone. Complex scene segmentation and automatic crease removal remain open. |
| RET-03 | Retouch one image, sync intelligently across the batch | PARTIAL | Optionally match Heal and Clone patches across unedited keepers in the same burst. Reject weak or ambiguous translations and preserve saved edits. Test real motion, rotation and subject changes. |
| GAL-01 | Client galleries with proofing, favourites, downloads | PARTIAL | Static proofs, browser favourites and checked JSON return to full-resolution export. No hosted accounts or live sync. |
| GAL-02 | Face search and keyword search for clients | RC | Filter proofs by photographer-confirmed faces, shared keywords, photo numbers and favourites. No biometric uploads. |
| GAL-03 | Print and digital sales | PARTIAL | Optional price lists, offline requests, verified quotes and digital-only selections. Payments, tax, shipping and lab fulfilment remain open. |
| PLAT-01 | macOS, Windows and Linux | PARTIAL | CI configured for macOS, Windows and Linux. Field validation pending. |
| PLAT-02 | RAW, JPEG and TIFF support | RC | RAW, JPEG and TIFF including 16-bit grayscale preview conversion. On main, [project previews](release-checklist.md#raw-preview-recovery) recover from a damaged cache entry when the original is available. |
| PLAT-03 | Fully offline operation | SHIPPED | OpenCV fallback & `kehpt taste` (`scipy` solver) run offline; MediaPipe, CLIP search and Whisper use separate one-time online setup options |

### 3b. Diem parity

| ID | Capability | Status | Notes |
| :-- | :-- | :-- | :-- |
| ING-01 | Hash-verified card ingest into date folders | SHIPPED | `kehpt import` (plus `--rename`, `--cull`, `--backup` in `v0.4.0`). Desktop RC 12 supports selection across pages, checks for replaced folders, shows transfer progress, supports safe stopping and retry, records a scan plan and copy log, and can recheck either copy without the card. The [card assistant](../NATIVE.md#card-suggestions) suggests folders and date layouts. Automatic card offers require macOS. |
| CAT-01 | Catalogue every drive (metadata, folder tree, optional previews), browsable while unplugged | RC | Offline folder browsing and previews, named drives and incremental rescans. Reconnect moved deep-indexed drives after checksum verification. |
| CAT-02 | Sync depth levels: metadata only, light, deep | RC | Metadata, light and deep indexing. |
| CAT-03 | Connect cloud storage accounts | RC | Opt in to a read-only session for one configured rclone remote. Account setup stays in rclone. Anonymous Internet Archive playback checked. Account renewal and reconnect trials pending. |
| CAT-04 | Browse and play cloud files without downloading | RC | In-memory listings, folder search, photo previews and range playback without saving local media. Network transfers still apply. |
| CAT-05 | Find exact duplicates | RC | Compare SHA-256 hashes across deep scans, including offline entries. Read-only comparison. |
| SRCH-01 | Natural-language search by content, objects and mood | RC | Optional local CLIP ranking over cached photo previews. Download the model and index previews in batches from Desktop. Accuracy needs field validation. |
| SRCH-02 | Visual similarity search | RC | Offline pHash, colour and optional CLIP content matching for photos and representative video frames. One frame per clip. |
| SRCH-03 | Search by what is said (transcription) | RC | SRT and WebVTT search, opt-in on-device Whisper, transcript browsing and timestamp playback. Choose local tools, language and batch size from Desktop. |
| SRCH-04 | Face detection and grouping into people | RC | Opt-in Haar detection on cached previews, visually similar crops, manual group confirmation, name search and drive-level removal. Test real-world recall. |
| SRCH-05 | Places view on a world map from GPS | RC | Opt-in EXIF and QuickTime locations, local Natural Earth outlines, grouped pins, search and offline drill-down. |
| SRCH-06 | Saved searches that update themselves (smart bins) | RC | Text and photo descriptions rerun against current indexes. Saved searches also retain drive, folder, album and exact duplicate filters. |
| SRCH-07 | Custom tags | RC | Local tags via CLI and browser. |
| ALB-01 | Albums | RC | Local albums across indexed sources. |
| ALB-02 | Gather: say which drives to plug in, then collect the files | RC | Missing-drive preflight and verified gathering. |
| ALB-03 | Verified transfer to any destination | RC | SHA-256 verification and JSON manifests for local destinations. |
| VIEW-01 | Media browser with real-time playback | RC | Direct range playback for browser-supported files. Other local SDR clips can play through in 20-second FFmpeg sections, including individual AVCHD, DV and M2T clips with interlaced frame handling. Section changes may pause. |
| VIEW-02 | RAW photo preview | RC | Embedded RAW previews or half-size fallback, cached offline. |
| VIEW-03 | RAW video (R3D, BRAW) | RISK | Vendor SDK terms |
| VIEW-04 | In-app stabilisation (Gyroflow-class) | PARTIAL | Two-pass image stabilisation with local FFmpeg and libvidstab. On main, [gyro roll](../NATIVE.md#gyro-roll-on-main) accepts a GCSV log with manual timing or experimental automatic offset and linear clock drift matching. Optional [three-axis correction](../NATIVE.md#correct-pitch-and-yaw) uses a fixed rectilinear projection. [Gyroflow profile import](../NATIVE.md#use-a-gyroflow-lens-profile) supports fixed OpenCV Fisheye and Standard calibrations, including rational and thin-prism coefficients. Real camera validation, calibration from a chart, other lens models and rolling-shutter compensation remain open. |
| VIEW-05 | LUT preview overlay | RC | Preview 3D .cube files on cached stills and alongside playing SDR video. Export graded JPEGs, proofs and MP4 review copies. |
| VIEW-06 | Full metadata panel (codec, bitrate, frame rate, timecode, GPS, camera) | RC | Camera and exposure details on light or deep scans, including Canon CR3, Fujifilm RAF, Olympus ORF, Panasonic RW2 and plain Sigma X3F property lists. FFprobe adds available stream fields on deep scans. GPS requires opt-in. |

## 4. Full Rust migration

The [Studio port](RUST-PORT.md) covers all 65 operator command paths on Linux. This includes offline queues, resumable transfers and a coordinator with mutual TLS. Vaults, edits, media indexing, search, annotations, tag review, permissions, budgets, drive streaming, browser review, invitations, notifications and handovers run in Rust. Recipients can verify a delivery with a separate Rust executable. Media decoding uses FFmpeg and FFprobe. ExifTool provides optional embedded metadata and rclone handles remote pulls. The [standalone reader and writer](oml/OML-PACKAGES.md) inventories folders, detaches and embeds packages, validates parent revisions and recovers selected media. The [Rust archive tool](oml/OML-CONVERSION.md) supports tagged BagIt, flat RO-Crate and ASC MHL round trips. Native versions 0.3 through 0.5 can be converted without changing record bytes. Rust imports and exports legacy 0.1 and 0.2 packages offline. The [timeline tools](oml/OML-TIMELINES.md) gather OTIO, MLT and Blender report dependencies and audit a selected OTIO edit before restore. Python and Node.js readers provide independent checks. The migration tracker distinguishes command coverage from release readiness.

**RUST-01 · In progress** — The [native executable](../NATIVE.md) runs the end-to-end application without Python. Rust now owns the CLI, loopback server, SQLite workflows, scoring, standard and ONNX-extended taste models, LightCraft processing, proofing, library, CLIP inference and Whisper integration. Keep the Python reference until the compatibility and release checks below pass. Rust supports optional MediaPipe Tasks 1.4.0, parallel culling, staged runs, ICC conversion and verified executable upgrades and rollback. The Rust proof preview serves only the generated page and checksum-verified gallery JPEGs. Desktop packaging tests exercise the installed engine with an empty PATH, including a DNG round trip with the bundled decoder. The Rust desktop Reconnect screen and CLI verify whole-folder moves and snapshot the database. Individually renamed files still need the original layout. Outstanding checks include confidence and image-quality comparisons, platform-specific optional libraries and field recovery trials.

| Milestone | Completion check |
| --- | --- |
| Renderer and editor | Rust implements adjustments, RAW and raster decoding, colour management, interactive previews, learned profiles, proof and delivery rendering. Check both orientations at 48 MP in each installer and compare an edited chart against the previous releases. Representative camera comparisons still need field data. |
| Storage and transfer | Open existing project and library SQLite files. Preserve ratings, private proof records, XMP backups and manifests. Verify interrupted transfers, collisions and rollback. Export checks cover newly created and changed XMP packets and ambiguous case variants. |
| Catalogue and media | Reproduce offline scans, previews, metadata, albums, search, transcription and verified gathering. Validate upgrades on copies of existing databases. |
| Culling and learning | Port scoring, grouping, model setup, inference, human overrides and preference training. Check the expected automatic pick on a fresh chart across installer versions. Compare rankings, overrides and keeper recall against representative shoots. |
| Application and interfaces | Port CLI, guided mode, browser server and review, editing and proofing workflows. Exercise keyboard navigation, offline use, access controls and editor hand-off. |
| Distribution | Test upgrades from published RC 1, RC 3 and RC 4, rollback and removal on all three platforms. The Linux test also checks a Python-free Ubuntu image. Clean workstation tests and publisher signatures remain open. |

Keep the current application available as a reference during the transition. Each replacement needs compatibility tests with saved projects and the existing workflow. The migration is complete when supported workflows run on all three platforms without Python, the compatibility and release checks pass, and installers and recovery paths have been verified.
