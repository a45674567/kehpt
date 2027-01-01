# Kehpt Roadmap

## Current priority

The [native workspace and Lightroom migration](docs/LIGHTROOM.md) are in source preview. The first release should let photographers open a project, compare frames, apply familiar presets and export a finished photo without leaving the window.

| Stage | Available on main | Before release |
| --- | --- | --- |
| Lightroom Classic migration | Catalog discovery, preview, [reconnecting moved catalogs](docs/LIGHTROOM.md#locate-a-moved-lightroom-catalog), drive mapping, verified copy, [resume with drive checks and an edit preview](docs/LIGHTROOM.md#resume-a-lightroom-copy), [searchable project presets](docs/LIGHTROOM.md#find-a-lightroom-preset), [stack browsing in catalog order](docs/LIGHTROOM.md#browse-lightroom-stacks), [preset compatibility review before and after copying](docs/LIGHTROOM.md#review-preset-compatibility), [partial edit recovery and review by setting](docs/LIGHTROOM.md#check-imported-edits), [refresh preview with new originals, version updates and conflicts](docs/LIGHTROOM.md#changes-after-the-move) and [offline search and remapping for missing originals](docs/LIGHTROOM.md#review-missing-originals) | Test multiple real catalog generations, physical drive removal during writes and large libraries on macOS, Windows and Linux. Measure the extra read time for content checks. Check the report against Lightroom metadata and reference renders. |
| Folder-based editing | Portable sidecars, [Lightroom XMP metadata and keyword hierarchies](docs/LIGHTROOM.md#open-a-folder-with-lightroom-xmp-files), versions, snapshots, history, [save conflict review](docs/LIGHTROOM.md#keep-both-versions-after-a-save-conflict), [recovery after a rename](docs/LIGHTROOM.md#reconnect-edits-after-a-rename), [incremental project archives](docs/LIGHTROOM.md#archive-and-restore-a-project), [selected-photo and project-wide edit recovery](docs/LIGHTROOM.md#restore-missing-or-damaged-edits), changed-original checks and preservation of XMP and Greycard files, including [Greycard edits on cards](NATIVE.md#preserve-greycard-edits-during-import) | Validate round trips after moving, renaming and restoring real projects. Test interrupted archiving on removable drives. Compare [synthetic recovery measurements](CONTRIBUTING.md#local-checks) with backup growth and restore times on large RAW shoots and removable drives. |
| Library and Cull | [Capture time, filename and rating sorts](docs/LIGHTROOM.md#sort-photos), [clock alignment by reference photo or offset](docs/LIGHTROOM.md#align-camera-clocks), [two-pair clock drift correction](docs/LIGHTROOM.md#correct-clock-drift), [portable clock corrections](docs/LIGHTROOM.md#save-and-restore-clock-alignment), [preview memory budgets](docs/LIGHTROOM.md#choose-preview-settings), [automatic recovery of damaged project thumbnails](docs/release-checklist.md#raw-preview-recovery), shared selection, filmstrip, [metadata search, keyboard grid navigation and decision undo](docs/LIGHTROOM.md#work-through-a-shoot), [combined rating, flag and colour filters](docs/LIGHTROOM.md#filter-by-rating-flag-and-colour-label), loupe, [linked 1:1 comparison with focus peaking](docs/LIGHTROOM.md#inspect-focus-at-11), [pinned comparisons across bursts](docs/LIGHTROOM.md#compare-across-bursts), [paired variation review](docs/LIGHTROOM.md#compare-variations), survey, rating shortcuts, [reversible reject review](docs/LIGHTROOM.md#review-rejected-photos), [classic pick review](docs/LIGHTROOM.md#bring-over-classic-kehpt-picks), suggested picks, [exact copies across folders](docs/LIGHTROOM.md#review-exact-copies), [import checks](docs/LIGHTROOM.md#check-imported-files-in-library) and [single-edit restore](docs/LIGHTROOM.md#restore-a-missing-imported-edit), Second Look and a [read-only check against saved keepers](docs/LIGHTROOM.md#check-saved-picks) | Measure keeper recall, surfaced rejects and review time on independently labelled shoots. Test older databases and large batches on external drives. Measure keypress to display latency on real shoots alongside the [synthetic search and grid tests](CONTRIBUTING.md#local-checks). Check screen reader and high contrast support on each platform. |
| Develop and Deliver | [Film negative conversion and selective sync](docs/LIGHTROOM.md#convert-a-film-negative), [external editing and verified retouch returns](docs/LIGHTROOM.md#edit-a-copy-in-another-application) with [source comparison after renames](docs/LIGHTROOM.md#compare-a-retouch-after-a-rename), [16-bit and float working TIFFs](docs/LIGHTROOM.md#save-a-working-tiff), [Shadow tint and RGB primaries](docs/LIGHTROOM.md#adjust-colour-calibration), [Linear RAW colour and grey-point sampling](docs/LIGHTROOM.md#set-white-balance-from-the-original), [histogram and clipping warnings](docs/LIGHTROOM.md#check-colour-and-clipping), [waveform, parade and vectorscope](docs/LIGHTROOM.md#read-the-waveform-parade-and-vectorscope) with [selected-mask readings](docs/LIGHTROOM.md#measure-a-mask), [full-resolution RGB pins](docs/LIGHTROOM.md#compare-rgb-readings), [reversible Lightroom panel switches](docs/LIGHTROOM.md#turn-adjustments-on-or-off), [selective settings sync](docs/LIGHTROOM.md#sync-develop-settings), [reversible cropping, rotation, flipping and straightening](docs/LIGHTROOM.md#crop-a-photo), [manual lens distortion correction](docs/LIGHTROOM.md#correct-lens-distortion), [Lightroom framing with mirrored orientations, tilt correction and DNG crop margins](docs/LIGHTROOM.md#check-imported-framing), [four colour wheels and split toning](docs/LIGHTROOM.md#grade-shadows-midtones-and-highlights), [Texture and Clarity](docs/LIGHTROOM.md#adjust-texture-and-clarity), [Dehaze](docs/LIGHTROOM.md#reduce-haze-or-add-mist), [noise reduction](docs/LIGHTROOM.md#reduce-noise), [sharpening](docs/LIGHTROOM.md#sharpen-edges), [Whites and Blacks with Lightroom preset support](docs/LIGHTROOM.md#set-whites-and-blacks), separate eight-band [black-and-white](docs/LIGHTROOM.md#mix-black-and-white) and colour mixers, [four adjustable tone curve regions](docs/LIGHTROOM.md#adjust-tone-curve-regions), editable RGB and channel curves, [sampled colour](docs/LIGHTROOM.md#select-a-colour-range) and [luminance ranges](docs/LIGHTROOM.md#select-a-luminance-range), guided and automatic masks, [four mask inspection views](docs/LIGHTROOM.md#inspect-mask-edges), brushes, heal and clone, preset import, single JPEGs and [resumable batches](docs/LIGHTROOM.md#resume-a-jpeg-batch), [resumable offline proof galleries](docs/LIGHTROOM.md#resume-a-proof-gallery), [resumable client deliveries](docs/LIGHTROOM.md#resume-a-client-delivery), [delivery history and JPEG lookup](docs/LIGHTROOM.md#find-an-exported-jpeg), [reopening verified edits in Develop](docs/LIGHTROOM.md#reopen-a-delivered-edit) after [moving originals](docs/LIGHTROOM.md#after-moving-an-original), [verified returns after renames](docs/LIGHTROOM.md#return-favourites-after-a-rename) and [per-version proof comparisons and export choices](docs/LIGHTROOM.md#compare-changed-favourites) | Compare framing with real Lightroom exports across camera orientations and RAW active areas. Check tilted crops, mirrored images and manual distortion correction on real lens charts. Check RAW colour against calibrated charts and camera reference renders. Validate full-size edges, repairs and 1:1 latency on real shoots. Compare the [1,000-proof synthetic check](CONTRIBUTING.md#local-checks) with real galleries on external drives and measure review time with full-size originals. Compare results against independent reference edits. |

The [feature map](docs/feature-coverage.md) tracks earlier milestones. Advanced work follows the core photography workflow.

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
- **Distribution** tests packaged upgrades and rollback from RC 1, RC 3, RC 4 and RC 9. The Linux package runs a [4,000-frame repeatability check](docs/release-checklist.md#repeatable-large-shoot-check). Linux browser checks exercise saved edits and video playback with generated media.

### Optional tools in RC 6

[Automatic masks](NATIVE.md#automatic-subject-masks-on-main) use optional BiRefNet Lite for selection and ViTMatte for edge refinement. Both run locally in the Rust editor. The [ten-composite check](docs/release-checklist.md#automatic-mask-checks-on-main) shows lower average edge error after refinement, with substantial residual error in a busy scene. Real-hair validation and performance on target hardware remain open.

[Gyro roll](NATIVE.md#gyro-roll-on-main) corrects brief roll jitter in short SDR clips using a Gyroflow log. Set timing manually or match motion to a log that started up to two seconds early. On main, optional clock drift matching checks the beginning, middle and end. [Three-axis correction](NATIVE.md#correct-pitch-and-yaw) adds pitch and yaw for rectilinear footage with a known horizontal field of view. [Gyroflow lens profiles](NATIVE.md#use-a-gyroflow-lens-profile) let you correct calibrated OpenCV Standard and Fisheye footage before stabilisation. Three-axis exports use a faster perspective transform for eligible clips up to 512 frames on supported FFmpeg builds. [Synthetic video tests](docs/release-checklist.md#camera-video-checks) cover constant and variable frame timing. Camera validation is pending.

### Seven-phase photography roadmap

[Desktop RC 6](https://github.com/a45674567/kehpt/blob/desktop-v0.5.0-rc.6/docs/studio.md) has the first implementation. [Desktop RC 7](docs/studio.md) adds the following changes. See [workflow references and licence boundaries](LICENSES-THIRD-PARTY.md#photography-workflow-references).

| Phase | Available in RC 6 | Added in RC 7 | Next acceptance check |
| --- | --- | --- | --- |
| 1 | Progressive contact sheet and live job progress | Stop import, checks or verification and retry safely | Interrupt [paired imports](NATIVE.md#keep-raw-and-jpeg-together-during-import) on slow removable drives |
| 2 | Mixed search, model status and compact FP16 index | Save and reopen image and text queries, including offline references | Measure latency and relevance on large catalogues |
| 3 | Visual comparison, explicit face decisions and keyword suggestions | Dismiss and restore visual pairs while preserving checksum matches | Measure false positives on consented portrait sets |
| 4 | Linear RAW development, detail previews and 16-bit or floating TIFF | Sample a neutral point and inspect a larger crop | Compare [synthetic ramps](docs/LIGHTROOM.md#linear-colour-checks-on-linux) with calibrated camera charts |
| 5 | Local tiled SwinIR and Real-ESRGAN | Blend with the original or a Lanczos enlargement in linear light | Check print quality, artifacts and processing time across a full shoot |
| 6 | Translation-aligned fusion, HDR and focus stacking | Compensate for small focus breathing when the scene supports it | Test motion and breathing across real lenses |
| 7 | Horizontal panoramas and optional GPU finishing | Vertical sweeps and CPU/GPU white balance | Test physical Metal, Vulkan and DirectX adapters and wide-angle distortion |

## Work on main after RC 10

These features require a [source build](README.md#build-from-source). Each row is a step towards the corresponding milestone. Only RC 10 is covered by the RC 10 installer checks.

| Milestone | Available to try | What still needs evidence |
| --- | --- | --- |
| RC 11 · Cull | **Review → Second Look** explains weak keepers, borderline misses and alternatives with better focus or fewer blink flags. Manual picks and protected brackets stay out. [Check saved picks](docs/LIGHTROOM.md#check-saved-picks) measures the two queues with decisions hidden. [Compare keep rates](docs/LIGHTROOM.md#compare-keep-rates) reports review effort and keeper recall across targets from one ranking. | Compare keeper recall, false alarms and review time with and without the queue on independently labelled shoots. Check preference learning on unseen events. |
| RC 12 · Develop | In **Local masks**, enable **Refine hair and soft edges with ViTMatte** before automatic selection. The two local workers run in sequence. A narrower trimap can preserve small foreground regions. [Inspect mask edges](docs/LIGHTROOM.md#inspect-mask-edges) at 1:1 using greyscale coverage or the edited photo against black and white. | Measure hair edges, spill and undo on labelled portraits. Check supported RAW colour, memory use and latency on each platform. |
| RC 13 · Library | Album searches use the membership index. Exact scoring reuses fixed-size buffers for FP16 and FP32. CI exercises 100k and 1M synthetic assets in memory and reopens a 100k catalogue on disk. [Stop a scan](NATIVE.md#stop-a-library-scan) while keeping the previous catalogue. [Verify a replacement drive](NATIVE.md#when-a-different-drive-uses-the-same-path) at the same path. [Review a shoot or drive move](NATIVE.md#move-a-shoot-or-reconnect-a-drive) with file counts and both locations. Kehpt rechecks the reviewed links before updating them. In **Reconnect → Shoot**, find renamed photos by checksum. | Check disk-backed cold starts, relevance and memory on real catalogues. Test recovery across disconnected drives and conflicting sidecars. |
| RC 14 · Processing | Exposure fusion and HDR use the reference near moving edges across tile boundaries. [Inspect alignment](docs/studio.md#inspect-alignment-before-export) for each pair and check full-resolution detail before saving. [Reopen saved merges](docs/studio.md#reopen-a-saved-merge) with verified originals. | Test handheld brackets, parallax and moving people. Check GPU output and fallback across physical adapters before expanding GPU coverage. |
| RC 15 · Film | The [shot timeline](docs/FILM.md#shot-timeline-on-main) shows overlaps and lets you [play your export range](docs/FILM.md#play-a-selected-range) with an [optional recording](docs/FILM.md#preview-a-recording). [Edit shot timing and tracks](docs/FILM.md#edit-shot-timing-and-tracks), play a draft and save a separate revision. [Camera frame rates](docs/FILM.md#camera-frame-rates-on-main) include 23.976, 29.97, 47.952 and 59.94 fps. | Check mixed-rate camera recordings with motion and compare sound against export on physical audio devices. |

### Reproduce the search check

The Linux workflow runs the same album and whole-library queries in memory and on disk. Each test checks that repeated queries return the same results, counts vector comparisons and catches full scans on the small album. It prints first, median and 95th percentile times in microseconds. The file test opens a fresh SQLite connection for each query type and reports open time separately. The operating system may still cache the file. Both tests exclude model startup and indexing time. Record hardware, storage and build profile with timing results.

```sh
for n in 100000 1000000; do
  KEHPT_BENCH_ASSETS="$n" cargo test --release --locked -p kehpt --bin kehpt models::seeded_catalogue_latency -- --ignored --exact --nocapture
done
KEHPT_BENCH_ASSETS=100000 cargo test --release --locked -p kehpt --bin kehpt models::seeded_catalogue_file_latency -- --ignored --exact --nocapture
```

### Reconnect renamed originals on main

Use **Verify Originals** before reorganising a shoot. For names that have already changed, go to **Reconnect → Shoot → Renamed photos inside this shoot**. Choose **Find Matches**, check every old and new path, then choose **Reconnect Matches**. A change to those matches invalidates the preview. The CLI equivalent is `kehpt relink-renamed SHOOT --dry-run` followed by `kehpt relink-renamed SHOOT --expect TOKEN` with the returned `planToken`.

Kehpt requires one matching file per missing original with the same extension and recorded SHA-256, inside the existing shoot. It rejects partial matches, ambiguous copies and broken RAW/JPEG pairs. It backs up the project database before updating paths together. It leaves photos and sidecars in place. For a whole-folder move, use the [original reconnect workflow](NATIVE.md#move-a-shoot-or-reconnect-a-drive).

## Remaining milestones

1. Extend the [ten-camera checks](docs/release-checklist.md#local-checks-ahead-of-rc-5) to representative RAW shoots. Measure large-shoot performance and review accuracy on clean installations.
2. Extend the [synthetic and portrait cutout checks](docs/release-checklist.md#subject-edge-checks) to real hair and complex backgrounds. The [camera profile assessment](docs/release-checklist.md#camera-profile-assessment) covers independent ICC conversion checks and DCP feasibility. Verify DCP colour stages separately before offering import. Validate ICC transforms and learned styles on held-out, colour-managed reference shoots.
3. Extend the [initial search and speech checks](docs/release-checklist.md#offline-library-trials) using the [local library evaluation](NATIVE.md#measure-library-search-and-speech) on consented fixtures. Record search relevance, speech word errors and opt-in People ranking quality.
4. Extend the [authenticated local WebDAV and anonymous Internet Archive checks](docs/release-checklist.md#offline-library-trials) to authenticated providers, including session renewal. Test synced logs on camera clips. Validate automatic offset, linear clock drift matching and three-axis correction on camera recordings. Check Standard and Fisheye profiles against real grid shots. Add chart calibration, sensor tilt, additional lens models and rolling-shutter compensation. Extend codec coverage and review vendor SDK terms for professional RAW video.
5. Add authenticated client feedback and provider-specific commerce only with configured hosting and service agreements.

See [the coverage table](docs/feature-coverage.md) for feature-level scope.

## Rust migration

The Rust executable runs the full workflow from card import to proof return. Next compare rankings, face detection, colour and saved-edit output against reference shoots, then validate install and rollback on clean machines. Track the milestones and compatibility requirements in [RUST-01](docs/feature-coverage.md#4-full-rust-migration).
