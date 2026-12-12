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

from . import __version__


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
@click.version_option(__version__, prog_name="fixxer")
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
    # Defaults from ~/.fixxer/config.json / FIXXER_* env vars. Explicit
    # command-line flags always win over these.
    from .config import cull_default_map
    ctx.default_map = {"cull": cull_default_map()}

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


def _report_export(result, indent="", label="XMP: "):
    """Print an export summary, including protected / backed-up sidecars."""
    backed = result.get("backed_up", 0)
    replaced = f" ({backed} replaced, originals backed up)" if backed else ""
    click.echo(
        f"{indent}{label}{result['written']} written{replaced}"
        + (f"  |  {result['failed']} failed"   if result["failed"]  else "")
        + (f"  |  {result['skipped']} skipped"  if result["skipped"] else "")
        + (f"  |  {result['protected']} left untouched"
           if result.get("protected") else "")
    )
    if result.get("protected"):
        click.echo(
            f"{indent}      {result['protected']} existing sidecar(s) not written "
            f"by Fixxer were left untouched. Use --overwrite-sidecars to "
            f"replace them (originals are backed up first)."
        )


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
@click.option("--maybe-margin", type=float, default=0.05, show_default=True,
              help="Borderline group-best frames within this composite distance "
                   "of the cut get a yellow Maybe label instead of a reject. "
                   "0 turns the Maybe tier off.")
@click.option("--time-offset", "time_offsets", multiple=True, metavar="CAMERA=SECONDS",
              help="Correct one camera's clock when grouping bursts, e.g. "
                   "--time-offset R5=+2.5 (repeatable). CAMERA matches the "
                   "camera name case-insensitively, whole or in part. Affects "
                   "grouping only: stored capture times are not changed.")
@click.option("--export/--no-export", "do_export", default=True, show_default=True)
@click.option("--overwrite-sidecars", is_flag=True, default=False,
              help="Replace existing .xmp sidecars that Fixxer did not write "
                   "(e.g. Lightroom's). Each is backed up to "
                   "<name>.xmp.fixxer-bak first. Off by default: such "
                   "sidecars are left untouched.")
@click.option("--dry-run", is_flag=True, default=False)
@click.option("--stages", type=str, default=None,
              metavar="STAGES",
              help="Run only specific stages, comma-separated. E.g. --stages score,select")
@click.option("--verbose", "-v", is_flag=True, default=False)
def cull(directory, genre, target, count, recursive, workers, score_workers,
         phash_threshold, timestamp_window, maybe_margin, time_offsets,
         do_export, overwrite_sidecars, dry_run, stages, verbose):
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
    from .clustering import parse_time_offsets

    directory = Path(directory)

    try:
        offsets = parse_time_offsets(time_offsets)
    except ValueError as e:
        raise click.BadParameter(str(e), param_hint="--time-offset")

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
    for cam, secs in offsets.items():
        click.echo(f"  Clock     : {cam} {secs:+g}s (grouping only)")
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
        maybe_margin     = maybe_margin,
        time_offsets     = offsets,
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
                overwrite_sidecars=overwrite_sidecars,
                progress_callback=lambda c, t: click.echo(
                    f"\r  Writing XMP: {c}/{t}", nl=False
                ),
            )
            click.echo("")
            _report_export(export_result, indent="  ", label="XMP : ")
            csv_path = directory / "fixxer_selections.csv"
            if export_summary_csv(db, csv_path):
                click.echo(f"  CSV : {csv_path.name}")

    stats = pipeline.get_stats()
    keep_pct = (stats['kept'] / max(stats['total_images'], 1) * 100)
    click.echo(f"\n{'-'*52}")
    maybe_n = stats.get("maybe") or 0
    click.echo(
        f"  {stats['kept']} kept  ({keep_pct:.0f}%)"
        + (f"  |  {maybe_n} maybe" if maybe_n else "")
        + f"  |  {stats['rejected'] - maybe_n} rejected"
    )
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
@click.option("--overwrite-sidecars", is_flag=True, default=False,
              help="Replace existing .xmp sidecars that Fixxer did not write "
                   "(e.g. Lightroom's). Each is backed up to "
                   "<name>.xmp.fixxer-bak first. Off by default: such "
                   "sidecars are left untouched.")
