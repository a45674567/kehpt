"""
cli.py — Fixxer command-line interface.

Commands:
  fixxer            — Launch interactive guided TUI (no args)
  fixxer cull       — Run full pipeline on a directory
  fixxer export     — Write XMP sidecars from existing project
  fixxer status     — Show project stats
  fixxer review     — Launch local web review UI
  fixxer setup       — Download ML models (MediaPipe FaceLandmarker)
"""

import click
import logging
import sys
import time
from pathlib import Path


def setup_logging(verbose: bool):
    level = logging.DEBUG if verbose else logging.INFO
    logging.basicConfig(
        format="%(asctime)s  %(name)-22s  %(levelname)-7s  %(message)s",
        datefmt="%H:%M:%S",
        level=level,
        stream=sys.stderr,
    )
    for noisy in ["PIL", "mediapipe", "absl", "tensorflow", "cv2"]:
        logging.getLogger(noisy).setLevel(logging.WARNING)


GENRE_CHOICES = [
    "general", "wedding", "portrait", "event",
    "sport", "landscape", "documentary",
]


@click.group(invoke_without_command=True)
@click.version_option("0.1.1", prog_name="fixxer")
@click.pass_context
def cli(ctx):
    """Fixxer — Open-source AI photo culling engine.

    \b
    Typical workflow:
      fixxer cull ~/Shoots/Wedding2024 --genre wedding --target 20
      fixxer review ~/Shoots/Wedding2024
      fixxer export ~/Shoots/Wedding2024

    \b
    Run with no arguments for the guided interactive mode.
    """
    if ctx.invoked_subcommand is None:
        from .ui.tui import run_tui
        run_tui()


# ── setup ──────────────────────────────────────────────────────────────────────

@cli.command()
@click.option("--force", is_flag=True, default=False,
              help="Re-download models even if already cached.")
def setup(force):
    """Download ML models required for accurate face/eye detection.

    \b
    Fixxer uses MediaPipe FaceLandmarker for face and blink detection.
    This is a ~2.9MB model downloaded once and cached at
    ~/.fixxer/models/. Without it, Fixxer automatically falls back to
    a lower-accuracy OpenCV detector — culling still works, but blink
    detection on angled or partially occluded faces is less reliable.

    \b
    Run this once after installing, while you have an internet connection.
    """
    from .models import is_downloaded, download_model, model_status, MODELS

    click.echo("\n  Fixxer model setup\n")

    for name, info in MODELS.items():
        if is_downloaded(name) and not force:
            click.echo(f"  [cached] {name} ({info['size_mb']:.1f} MB)")
            continue

        click.echo(f"  Downloading {name} ({info['size_mb']:.1f} MB)...")
        path = download_model(name, progress=True)
        if path:
            click.echo(f"  [done] {name} -> {path}")
        else:
            click.echo(f"  [failed] {name} — Fixxer will use the OpenCV fallback instead.")

    click.echo()


# ── cull ───────────────────────────────────────────────────────────────────────

@cli.command()
@click.argument(
    "directory",
    metavar="DIRECTORY",
    type=click.Path(exists=True, file_okay=False, dir_okay=True,
                    readable=True, resolve_path=True),
)
@click.option("--genre", "-g",
              type=click.Choice(GENRE_CHOICES), default="general", show_default=True,
              help="Shoot genre — adjusts quality scoring weights.")
@click.option("--target", "-t", type=float, default=None,
              metavar="PCT",
              help="Keep the top PCT%% of images. If omitted, uses the genre default.")
@click.option("--count", "-n", type=int, default=None,
              metavar="N",
              help="Keep exactly N images (overrides --target).")
@click.option("--recursive/--no-recursive", default=True, show_default=True)
@click.option("--workers", "-w", type=int, default=4, show_default=True,
              help="Parallel workers for ingestion.")
@click.option("--score-workers", type=int, default=None,
              help="Parallel workers for scoring. Defaults to CPU count.")
@click.option("--phash-threshold", type=int, default=12, show_default=True)
@click.option("--timestamp-window", type=float, default=3.0, show_default=True)
@click.option("--export/--no-export", "do_export", default=True, show_default=True)
@click.option("--dry-run", is_flag=True, default=False)
@click.option("--stages", type=str, default=None,
              metavar="STAGES",
              help="Run only specific stages, comma-separated. E.g. --stages score,select")
