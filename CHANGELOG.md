# Changelog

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
