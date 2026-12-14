"""
pipeline.py — Main pipeline orchestrator.

Coordinates four stages:
  1. Ingestion   — scan files, extract previews + EXIF
  2. Clustering  — group duplicates/bursts by time + pHash
  3. Scoring     — IQA: sharpness, exposure, face/eye state
  4. Selection   — rank and apply keep/reject decisions

Each stage is idempotent: re-running picks up where it left off.
"""

import time
import logging
from pathlib import Path
from dataclasses import dataclass, field
from typing import Dict, List, Optional, Callable

from . import __version__
from .db import ProjectDB
from .ingestion import ingest_directory
from .clustering import run_clustering, cluster_settings, offset_report
from .scoring import run_scoring
from .selection import run_selection

log = logging.getLogger("kehpt.pipeline")


@dataclass
class PipelineConfig:
    directory:        Path
    genre:            str   = "general"
    target_pct:       Optional[float] = None
    target_count:     Optional[int]   = None
    recursive:        bool  = True
    ingest_workers:   int   = 4
    score_workers:    Optional[int] = None
    phash_threshold:  int   = 12
    timestamp_window: float = 3.0
    maybe_margin:     float = 0.05   # 0 disables the Maybe tier
    time_offsets:     Dict[str, float] = field(default_factory=dict)  # camera -> seconds, grouping only
    use_taste:        Optional[bool]  = None
    taste_weight:     Optional[float] = None
    taste_model_path: Optional[Path]  = None
    moment_model: Optional[Path] = None
    similarity: float = 0.96


@dataclass
class StageResult:
    name:    str
    success: bool
    count:   int   = 0
    elapsed: float = 0.0
    skipped: int   = 0
    error:   str   = ""


@dataclass
class PipelineResult:
    stages:        List[StageResult] = field(default_factory=list)
    total_elapsed: float = 0.0

    @property
    def success(self):
        return all(s.success for s in self.stages)

    def summary(self) -> str:
        lines = [f"-- Kehpt {__version__} Pipeline Results ---------------------"]
        for s in self.stages:
            status  = "OK" if s.success else "FAIL"
            skipped = f"  ({s.skipped} already done)" if s.skipped else ""
            lines.append(
                f"  [{status}] {s.name:<16} {s.count:>5} items  "
                f"({s.elapsed:.1f}s){skipped}"
            )
            if s.error:
                lines.append(f"      Error: {s.error}")
        lines.append(f"  Total time: {self.total_elapsed:.1f}s")
        return "\n".join(lines)