@click.option("--verbose", "-v", is_flag=True, default=False)
def cull(directory, genre, target, count, recursive, workers, score_workers,
         phash_threshold, timestamp_window, do_export, dry_run, stages, verbose):
    """Cull a directory of RAW or JPEG photos.

    \b
    DIRECTORY is the folder containing your shoot files. Examples:
      fixxer cull ~/Desktop/Wedding2024
      fixxer cull /Volumes/SanDisk/Shoot --genre portrait --target 30
    """
    setup_logging(verbose)

    from .pipeline import Pipeline, PipelineConfig
    from .db import ProjectDB
    from .export import export_selections, export_summary_csv
    from . import __version__

    directory = Path(directory)

    click.echo(f"\n{'-'*52}")
    click.echo(f"  Fixxer {__version__} — photo culling engine")
    click.echo(f"{'-'*52}")
    click.echo(f"  Directory : {directory}")
    click.echo(f"  Genre     : {genre}")
    if count:
        click.echo(f"  Target    : {count} images")
    elif target:
        click.echo(f"  Target    : top {target}%")
    else:
        click.echo(f"  Target    : genre default")
    if dry_run:
        click.echo(f"  DRY RUN — no files will be written")
    click.echo(f"{'-'*52}\n")

    run_stages = [s.strip() for s in stages.split(",")] if stages else None

    _current_stage = {"name": ""}

    def on_progress(stage, current, total, detail=""):
        if stage != _current_stage["name"]:
            if _current_stage["name"]:
                click.echo()
            _current_stage["name"] = stage
            click.echo(f"  -- {stage.upper()}")
        bar_w  = 28
        filled = int(bar_w * current / max(total, 1))
        bar    = "#" * filled + "-" * (bar_w - filled)
        pct    = int(current / max(total, 1) * 100)
        detail_str = f"  {detail[:28]}" if detail else ""
        click.echo(f"\r  [{bar}] {pct:3d}%  {current}/{total}{detail_str}",
                   nl=False)
        sys.stdout.flush()

    config = PipelineConfig(
        directory        = directory,
        genre            = genre,
        target_pct       = target,
        target_count     = count,
        recursive        = recursive,
        ingest_workers   = workers,
        score_workers    = score_workers,
        phash_threshold  = phash_threshold,
        timestamp_window = timestamp_window,
    )

    pipeline = Pipeline(config, on_progress=on_progress)
    result   = pipeline.run(stages=run_stages)
    click.echo("\n")
    click.echo(result.summary())

    if not result.success:
        click.echo("\n  Pipeline encountered errors — see log above.", err=True)
        sys.exit(1)

    if do_export and not dry_run:
        click.echo("\n  -- EXPORT")
        db = ProjectDB(directory)
        with db.connect():
            export_result = export_selections(
                db=db,
                dry_run=dry_run,
                progress_callback=lambda c, t: click.echo(
                    f"\r  Writing XMP: {c}/{t}", nl=False
                ),
            )
            click.echo(
                f"\n  XMP : {export_result['written']} written"
                + (f"  |  {export_result['failed']} failed" if export_result['failed'] else "")
                + (f"  |  {export_result['skipped']} skipped" if export_result['skipped'] else "")
            )
            csv_path = directory / "fixxer_selections.csv"
            if export_summary_csv(db, csv_path):
                click.echo(f"  CSV : {csv_path.name}")

    stats = pipeline.get_stats()
    keep_pct = (stats['kept'] / max(stats['total_images'], 1) * 100)
    click.echo(f"\n{'-'*52}")
    click.echo(f"  {stats['kept']} kept  ({keep_pct:.0f}%)  |  {stats['rejected']} rejected")
    click.echo(f"  {stats['total_groups']} groups from {stats['total_images']} images")
    if stats.get("avg_confidence"):
        click.echo(f"  Avg AI confidence: {stats['avg_confidence']:.0%}")
    click.echo(f"{'-'*52}\n")


# ── export ─────────────────────────────────────────────────────────────────────

