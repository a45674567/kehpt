# Changelog

## 0.3.0

### Added
- **`fixxer import`**: copy photos from a card or folder into date folders (`2024-03-05/`, or any `strftime` layout via `--folder-format`). Every file is copied to a temporary name, hashed with SHA-256 and compared with the source before it is put in place; a mismatch stops the run. Anything already in the library (same content, wherever it is filed) is skipped. XMP sidecars travel with their photos. `--backup DIR` writes a second verified copy that keeps the card's own folder structure, `--dry-run` shows the plan, and `--list-cards` lists mounted cards. Each run writes an audit folder (`scan_manifest.csv`, `copy_log.csv`, `summary.json`) to `fixxer_import_logs/`. There is deliberately **no option to delete or move anything on the source**.
- **Maybe tier.** Borderline group-best frames within `--maybe-margin` (default 0.05) of the cut now get a yellow label instead of a reject. Review UI has a Maybe filter. `--maybe-margin 0` turns it off. Also settable as `maybe_margin` in the config file.
- **`copy-picks` layout options:** `--by-scene` (with `--scene-gap`), `--rename TEMPLATE` (tokens `{name} {seq} {scene} {date} {time} {camera} {star} {tier}`) and `--maybes` (copies Maybe frames into a separate `Maybe/` folder). Sidecars follow renamed images. Originals are never renamed.
- **`cull --time-offset CAMERA=SECONDS`** (repeatable): corrects one camera's clock when grouping bursts, so a burst shot on two bodies with unsynchronised clocks is grouped together. The camera name matches case-insensitively, whole or in part. It affects grouping only: stored capture times, XMP, renaming and scene folders keep each camera's own clock. An offset that matches no camera logs a warning; one that matches a camera ambiguously is an error.
- `fixxer export --overwrite-sidecars` and the same flag on `cull` (see Changed).

### Changed
- **Existing `.xmp` sidecars that Fixxer did not write (for example Lightroom's, which hold your develop settings) are no longer overwritten.** They are left untouched and counted in the export summary, the review UI and the interactive mode. Pass `--overwrite-sidecars` to replace them; each one is backed up to `<name>.xmp.fixxer-bak` first, and the backup is verified before the original is replaced.

### Fixed
- Changing `--phash-threshold`, `--timestamp-window` or a time offset on an existing project is no longer silently ignored. Previously the cluster stage skipped its rebuild whenever the image count was unchanged; it now rebuilds when any setting that shapes the groups changes. Projects created before 0.3.0 rebuild their groups once on the next run.

### Developer
- Test suite grows from 58 to 240 tests.
- One importer test no longer depends on filesystem listing order.

## 0.2.0

### Fixed
- **Re-running `fixxer cull` no longer erases your review decisions.** Manual keep/reject overrides from the review UI are now preserved, count toward the target, and stop the AI picking a second frame from a burst you've already decided.
- A face-detector failure no longer drops the whole image from the cull; the frame is scored on sharpness and exposure instead.
- Repeated overrides in the review UI no longer stack `[human-override]` onto the reason text.
- The version number now comes from one place (`fixxer/__init__.py`); the CLI and the XMP sidecars previously hard-coded `0.1.1`.
- Corrected the selection engine's docstring, which promised a keeper in every group.

### Added
- `fixxer eval` — compare Fixxer's picks with the frames you actually kept (precision, recall, burst-aware recall, biggest misses).
- `fixxer copy-picks` — copy keepers to another folder with SHA-256 verification, a JSON manifest, optional `Tier_A/B/C` folders and `--dry-run`. Originals are never moved.
- `fixxer stats` — camera, lens, focal-length and ISO breakdown with keep rates.
- `~/.fixxer/config.json` and `FIXXER_*` environment variables for default `cull` options (`fixxer config` shows what's active).
- Review UI: burst filmstrip in the lightbox to compare frames from the same group.
- `FIXXER_FACE_BACKEND=opencv|mediapipe` to force a face detector (useful offline and in CI).
- GitHub Actions: tests on macOS and Linux, and a PyPI publish workflow.
- Install via `pipx` (no manual PATH editing).

### Developer
- Test suite grows from 22 to 58 tests; tests no longer try to download models.

## 0.1.1
- Initial public release: burst grouping, sharpness / exposure / blink scoring, genre-aware selection, XMP export, browser review UI, MediaPipe face detection with OpenCV fallback.