class Pipeline:
    """Main Kehpt pipeline."""

    def __init__(self, config: PipelineConfig,
                 on_progress: Optional[Callable] = None):
        self.config      = config
        self.on_progress = on_progress
        self.db          = ProjectDB(config.directory)
        self._prev_genre = None   # genre the project was last run with

    def _progress(self, stage: str, current: int, total: int, detail: str = ""):
        if self.on_progress:
            self.on_progress(stage, current, total, detail)

    def run(self, stages: List[str] = None) -> PipelineResult:
        """Run the full pipeline or a named subset of stages."""
        all_stages = ["ingest", "cluster", "score", "select"]
        run_stages = stages or all_stages

        result        = PipelineResult()
        t_total_start = time.time()

        with self.db.connect():
            self._prev_genre = self.db.get_meta("genre")
            self.db.set_meta("kehpt_version", __version__)
            self.db.set_meta("genre",          self.config.genre)
            self.db.set_meta("directory",      str(self.config.directory))
            self.db.set_meta("last_run",       time.time())

            for stage_name in run_stages:
                if stage_name not in all_stages:
                    log.warning(f"Unknown stage: {stage_name}, skipping")
                    continue

                t_start = time.time()
                log.info(f"-- Stage: {stage_name.upper()} --")

                try:
                    count, skipped = self._run_stage(stage_name)
                    elapsed        = time.time() - t_start
                    result.stages.append(StageResult(
                        name=stage_name, success=True,
                        count=count, elapsed=elapsed, skipped=skipped,
                    ))
                    log.info(
                        f"Stage {stage_name}: {count} processed, "
                        f"{skipped} skipped, {elapsed:.1f}s"
                    )
                except Exception as e:
                    elapsed = time.time() - t_start
                    log.error(f"Stage {stage_name} failed: {e}", exc_info=True)
                    result.stages.append(StageResult(
                        name=stage_name, success=False,
                        elapsed=elapsed, error=str(e),
                    ))
                    break

        result.total_elapsed = time.time() - t_total_start
        return result

    def _run_stage(self, stage: str):
        """Run one stage. Returns (processed_count, skipped_count)."""
        cfg = self.config

        if stage == "ingest":
            count = ingest_directory(
                directory=cfg.directory,
                db=self.db,
                recursive=cfg.recursive,
                workers=cfg.ingest_workers,
                progress_callback=lambda c, t, n: self._progress("ingest", c, t, n),
            )
            total   = self.db.image_count()
            skipped = total - count
            return count, skipped

        elif stage == "cluster":
            wanted         = cluster_settings(cfg.phash_threshold,
                                              cfg.timestamp_window,
                                              cfg.time_offsets)
            wanted["algorithm"] = 2
            if cfg.moment_model:
                from .delivery import sha256_file
                wanted["moment_model"] = sha256_file(cfg.moment_model)
                wanted["similarity"] = cfg.similarity
            last_clustered = self.db.get_meta("last_clustered_image_count", 0)
            last_settings  = self.db.get_meta("cluster_settings")
            current_count  = self.db.image_count()
            # A rebuild is needed if the photos changed OR any setting that
            # shapes the groups changed (threshold, window, camera offsets).
            if (last_clustered == current_count and last_settings == wanted
                    and self.db.get_groups()):
                log.info(f"Cluster: nothing changed ({current_count} images, "
                         f"same settings), skipping rebuild")
                return 0, current_count
            if last_settings is not None and last_settings != wanted:
                log.info("Cluster: settings changed since last run, rebuilding groups")
            if cfg.time_offsets:
                applied, unmatched = offset_report(self.db.get_images(),
                                                   cfg.time_offsets)
                for key, n in applied.items():
                    if n:
                        log.info(f"Cluster: offset for {key!r} "
                                 f"({cfg.time_offsets[key]:+g}s) shifts {n} frames")
                for key in unmatched:
                    log.warning(f"Cluster: --time-offset {key!r} matches no "
                                f"camera in this shoot")
            count = run_clustering(
                db=self.db,
                phash_threshold=cfg.phash_threshold,
                timestamp_window=cfg.timestamp_window,
                time_offsets=cfg.time_offsets,
                moment_model=cfg.moment_model, similarity=cfg.similarity,
                progress_callback=lambda c, t: self._progress("cluster", c, t),
            )
            self.db.set_meta("last_clustered_image_count", current_count)
            self.db.set_meta("cluster_settings", wanted)
            return count, 0

        elif stage == "score":
            from .weights import (load_overrides, effective_weights, signature,
                                  recompute_composites)
            from .taste import (resolve_taste_model, taste_signature,
                                apply_taste_to_db)
            overrides, _ = load_overrides(self.db.project_dir, cfg.genre)
            if overrides:
                log.info(f"Using weight overrides from .kehpt_weights.json: {overrides}")
            taste_model, eff_taste_w, taste_src = resolve_taste_model(
                self.db.project_dir,
                use_taste=cfg.use_taste,
                taste_weight=cfg.taste_weight,
                model_path=cfg.taste_model_path,
            )
            if taste_model is not None and eff_taste_w > 0:
                log.info(f"Using learned taste model ({taste_src}, weight={eff_taste_w:.2f})")

            unscored_before = len(self.db.unscored_images())
            count = run_scoring(
                db=self.db,
                genre=cfg.genre,
                workers=cfg.score_workers,
                progress_callback=lambda c, t, n: self._progress("score", c, t, n),
                weights=effective_weights(cfg.genre, overrides),
            )
            # Scored frames keep the composite they were given, so when the
            # genre, weight overrides, or taste model change recalculate them
            # from the stored sub-scores (no image is reopened unless preview
            # features are extracted for taste scoring). Projects scored before
            # `scoring_genre` existed fall back to the genre of the last run.
            wanted = signature(overrides)
            wanted_taste = taste_signature(taste_model, eff_taste_w)
            old_taste = self.db.get_meta("taste_signature", "")
            scored_with = self.db.get_meta("scoring_genre", self._prev_genre)
            genre_changed = scored_with is not None and scored_with != cfg.genre
            weights_changed = wanted != self.db.get_meta("weights_signature", "")
            taste_changed = wanted_taste != old_taste

            if taste_model is not None and eff_taste_w > 0:
                if count > 0 or genre_changed or weights_changed or taste_changed:
                    changed = apply_taste_to_db(
                        self.db, taste_model, cfg.genre, overrides, eff_taste_w
                    )
                    self.db.set_meta("weights_signature", wanted)
                    self.db.set_meta("taste_signature", wanted_taste)
                    log.info(f"Applied taste model: {changed} score(s) updated")
            elif old_taste:
                changed = apply_taste_to_db(
                    self.db, None, cfg.genre, overrides, 0.0
                )
                self.db.set_meta("weights_signature", wanted)
                self.db.set_meta("taste_signature", "")
                log.info(f"Cleared taste model: {changed} composite(s) restored")
            elif genre_changed or weights_changed:
                changed = recompute_composites(self.db, cfg.genre, overrides)
                self.db.set_meta("weights_signature", wanted)
                why = (f"genre changed from {scored_with} to {cfg.genre}"
                       if genre_changed else "weights changed")
                log.info(f"Re-scored ({why}): {changed} composite(s) recalculated")
            self.db.set_meta("scoring_genre", cfg.genre)
            if count != unscored_before:
                raise RuntimeError(f"Scoring failed for {unscored_before - count} images. "
                                   "Check the source files and previews before retrying.")
            return count, max(0, self.db.image_count() - unscored_before)

        elif stage == "select":
            result  = run_selection(
                db=self.db,
                genre=cfg.genre,
                target_pct=cfg.target_pct,
                target_count=cfg.target_count,
                maybe_margin=cfg.maybe_margin,
                progress_callback=lambda c, t: self._progress("select", c, t),
            )
            return result.get("kept", 0), 0

        return 0, 0

    def get_stats(self) -> dict:
        """Return current project statistics."""
        with self.db.connect():
            img_count = self.db.image_count()
            sel_stats = self.db.selection_stats()
            groups    = self.db.get_groups()
            return {
                "total_images":    img_count,
                "total_groups":    len(groups),
                "kept":            sel_stats.get("kept", 0),
                "rejected":        sel_stats.get("rejected", 0),
                "maybe":           sel_stats.get("maybe", 0),
                "avg_confidence":  sel_stats.get("avg_conf", 0),
                "genre":           self.db.get_meta("genre", "general"),
                "directory":       self.db.get_meta("directory", ""),
                "kehpt_version":  self.db.get_meta("kehpt_version", "unknown"),
            }
