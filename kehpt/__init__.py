"""
Kehpt — Open-source AI photo culling engine.
Phase 1 MVP: preview extraction, duplicate grouping,
sharpness scoring, eye-state detection, XMP export.
Phase 2: MediaPipe FaceLandmarker, model management.
v0.2: human overrides survive re-culls, `kehpt eval`, burst filmstrip in
the review UI, fail-soft face detection.
v0.3: `kehpt import`, sidecar protection, Maybe tier, scene/rename delivery,
per-camera clock offsets for burst grouping.
v0.4: star ratings & survey mode, `import --rename`/`--cull`, `--min-stars`,
`kehpt insights` & weight overrides, genre re-scoring, and learned taste model.
"""

__version__ = "0.5.0rc1"
__author__ = "Andre De Jager"
