# Handover

> **RULE (the user's, explicit): at the end of EVERY round, deliver all 3 files together: `GOALS.md`, `HANDOVER.md` and a zip of the project so far (`kehpt-progress-<major>-<NN>.zip`).**
> The zip alone is never enough. Rewrite this file each round. See `GOALS.md` for the full standing instructions.

## State at a glance

- **Project:** Kehpt (pronounced "kept"; renamed from `fixxer` at v0.3.0), a local-first AI photo culling CLI plus review UI. Author: Andre De Jager. Licence: MIT.
- **Version in code:** `0.4.0` (`kehpt/__init__.py`), with `CHANGELOG.md` folded into `0.4.0 (2026-12-14)`.
- **This snapshot:** `kehpt-progress-0-15`.
- **Tests:** 414 passing (`KEHPT_FACE_BACKEND=opencv pytest -q`, about 14 seconds; also verified with `tests/test_taste.py` passing when `scikit-learn` and `onnxruntime` are absent, matching `.github/workflows/tests.yml`).
- **Platform:** developed for macOS (Apple Silicon or Intel); tested in CI on macOS and Linux, Python 3.10 and 3.12. `pyproject.toml` declares Python `>=3.9`.

## How to run it

```bash
pip install -e ".[dev]"                   # add [phase2] for scikit-learn + onnxruntime
KEHPT_FACE_BACKEND=opencv pytest -q      # run the tests without MediaPipe
kehpt cull ~/Desktop/MyShoot --genre wedding --target 20
kehpt review ~/Desktop/MyShoot           # http://localhost:7842
kehpt taste train ~/Desktop/MyShoot      # learn your taste from review calls
kehpt cull ~/Desktop/NextShoot --taste   # score using your learned taste model
kehpt copy-picks ~/Desktop/MyShoot /Volumes/Drive/Picks --tiers --min-stars 3
kehpt eval ~/Desktop/MyShoot ~/Desktop/Delivered --min-stars 4
```

## Code map (`kehpt/`)

| Module | Role |
| :--- | :--- |
| `cli.py` | Click commands: `cull`, `review`, `export`, `status`, `import`, `eval`, `copy-picks`, `insights`, `taste`, `stats`, `config`, `setup` |
| `pipeline.py` | Orchestrates ingestion, scoring, clustering and selection |
| `ingestion.py` | Finds files, extracts previews and EXIF |
| `scoring.py` | Sharpness, exposure, blink and expression scoring; MediaPipe FaceLandmarker with OpenCV fallback |
| `clustering.py` | Burst and duplicate grouping (perceptual hash plus timestamp window, per-camera `--time-offset`) |
| `selection.py` | Picks keepers per group and genre, Maybe tier, preserves human decisions; assigns an initial star per kept frame |
| `export.py` | XMP sidecar writer; never overwrites foreign sidecars without `--overwrite-sidecars` |
| `db.py` / `models.py` | SQLite project state (`.kehpt.db`, with `scores.taste_score` auto-migration) and model file management |
| `importer.py` | Verified card ingest into date folders (SHA-256, audit logs, `--rename`, `--cull`) |
| `delivery.py` | `copy-picks`: verified copy of keepers (tiers, scenes, rename, maybes, `--min-stars`) with a JSON manifest |
| `evaluate.py` | `kehpt eval`: precision / recall / F1 and burst-aware recall against your delivered picks; `--min-stars` filter |
| `insights.py` | `kehpt insights`: reads the corrections table, suggests weight changes and proposes one-step adjustments |
| `weights.py` | Per-project overrides in `.kehpt_weights.json`: validate, load, save, effective weights, recompute composites from stored sub-scores |
| `taste.py` | Phase 2 learned taste model: 24-feature visual/IQA/EXIF extraction + optional ONNX embeddings (`onnxruntime`), logistic regression trainer (`scikit-learn` with `scipy` fallback), global `~/.kehpt/taste_model.json` & project `.kehpt_taste.json`, plain-English explanations, and composite blending |
| `stats.py` | Camera, lens and ISO breakdowns |
| `config.py` | `~/.kehpt/config.json` and `KEHPT_*` environment overrides (including `taste_weight`) |
| `ui/server.py` | Flask review UI (keep, reject, star rating, survey mode, filters; writes `corrections.embedding_json`) |
| `ui/tui.py` | Interactive guided mode |

Tests live in `tests/` (shared fixture `make_project` in `conftest.py`). Feature status and milestones live in `ROADMAP.md` and `CHANGELOG.md`.

## What was built recently (now released in `0.4.0`)

- **Latest round:** Prepared the `0.4.0` GitHub release: bumped `__version__` to `"0.4.0"` in `kehpt/__init__.py`, folded `Unreleased` into `## 0.4.0 (2026-12-14)` in `CHANGELOG.md`, updated `README.md` (`# kehpt, version 0.4.0`) and `ROADMAP.md`, updated the interactive TUI header in `kehpt/ui/tui.py` from `fixxer` to `kehpt`, added `.kehpt_weights.json` and `.kehpt_taste.json` to `.gitignore`, and ensured `tests/test_taste.py` passes cleanly without `[phase2]` extras (as in GitHub Actions CI).
- Before that: added `ROADMAP.md` summarising completed milestones, `0.4.0` work, and future candidates.
- Before that: Phase 2 learned taste model (`kehpt/taste.py`, `tests/test_taste.py` with 19 tests). Review overrides (`/api/override/<id>`) and rescue ratings (`/api/rate/<id>`) populate `corrections.embedding_json` with a 24-feature vector (IQA sub-scores, EXIF context, and preview visual descriptors), plus optional L2-normalised ONNX visual embeddings (`onnxruntime`, `--onnx` / `KEHPT_EMBEDDER_ONNX`). `kehpt taste train` fits an L2-regularised logistic regression model (`scikit-learn` or `scipy` fallback) and saves to `~/.kehpt/taste_model.json` (`KEHPT_TASTE_MODEL`) or `.kehpt_taste.json`. `kehpt cull --taste` / `--taste-weight` blends `taste_score` into `composite`.
- Before that: `kehpt eval --min-stars N` (`kehpt/evaluate.py`, 13 tests in `tests/test_eval.py`); genre re-scoring and `kehpt insights --apply` / `--reset` (`kehpt/weights.py`); star ratings and survey mode (`POST /api/rate/<id>`); `kehpt import --rename` and `--cull`; `kehpt copy-picks --min-stars N` and review UI minimum-star filter; `kehpt insights`.

## Decisions to keep

- Originals and the card are never modified, moved or deleted; every copy is SHA-256 verified before placement.
- Human review decisions (keep, reject, stars) survive re-culls and count as corrections.
- Existing foreign `.xmp` sidecars are left alone unless `--overwrite-sidecars` (with a verified backup).
- Everything runs locally; no photo data leaves the machine.
- Rating thresholds (`--min-stars` in `copy-picks`, the review UI and `eval`) are always inclusive, and an unrated frame counts as 0 stars.
- `scikit-learn` and `onnxruntime` remain optional `phase2` extras; the core test suite runs cleanly without them (with `scipy` solver fallback and neutral/stubbed ONNX support).

## Next candidates (not started, none chosen yet)

1. Push `0.4.0` to GitHub, tag `v0.4.0`, and publish the GitHub Release (triggers `.github/workflows/publish.yml`).
2. Downloadable ONNX visual embedder in `kehpt setup` and cross-shoot taste evaluation (see `ROADMAP.md`).

## Open questions

- None outstanding.