@click.option("--dry-run", is_flag=True, default=False)
@click.option("--csv/--no-csv", "write_csv", default=True, show_default=True)
@click.option("--verbose", "-v", is_flag=True, default=False)
def export(directory, output_dir, overwrite_sidecars, dry_run, write_csv, verbose):
    """Write XMP sidecar files from an existing project database.

    \b
    Existing sidecars that Fixxer did not write (such as Lightroom's, which
    hold your develop settings) are left untouched. Use --overwrite-sidecars
    to replace them; each one is backed up first.
    """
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
        result  = export_selections(db=db, output_dir=out_dir, dry_run=dry_run,
                                    overwrite_sidecars=overwrite_sidecars)
        _report_export(result)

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
        maybe     = stats.get("maybe") or 0
        rejected  = (stats.get("rejected") or 0) - maybe
        keep_pct  = kept / max(total, 1) * 100

        click.echo(f"\n  Project  : {directory}")
        click.echo(f"  Genre    : {genre}")
        click.echo(f"  Version  : Fixxer {version}")
        click.echo(f"  Last run : {lr}\n")
        click.echo(f"  Total images : {total}")
        click.echo(f"  Groups       : {len(groups)}")
        click.echo(f"  Kept         : {kept}  ({keep_pct:.0f}%)")
        if maybe:
            click.echo(f"  Maybe        : {maybe}  (borderline - see yellow label)")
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


# ── eval ───────────────────────────────────────────────────────────────────────

@cli.command("eval")
@click.argument(
    "directory",
    metavar="DIRECTORY",
    type=click.Path(exists=True, file_okay=False, dir_okay=True,
                    readable=True, resolve_path=True),
)
@click.argument(
    "truth",
    metavar="TRUTH",
    type=click.Path(exists=True, readable=True, resolve_path=True),
)
@click.option("--json", "as_json", is_flag=True, default=False,
              help="Print the full result as JSON.")
def eval_cmd(directory, truth, as_json):
    """Score Fixxer's picks against the frames you actually kept.

    \b
    TRUTH is one of:
      a folder of your exported picks (matched by filename, so a delivered
      IMG_0042.jpg matches the original IMG_0042.CR3),
      a CSV with a `filename` column (and optional keep/selected column),
      or a text file with one filename per line.

    \b
    Example:
      fixxer cull ~/Shoots/Wedding --genre wedding
      fixxer eval ~/Shoots/Wedding ~/Shoots/Wedding_Delivered
    """
    import json as _json
    from .db import ProjectDB
    from .evaluate import load_truth, evaluate

    db = ProjectDB(Path(directory))
    with db.connect():
        if db.image_count() == 0:
            click.echo("No Fixxer project found. Run `fixxer cull` first.")
            sys.exit(1)
        try:
            truth_set = load_truth(truth)
            result = evaluate(db, truth_set)
        except (ValueError, FileNotFoundError) as e:
            click.echo(f"Error: {e}", err=True)
            sys.exit(1)

    if as_json:
        click.echo(_json.dumps(result, indent=2))
        return

    click.echo(f"\n  Fixxer kept        : {result['fixxer_kept']} of {result['project_images']}")
    click.echo(f"  Your picks         : {result['truth_matched']} found in project"
               + (f"  ({result['truth_unmatched']} not found)" if result['truth_unmatched'] else ""))
    click.echo(f"  Precision          : {result['precision']:.0%}   (of Fixxer's keeps, how many you also kept)")
    click.echo(f"  Recall             : {result['recall']:.0%}   (of your keeps, how many Fixxer kept)")
    click.echo(f"  Burst-aware recall : {result['group_recall']:.0%}   (counts a miss as covered if Fixxer kept another frame of the same burst)")
    click.echo(f"  F1                 : {result['f1']:.2f}")

    if result["unmatched_examples"]:
        click.echo("\n  Not found in project (check filenames):")
        for name in result["unmatched_examples"][:5]:
            click.echo(f"    {name}")
    if result["missed"]:
        click.echo("\n  Frames you kept that Fixxer rejected (highest score first):")
        for m in result["missed"][:5]:
            click.echo(f"    {m['filename']:<24} score {(m['composite'] or 0):.2f}  {m['reason']}")
    if result["extra"]:
        click.echo("\n  Frames Fixxer kept that you did not (highest score first):")
        for m in result["extra"][:5]:
            click.echo(f"    {m['filename']:<24} score {(m['composite'] or 0):.2f}  {m['reason']}")
    click.echo()