@cli.command()
@click.argument(
    "directory",
    metavar="DIRECTORY",
    type=click.Path(exists=True, file_okay=False, dir_okay=True,
                    readable=True, resolve_path=True),
)
@click.option("--output-dir", type=click.Path(), default=None)
@click.option("--dry-run", is_flag=True, default=False)
@click.option("--csv/--no-csv", "write_csv", default=True, show_default=True)
@click.option("--verbose", "-v", is_flag=True, default=False)
def export(directory, output_dir, dry_run, write_csv, verbose):
    """Write XMP sidecar files from an existing project database."""
    setup_logging(verbose)
    from .db import ProjectDB
    from .export import export_selections, export_summary_csv

    directory = Path(directory)
    db        = ProjectDB(directory)

    with db.connect():
        if db.image_count() == 0:
            click.echo("No Fixxer project found. Run `fixxer cull` first.")
            sys.exit(1)

        out_dir = Path(output_dir) if output_dir else None
        result  = export_selections(db=db, output_dir=out_dir, dry_run=dry_run)
        click.echo(
            f"XMP: {result['written']} written"
            + (f"  |  {result['failed']} failed"   if result['failed']  else "")
            + (f"  |  {result['skipped']} skipped"  if result['skipped'] else "")
        )

        if write_csv and not dry_run:
            csv_path = (out_dir or directory) / "fixxer_selections.csv"
            if export_summary_csv(db, csv_path):
                click.echo(f"CSV: {csv_path}")


# ── status ─────────────────────────────────────────────────────────────────────

@cli.command()
@click.argument(
    "directory",
    metavar="DIRECTORY",
    type=click.Path(exists=True, file_okay=False, dir_okay=True,
                    readable=True, resolve_path=True),
)
def status(directory):
    """Show current project statistics for a culled shoot."""
    from .db import ProjectDB
    import datetime

    directory = Path(directory)
    db        = ProjectDB(directory)

    with db.connect():
        if db.image_count() == 0:
            click.echo("No Fixxer project found. Run `fixxer cull` first.")
            sys.exit(1)

        stats     = db.selection_stats()
        groups    = db.get_groups()
        genre     = db.get_meta("genre", "general")
        version   = db.get_meta("fixxer_version", "unknown")
        last_run  = db.get_meta("last_run")
        lr        = (datetime.datetime.fromtimestamp(last_run).strftime("%Y-%m-%d %H:%M")
                     if last_run else "never")
        total     = db.image_count()
        kept      = stats.get("kept") or 0
        rejected  = stats.get("rejected") or 0
        keep_pct  = kept / max(total, 1) * 100

        click.echo(f"\n  Project  : {directory}")
        click.echo(f"  Genre    : {genre}")
        click.echo(f"  Version  : Fixxer {version}")
        click.echo(f"  Last run : {lr}\n")
        click.echo(f"  Total images : {total}")
        click.echo(f"  Groups       : {len(groups)}")
        click.echo(f"  Kept         : {kept}  ({keep_pct:.0f}%)")
        click.echo(f"  Rejected     : {rejected}")
        if stats.get("avg_conf"):
            click.echo(f"  Avg confidence : {stats['avg_conf']:.0%}")
        click.echo()


# ── review ─────────────────────────────────────────────────────────────────────

@cli.command()
@click.argument(
    "directory",
    metavar="DIRECTORY",
    type=click.Path(exists=True, file_okay=False, dir_okay=True,
                    readable=True, resolve_path=True),
)
@click.option("--port", "-p", type=int, default=7842, show_default=True)
@click.option("--host", default="127.0.0.1", show_default=True)
@click.option("--no-browser", is_flag=True, default=False)
@click.option("--verbose", "-v", is_flag=True, default=False)
def review(directory, port, host, no_browser, verbose):
    """Launch the local web review UI for a culled shoot.

    \b
    Keyboard shortcuts:
      K           Keep selected image
      R           Reject selected image
      <- ->       Navigate between images in lightbox
      Escape      Close lightbox
    """
    setup_logging(verbose)
    from .ui.server import start_server
    import webbrowser
    import threading

    directory = Path(directory)
    url       = f"http://{host}:{port}"

    click.echo(f"\n  Fixxer Review UI")
    click.echo(f"  Project : {directory}")
    click.echo(f"  URL     : {url}")
    click.echo(f"  Press Ctrl+C to stop\n")

    if not no_browser:
        def _open():
            time.sleep(1.2)
            webbrowser.open(url)
        threading.Thread(target=_open, daemon=True).start()

    try:
        start_server(directory=directory, host=host, port=port)
    except KeyboardInterrupt:
        click.echo("\n  Server stopped.")


def main():
    if len(sys.argv) == 1:
        from .ui.tui import run_tui
        run_tui()
    else:
        cli()


if __name__ == "__main__":
    main()
