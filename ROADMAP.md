# Kehpt Roadmap

Overview of completed milestones, work ready for the next release, and future candidates. (Reconstructed from `CHANGELOG.md` and `HANDOVER.md`; neither `kehpt-progress-0-04.zip` nor `kehpt-progress-0-13.zip` previously contained a `ROADMAP.md`.)

## Completed

### v0.1.1 — Core Culling Engine
- Burst and duplicate grouping (perceptual hash + timestamp window)
- Image quality scoring: noise-aware sharpness, exposure, blink detection, and smile/expression (`MediaPipe FaceLandmarker` with `OpenCV` Haar fallback)
- Genre-aware selection (`general`, `wedding`, `portrait`, `event`, `sport`, `landscape`, `documentary`)
- Non-destructive XMP sidecar export and local Flask review UI (`kehpt review`)

### v0.2.0 — Evaluation, Verified Delivery & Persistence
- Preservation of manual review overrides across re-culls
- `kehpt eval` (precision, recall, burst-aware recall, F1 against delivered picks)
- `kehpt copy-picks` (SHA-256 verified delivery, JSON manifest, `Tier_A/B/C`, `--dry-run`)
- `kehpt stats` (camera, lens, focal length, and ISO keep-rate breakdowns)
- `~/.kehpt/config.json` and `KEHPT_*` environment configuration (`kehpt config`)
- Burst filmstrip in the review UI lightbox; `KEHPT_FACE_BACKEND` offline/CI toggle; CI test & publish workflows

### v0.3.0 — Card Ingest, Sidecar Safety & Multi-Camera Sync
- `kehpt import` (SHA-256 verified ingest into date folders, duplicate deduplication, `--backup`, `--list-cards`, CSV/JSON audit logs; never modifies the source)
- Maybe tier (`--maybe-margin`) with yellow XMP labels and Maybe review filter
- `kehpt copy-picks --by-scene`, `--rename`, and `--maybes`
- `kehpt cull --time-offset CAMERA=SECONDS` for unsynchronised multi-camera bursts; automatic re-clustering when grouping settings change
- Protection for foreign `.xmp` sidecars (e.g., Lightroom develop settings), with verified `.kehpt-bak` backups under `--overwrite-sidecars`

### v0.4.0 (2026-12-14) — Ratings, Insights & Learned Taste
- Star ratings (`0`–`5`) and side-by-side burst survey mode (`S`) in `kehpt review` (`POST /api/rate/<id>`)
- `kehpt import --rename` and `kehpt import --cull`
- `kehpt copy-picks --min-stars N` and minimum-star filter in `kehpt review`
- `kehpt eval --min-stars N`
- `kehpt insights` (`--apply`, `--reset`, `.kehpt_weights.json`) and instant composite re-scoring on `--genre` changes
- Fixes: `Cmd+R` reload handling in review UI; OpenCV `< 5` version cap and graceful cascade fallback warning
- **Phase 2 ML learned taste model** (`kehpt/taste.py`): `corrections.embedding_json` populated during review (24 visual, IQA, and EXIF features plus optional `onnxruntime` visual embeddings), `kehpt taste train/apply/status/predict/reset`, `kehpt cull --taste` / `--taste-weight`, `.kehpt_taste.json`, `scores.taste_score`

## Next Up

- **v0.5.0 / Future Candidates** *(not started)*:
  - **Downloadable ONNX visual embedder in `kehpt setup`**: Offer an optional local vision encoder in `models.py` so `onnxruntime` visual embeddings work out of the box without supplying a custom model via `KEHPT_EMBEDDER_ONNX`.
  - **Taste evaluation & calibration**: Compare `kehpt eval` metrics with and without `--taste` across shoots, and explore blending/confidence calibration.
  - **Review UI & workflow polish**: Additional keyboard/batch review ergonomics and packaged desktop distribution improvements.