# ── copy-picks ─────────────────────────────────────────────────────────────────

@cli.command("copy-picks")
@click.argument(
    "directory",
    metavar="DIRECTORY",
    type=click.Path(exists=True, file_okay=False, dir_okay=True,
                    readable=True, resolve_path=True),
)
@click.argument("destination", metavar="DESTINATION", type=click.Path(resolve_path=True))
@click.option("--tiers/--no-tiers", default=False, show_default=True,
              help="Sort copies into Tier_A / Tier_B / Tier_C folders by star rating.")
@click.option("--by-scene", is_flag=True, default=False,
              help="Sort copies into Scene_001, Scene_002 ... folders. A new "
                   "scene starts after a long gap between frames.")
@click.option("--scene-gap", type=float, default=300.0, show_default=True,
              metavar="SECONDS",
              help="Gap between frames that starts a new scene.")
@click.option("--rename", "rename_template", default=None, metavar="TEMPLATE",
              help="Rename the COPIES using a template, e.g. "
                   "'{date}_{seq}_{name}'. Tokens: {name} {seq} {scene} {date} "
                   "{time} {camera} {star} {tier}. Originals keep their names.")
@click.option("--maybes", "include_maybes", is_flag=True, default=False,
              help="Also copy borderline Maybe frames, into a separate Maybe/ folder.")
@click.option("--xmp/--no-xmp", "include_xmp", default=True, show_default=True,
              help="Also copy each keeper's XMP sidecar (it follows any rename).")
@click.option("--dry-run", is_flag=True, default=False,
              help="Show what would be copied without copying anything.")
@click.option("--verbose", "-v", is_flag=True, default=False)
def copy_picks(directory, destination, tiers, by_scene, scene_gap,
               rename_template, include_maybes, include_xmp, dry_run, verbose):
    """Copy kept frames to another folder, verifying every file by SHA-256.

    \b
    Originals are never moved or changed. Each copy is hashed and compared
    with its source before it is put in place; a mismatch stops the run.
    A fixxer_delivery.json manifest records every file and its hash.

    \b
    Examples:
      fixxer copy-picks ~/Shoots/Wedding /Volumes/Drive/Wedding_Picks --tiers
      fixxer copy-picks ~/Shoots/Wedding ~/Picks --by-scene --maybes \\
          --rename "{date}_{seq}_{name}"
    """
    setup_logging(verbose)
    from .db import ProjectDB
    from .delivery import deliver_picks, validate_template, IntegrityError

    if rename_template is not None:
        try:
            validate_template(rename_template)
        except ValueError as e:
            raise click.UsageError(f"--rename: {e}")
    if scene_gap <= 0:
        raise click.UsageError("--scene-gap must be greater than 0")

    db = ProjectDB(Path(directory))
    with db.connect():
        if db.image_count() == 0:
            click.echo("No Fixxer project found. Run `fixxer cull` first.")
            sys.exit(1)
        try:
            result = deliver_picks(
                db, destination, tiers=tiers, include_xmp=include_xmp,
                dry_run=dry_run, by_scene=by_scene, scene_gap=scene_gap,
                rename=rename_template, include_maybes=include_maybes,
                progress_callback=lambda c, t: click.echo(
                    f"\r  Copying {c}/{t}", nl=False),
            )
        except IntegrityError as e:
            click.echo(f"\n  STOPPED: {e}", err=True)
            click.echo("  A partial manifest was written to the destination.", err=True)
            sys.exit(2)

    if dry_run:
        click.echo(f"\n  DRY RUN — {result['planned']} files would be copied to {destination}")
        if result.get("maybes"):
            click.echo(f"  Includes {result['maybes']} Maybe frame(s)")
        for e in result["entries"][:10]:
            click.echo(f"    {Path(e['source']).name}  ->  {e['dest']}")
        if len(result["entries"]) > 10:
            click.echo(f"    ... and {len(result['entries']) - 10} more")
        if result["missing"]:
            click.echo(f"  {result['missing']} source files are missing")
        click.echo()
        return

    click.echo(
        f"\n  {result['copied']} copied  |  {result['already_present']} already there"
        + (f"  |  {result['missing']} missing" if result["missing"] else "")
        + f"  ({result['bytes'] / 1e6:.1f} MB)"
    )
    click.echo(f"  Manifest: {Path(destination) / 'fixxer_delivery.json'}\n")


