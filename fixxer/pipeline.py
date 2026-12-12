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
import os
from pathlib import Path
from dataclasses import dataclass, field
from typing import Dict, List, Optional, Callable

from . import __version__
from .db import ProjectDB
from .ingestion import ingest_directory
from .clustering import run_clustering, cluster_settings, offset_report
from .scoring import run_scoring
from .selection import run_selection

log = logging.getLogger("fixxer.pipeline")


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
        lines = [f"-- Fixxer {__version__} Pipeline Results ---------------------"]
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
    """Main Fixxer pipeline."""

    def __init__(self, config: PipelineConfig,
                 on_progress: Optional[Callable] = None):
        self.config      = config
        self.on_progress = on_progress
        self.db          = ProjectDB(config.directory)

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
            self.db.set_meta("fixxer_version", __version__)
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
                progress_callback=lambda c, t: self._progress("cluster", c, t),
            )
            self.db.set_meta("last_clustered_image_count", current_count)
            self.db.set_meta("cluster_settings", wanted)
            return count, 0

        elif stage == "score":
            unscored_before = len(self.db.unscored_images())
            count = run_scoring(
                db=self.db,
                genre=cfg.genre,
                workers=cfg.score_workers,
                progress_callback=lambda c, t, n: self._progress("score", c, t, n),
            )
            skipped = unscored_before - count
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
                "fixxer_version":  self.db.get_meta("fixxer_version", "unknown"),
            }