# ── import ─────────────────────────────────────────────────────────────────────

@cli.command("import")
@click.argument("source", metavar="SOURCE", required=False,
                type=click.Path(exists=True, file_okay=False, dir_okay=True,
                                readable=True, resolve_path=True))
@click.argument("destination", metavar="DESTINATION", required=False,
                type=click.Path(resolve_path=True))
@click.option("--folder-format", default="%Y-%m-%d", show_default=True,
              metavar="FORMAT",
              help="Date folder name, strftime style. Use / for levels, "
                   "e.g. '%Y/%Y-%m-%d'.")
@click.option("--xmp/--no-xmp", "include_xmp", default=True, show_default=True,
              help="Also copy each photo's XMP sidecar.")
@click.option("--backup", "backup_dir", type=click.Path(resolve_path=True),
              default=None, metavar="DIR",
              help="Also write a verified copy that keeps the source's own "
                   "folder structure (e.g. DCIM/100CANON/...).")
@click.option("--dry-run", is_flag=True, default=False,
              help="Show the plan and write nothing.")
@click.option("--yes", "-y", is_flag=True, default=False,
              help="Don't ask for confirmation before copying.")
@click.option("--list-cards", is_flag=True, default=False,
              help="List mounted camera cards (volumes with a DCIM folder) and exit.")
@click.option("--verbose", "-v", is_flag=True, default=False)
def import_cmd(source, destination, folder_format, include_xmp, backup_dir,
               dry_run, yes, list_cards, verbose):
    """Copy photos from a card or folder into dated folders, verified.

    \b
    Every file is copied to a temporary name, hashed with SHA-256 and compared
    with the source before it is put in place. Files already in the library
    (same content, wherever filed) are skipped. XMP sidecars travel with
    their photos. An audit folder (scan manifest, copy log, summary) is
    written to DESTINATION/fixxer_import_logs/ for every run.

    \b
    Fixxer never deletes, moves or changes anything on the source. There is
    no option for it: check the audit log, then clear the card yourself.

    \b
    Examples:
      fixxer import --list-cards
      fixxer import /Volumes/EOS_DIGITAL ~/Photos/Library --dry-run
      fixxer import /Volumes/EOS_DIGITAL ~/Photos/Library --backup /Volumes/Backup/Cards
    """
    setup_logging(verbose)
    from .importer import (
        ImportUsageError, LibraryIndex, execute_import, find_cards,
        plan_import, summarize_plan,
    )
    from .delivery import IntegrityError

    if list_cards:
        cards = find_cards()
        if not cards:
            click.echo("No camera cards found (no mounted volume has a DCIM folder).")
            return
        click.echo("\n  Camera cards:")
        for c in cards:
            click.echo(f"    {c}")
        click.echo()
        return

    if not source or not destination:
        raise click.UsageError(
            "SOURCE and DESTINATION are required. "
            "Use --list-cards to find a mounted card.")

    dest = Path(destination)
    lib = LibraryIndex(dest).refresh() if dest.exists() else LibraryIndex(dest)

    click.echo(f"\n  Scanning {source} ...")
    try:
        plan = plan_import(
            source, dest, folder_format=folder_format, include_xmp=include_xmp,
            library=lib,
            progress_callback=lambda c, t: click.echo(
                f"\r  Hashing {c}/{t}", nl=False))
    except (ImportUsageError, ValueError) as e:
        raise click.UsageError(str(e))
    click.echo()

    info = summarize_plan(plan)
    if info["images"] == 0:
        click.echo("  No supported photos found on the source.")
        sys.exit(1)

    click.echo(
        f"\n  {info['images']} photos found  |  {info['new']} new  |  "
        f"{info['duplicates'] + info['duplicates_in_source']} already imported / duplicate"
        f"  |  {info['sidecars']} sidecars"
        f"  ({info['bytes'] / 1e6:.1f} MB to copy)")
    if info["dates"]:
        shown = ", ".join(info["dates"][:6]) + (" ..." if len(info["dates"]) > 6 else "")
        click.echo(f"  Date folders: {shown}")

    click.echo(f"\n  {'Source':<34} {'Size':>9}  {'Status':<20} Destination")
    rows = [i for i in plan if i["kind"] == "image"]
    for i in rows[:12]:
        where = (str(i["dest"].relative_to(dest)) if i["dest"]
                 else "-")
        click.echo(f"  {i['rel'][-34:]:<34} {i['size'] / 1e6:>7.1f}MB  "
                   f"{i['status']:<20} {where}")
    if len(rows) > 12:
        click.echo(f"  ... and {len(rows) - 12} more")

    if dry_run:
        click.echo("\n  DRY RUN - nothing was written.\n")
        return
    if info["new"] == 0:
        click.echo("\n  Nothing new to import.\n")
        return
    if not yes and not click.confirm(
            f"\n  Copy {info['new']} photos to {dest}?", default=False):
        click.echo("  Cancelled - nothing was written.\n")
        return

    try:
        result = execute_import(
            plan, source, dest, backup=backup_dir, folder_format=folder_format,
            library=lib,
            progress_callback=lambda c, t: click.echo(
                f"\r  Copying {c}/{t}", nl=False))
    except ImportUsageError as e:
        raise click.UsageError(str(e))
    except IntegrityError as e:
        click.echo(f"\n  STOPPED: {e}", err=True)
        click.echo("  The audit log in the destination records what was copied "
                   "before the stop. Nothing was deleted from the source.", err=True)
        sys.exit(2)

    click.echo(
        f"\n\n  {result['copied']} photos copied"
        + (f"  |  {result['sidecars_copied']} sidecars" if result["sidecars_copied"] else "")
        + f"  |  {result['skipped_duplicates']} skipped (already imported)"
        + (f"  |  {result['already_present']} already there" if result["already_present"] else "")
        + (f"  |  {result['backed_up']} backed up" if backup_dir else "")
        + f"  ({result['bytes'] / 1e6:.1f} MB, all verified)")
    click.echo(f"  Audit log: {result['log_dir']}")
    click.echo("  Nothing was deleted from the source.\n")


# ── stats ──────────────────────────────────────────────────────────────────────

@cli.command()
@click.argument(
    "directory",
    metavar="DIRECTORY",
    type=click.Path(exists=True, file_okay=False, dir_okay=True,
                    readable=True, resolve_path=True),
)
@click.option("--json", "as_json", is_flag=True, default=False)
def stats(directory, as_json):
    """Summarise cameras, lenses, focal lengths and ISO, with keep rates."""
    import json as _json
    from .db import ProjectDB
    from .stats import exif_stats

    db = ProjectDB(Path(directory))
    with db.connect():
        if db.image_count() == 0:
            click.echo("No Fixxer project found. Run `fixxer cull` first.")
            sys.exit(1)
        result = exif_stats(db)

    if as_json:
        click.echo(_json.dumps(result, indent=2))
        return

    click.echo(f"\n  {result['total']} images, {result['kept']} kept")
    for title, key in (("Cameras", "cameras"), ("Lenses", "lenses"),
                       ("Focal length", "focal_lengths"), ("ISO", "iso")):
        section = result[key]
        if not section:
            continue
        click.echo(f"\n  {title}")
        for name, s in section.items():
            click.echo(f"    {name[:34]:<34} {s['count']:>5} frames   {s['keep_rate']:>4.0%} kept")
    if result["no_exif"]:
        click.echo(f"\n  {result['no_exif']} images had no readable EXIF")
    click.echo()


# ── config ─────────────────────────────────────────────────────────────────────

@cli.command("config")
def config_cmd():
    """Show the config file path and the defaults currently in effect."""
    from .config import config_path, load_config

    path = config_path()
    cfg = load_config()
    click.echo(f"\n  Config file : {path}" + ("" if path.exists() else "  (not created)"))
    if cfg:
        click.echo("  Active defaults for `fixxer cull` (file + FIXXER_* env vars):")
        for key, value in cfg.items():
            click.echo(f"    {key:<18} {value}")
    else:
        click.echo("  No defaults set. Create the file as JSON, e.g.:")
        click.echo('    {"genre": "wedding", "target": 20, "workers": 8}')
    click.echo("  Command-line flags always override these.\n")


def main():
    if len(sys.argv) == 1:
        from .ui.tui import run_tui
        run_tui()
    else:
        cli()


if __name__ == "__main__":
    main()
