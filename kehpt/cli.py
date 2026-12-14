"""
cli.py — Kehpt command-line interface.

Commands:
  kehpt            — Launch interactive guided TUI (no args)
  kehpt cull       — Run full pipeline on a directory
  kehpt export     — Write XMP sidecars from existing project
  kehpt status     — Show project stats
  kehpt review     — Launch local web review UI
  kehpt insights   — Compare your review calls with the AI's
  kehpt taste      — Train and apply a learned taste model from review calls
  kehpt setup       — Download ML models (MediaPipe FaceLandmarker)
"""

import click
import logging
import sys
import time
from pathlib import Path

from . import __version__
from .catalog_cli import library
from .develop import develop, gallery, learn_style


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
@click.version_option(__version__, prog_name="kehpt")
@click.pass_context
def cli(ctx):
    """Kehpt — Open-source AI photo culling engine.

    \b
    Typical workflow:
      kehpt cull ~/Shoots/Wedding2024 --genre wedding --target 20
      kehpt review ~/Shoots/Wedding2024
      kehpt export ~/Shoots/Wedding2024

    \b
    Run with no arguments for the guided interactive mode.
    """
    # Defaults from ~/.kehpt/config.json / KEHPT_* env vars. Explicit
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
@click.option("--search", is_flag=True, help="Install local photo search models (156 MB).")
@click.option("--speech", is_flag=True, help="Install multilingual speech recognition (78 MB).")
def setup(force, search, speech):
    """Download verified models for face detection, photo search or speech.

    \b
    Kehpt uses MediaPipe FaceLandmarker for face and blink detection.
    This is a ~3.8MB model downloaded once and cached at
    ~/.kehpt/models/. Without it, Kehpt automatically falls back to
    a lower-accuracy OpenCV detector — culling still works, but blink
    detection on angled or partially occluded faces is less reliable.

    \b
    Run this once after installing, while you have an internet connection.
    """
    from .models import is_downloaded, download_model, MODELS, SEARCH_MODELS, SPEECH_MODELS

    click.echo("\n  Kehpt model setup\n")

    failed = False
    requested = (SEARCH_MODELS if search else ()) + (SPEECH_MODELS if speech else ())
    for name in requested or ("face_landmarker",):
        info = MODELS[name]
        if is_downloaded(name) and not force:
            click.echo(f"  [cached] {name} ({info['size_mb']:.1f} MB)")
            continue

        click.echo(f"  Downloading {name} ({info['size_mb']:.1f} MB)...")
        path = download_model(name, progress=True)
        if path:
            click.echo(f"  [done] {name} -> {path}")
        else:
            failed = True
            click.echo(f"  [failed] {name}")

    if failed:
        raise click.ClickException("Model setup did not complete.")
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
    if result["failed"]:
        raise click.ClickException("XMP export incomplete. Check the log for failed files.")
    if result.get("protected"):
        click.echo(
            f"{indent}      {result['protected']} existing sidecar(s) not written "
            f"by Kehpt were left untouched. Use --overwrite-sidecars to "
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
@click.option("--workers", "-w", type=click.IntRange(1, 64), default=4, show_default=True,
              help="Parallel workers for ingestion.")
@click.option("--score-workers", type=click.IntRange(1, 64), default=None,
              help="Parallel workers for scoring. Defaults to CPU count capped at 8.")
@click.option("--moment-model", type=click.Path(exists=True, dir_okay=False, path_type=Path),
              help="Local visual ONNX model for same-moment grouping (requires phase2).")
@click.option("--similarity", type=click.FloatRange(0, 1), default=0.96, show_default=True,
              help="Minimum cosine similarity for --moment-model.")
@click.option("--phash-threshold", type=click.IntRange(0, 64), default=12, show_default=True)
@click.option("--timestamp-window", type=click.FloatRange(min=0), default=3.0, show_default=True)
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
              help="Replace existing .xmp sidecars that Kehpt did not write "
                   "(e.g. Lightroom's). Each is backed up to "
                   "<name>.xmp.kehpt-bak first. Off by default: such "
                   "sidecars are left untouched.")
@click.option("--dry-run", is_flag=True, default=False)
@click.option("--taste/--no-taste", "use_taste", default=None,
              help="Blend your learned taste model into scoring (auto-enabled "
                   "when .kehpt_taste.json exists; --no-taste disables it).")
@click.option("--taste-weight", type=click.FloatRange(0.0, 1.0), default=None,
              metavar="W",
              help="How strongly the learned taste model steers scores (0-1, "
                   "default 0.30 when active).")
@click.option("--stages", type=str, default=None,
              metavar="STAGES",
              help="Run only specific stages, comma-separated. E.g. --stages score,select")
@click.option("--verbose", "-v", is_flag=True, default=False)
def cull(directory, genre, target, count, recursive, workers, score_workers,
         phash_threshold, timestamp_window, maybe_margin, time_offsets,
         do_export, overwrite_sidecars, dry_run, use_taste, taste_weight,
         stages, verbose, moment_model, similarity):
    """Cull a directory of RAW, JPEG or TIFF photos.

    \b
    DIRECTORY is the folder containing your shoot files. Examples:
      kehpt cull ~/Desktop/Wedding2024
      kehpt cull /Volumes/SanDisk/Shoot --genre portrait --target 30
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
    if use_taste is False and taste_weight is not None and taste_weight > 0:
        raise click.UsageError("--no-taste and --taste-weight > 0 can't be used together.")

    click.echo(f"\n{'-'*52}")
    click.echo(f"  Kehpt {__version__} — photo culling engine")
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
    from .taste import PROJECT_TASTE_FILE, DEFAULT_TASTE_WEIGHT
    has_proj_taste = (directory / PROJECT_TASTE_FILE).exists()
    if use_taste is False or taste_weight == 0:
        if has_proj_taste:
            click.echo("  Taste     : disabled for this run (--no-taste)")
    elif has_proj_taste or use_taste or (taste_weight is not None and taste_weight > 0):
        src = PROJECT_TASTE_FILE if has_proj_taste else "global model"
        w_show = taste_weight if taste_weight is not None else DEFAULT_TASTE_WEIGHT
        click.echo(f"  Taste     : {src} (weight {w_show:.2f})")
    if dry_run:
        click.echo(f"  DRY RUN — no files will be written")
    click.echo(f"{'-'*52}\n")

    run_stages = [s.strip() for s in stages.split(",")] if stages else None

    if run_stages and set(run_stages) - {"ingest", "cluster", "score", "select"}:
        raise click.BadParameter("Expected ingest,cluster,score,select", param_hint="--stages")
    if dry_run:
        from .ingestion import scan_directory
        files = scan_directory(directory, recursive=recursive)
        click.echo(f"  {len(files)} supported images found. No processing or export performed.")
        return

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
        moment_model = moment_model, similarity = similarity,
        timestamp_window = timestamp_window,
        maybe_margin     = maybe_margin,
        time_offsets     = offsets,
        use_taste        = use_taste,
        taste_weight     = taste_weight,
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
            csv_path = directory / "kehpt_selections.csv"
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
              help="Replace existing .xmp sidecars that Kehpt did not write "
                   "(e.g. Lightroom's). Each is backed up to "
                   "<name>.xmp.kehpt-bak first. Off by default: such "
                   "sidecars are left untouched.")
@click.option("--dry-run", is_flag=True, default=False)
@click.option("--csv/--no-csv", "write_csv", default=True, show_default=True)
@click.option("--verbose", "-v", is_flag=True, default=False)
def export(directory, output_dir, overwrite_sidecars, dry_run, write_csv, verbose):
    """Write XMP sidecar files from an existing project database.

    \b
    Existing sidecars that Kehpt did not write (such as Lightroom's, which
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
            click.echo("No Kehpt project found. Run `kehpt cull` first.")
            sys.exit(1)

        out_dir = Path(output_dir) if output_dir else None
        result  = export_selections(db=db, output_dir=out_dir, dry_run=dry_run,
                                    overwrite_sidecars=overwrite_sidecars)
        _report_export(result)

        if write_csv and not dry_run:
            csv_path = (out_dir or directory) / "kehpt_selections.csv"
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
            click.echo("No Kehpt project found. Run `kehpt cull` first.")
            sys.exit(1)

        stats     = db.selection_stats()
        groups    = db.get_groups()
        genre     = db.get_meta("genre", "general")
        version   = db.get_meta("kehpt_version", "unknown")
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
        from .weights import OVERRIDE_FILE
        if (directory / OVERRIDE_FILE).exists():
            click.echo(f"  Weights  : custom ({OVERRIDE_FILE}; "
                       f"`kehpt insights --reset` removes it)")
        from .taste import PROJECT_TASTE_FILE
        taste_sig = db.get_meta("taste_signature", "")
        if (directory / PROJECT_TASTE_FILE).exists() or taste_sig:
            src = (PROJECT_TASTE_FILE if (directory / PROJECT_TASTE_FILE).exists()
                   else "global model")
            click.echo(f"  Taste    : active ({src}; "
                       f"`kehpt taste reset` removes project copy)")
        click.echo(f"  Version  : Kehpt {version}")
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
@click.option("--port", "-p", type=click.IntRange(1, 65535), default=7842, show_default=True)
@click.option("--host", type=click.Choice(["127.0.0.1", "localhost"]), default="127.0.0.1", show_default=True)
@click.option("--editor", type=click.Path(exists=True, resolve_path=True, path_type=Path),
              help="Trusted application executable or macOS .app for Open in editor.")
@click.option("--no-browser", is_flag=True, default=False)
@click.option("--verbose", "-v", is_flag=True, default=False)
def review(directory, port, host, no_browser, verbose, editor):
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
    if not (directory / ".kehpt.db").is_file():
        raise click.ClickException("No project found. Run kehpt cull first.")
    url       = f"http://{host}:{port}"

    click.echo(f"\n  Kehpt Review UI")
    click.echo(f"  Project : {directory}")
    click.echo(f"  URL     : {url}")
    click.echo(f"  Press Ctrl+C to stop\n")

    if not no_browser:
        def _open():
            time.sleep(1.2)
            webbrowser.open(url)
        threading.Thread(target=_open, daemon=True).start()

    try:
        start_server(directory=directory, host=host, port=port, editor=editor)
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
@click.option("--min-stars", type=click.IntRange(0, 5), default=0,
              show_default=True, metavar="N",
              help="Count only picks rated at least N stars (0 counts every "
                   "keeper; unrated frames count as 0).")
@click.option("--json", "as_json", is_flag=True, default=False,
              help="Print the full result as JSON.")
def eval_cmd(directory, truth, min_stars, as_json):
    """Score Kehpt's picks against the frames you actually kept.

    \b
    TRUTH is one of:
      a folder of your exported picks (matched by filename, so a delivered
      IMG_0042.jpg matches the original IMG_0042.CR3),
      a CSV with a `filename` column (and optional keep/selected column),
      or a text file with one filename per line.

    \b
    Example:
      kehpt cull ~/Shoots/Wedding --genre wedding
      kehpt eval ~/Shoots/Wedding ~/Shoots/Wedding_Delivered
      kehpt eval ~/Shoots/Wedding ~/Shoots/Wedding_Delivered --min-stars 4
    """
    import json as _json
    from .db import ProjectDB
    from .evaluate import load_truth, evaluate

    db = ProjectDB(Path(directory))
    with db.connect():
        if db.image_count() == 0:
            click.echo("No Kehpt project found. Run `kehpt cull` first.")
            sys.exit(1)
        try:
            truth_set = load_truth(truth)
            result = evaluate(db, truth_set, min_stars=min_stars)
        except (ValueError, FileNotFoundError) as e:
            click.echo(f"Error: {e}", err=True)
            sys.exit(1)

    if as_json:
        click.echo(_json.dumps(result, indent=2))
        return

    star_note = (f" rated >= {min_stars} stars"
                 if min_stars else "")
    click.echo(f"\n  Kehpt kept        : {result['kehpt_kept']} of {result['project_images']}{star_note}")
    click.echo(f"  Your picks         : {result['truth_matched']} found in project"
               + (f"  ({result['truth_unmatched']} not found)" if result['truth_unmatched'] else ""))
    click.echo(f"  Precision          : {result['precision']:.0%}   (of Kehpt's keeps, how many you also kept)")
    click.echo(f"  Recall             : {result['recall']:.0%}   (of your keeps, how many Kehpt kept)")
    click.echo(f"  Burst-aware recall : {result['group_recall']:.0%}   (counts a miss as covered if Kehpt kept another frame of the same burst)")
    click.echo(f"  F1                 : {result['f1']:.2f}")

    if result["unmatched_examples"]:
        click.echo("\n  Not found in project (check filenames):")
        for name in result["unmatched_examples"][:5]:
            click.echo(f"    {name}")
    if result["missed"]:
        click.echo("\n  Frames you kept that Kehpt rejected (highest score first):")
        for m in result["missed"][:5]:
            click.echo(f"    {m['filename']:<24} score {(m['composite'] or 0):.2f}  {m['reason']}")
    if result["extra"]:
        click.echo("\n  Frames Kehpt kept that you did not (highest score first):")
        for m in result["extra"][:5]:
            click.echo(f"    {m['filename']:<24} score {(m['composite'] or 0):.2f}  {m['reason']}")
    click.echo()


# ── insights ───────────────────────────────────────────────────────────────────

@cli.command()
@click.argument(
    "directory",
    metavar="DIRECTORY",
    type=click.Path(exists=True, file_okay=False, dir_okay=True,
                    readable=True, resolve_path=True),
)
@click.option("--json", "as_json", is_flag=True, default=False,
              help="Print the analysis as JSON.")
@click.option("--apply", "apply_", is_flag=True, default=False,
              help="Apply the suggested weight changes to this project "
                   "(writes .kehpt_weights.json; run `kehpt cull` afterwards).")
@click.option("--reset", is_flag=True, default=False,
              help="Remove this project's weight overrides and go back to "
                   "the genre's defaults.")
def insights(directory, as_json, apply_, reset):
    """Show where your review calls differ from Kehpt's, and why.

    \b
    Reads the keep/reject calls you made in `kehpt review` and compares the
    frames you rescued (AI rejected, you kept) and overruled (AI kept, you
    rejected) with the frames the AI kept untouched. Without --apply it only
    reads: nothing is changed.

    \b
    --apply moves each suggested weight one step (0.05) and saves the result
    to .kehpt_weights.json in the shoot folder. Your keep/reject calls and
    ratings are never touched. Run `kehpt cull` afterwards to re-score; your
    own calls are kept. --reset deletes the file.

    \b
    Examples:
      kehpt insights ~/Desktop/MyShoot
      kehpt insights ~/Desktop/MyShoot --apply
      kehpt insights ~/Desktop/MyShoot --reset
    """
    import json as _json
    from .db import ProjectDB
    from .insights import (analyse, suggest, adjustments, calls_since,
                           MIN_DISAGREEMENTS)
    from . import weights as W

    if apply_ and reset:
        raise click.UsageError("--apply and --reset can't be used together")

    db = ProjectDB(Path(directory))
    with db.connect():
        if db.image_count() == 0:
            click.echo("No Kehpt project found. Run `kehpt cull` first.")
            sys.exit(1)
        genre = db.get_meta("genre", "general")

        if reset:
            if W.clear_overrides(directory):
                click.echo("\n  Weight overrides removed. Run `kehpt cull "
                           f"{directory}` to re-score with the {genre} defaults.\n")
            else:
                click.echo("\n  This project has no weight overrides.\n")
            return

        try:
            overrides, applied_at = W.load_overrides(directory, genre)
        except W.WeightsError as e:
            click.echo(f"  {e}", err=True)
            sys.exit(1)
        current = W.effective_weights(genre, overrides)
        result = analyse(db)
        notes = suggest(result, genre, current)
        changes = adjustments(result, genre, current)
        new_calls = calls_since(db, applied_at)

        if apply_:
            if not changes:
                click.echo("\n  Nothing to apply: no clear suggestion yet.\n")
                return
            if applied_at is not None and new_calls < MIN_DISAGREEMENTS:
                click.echo(
                    f"\n  Not applying again yet: only {new_calls} review "
                    f"call(s) since the last change (need "
                    f"{MIN_DISAGREEMENTS}). Review more frames first so the "
                    f"new weights get a fair test.\n", err=True)
                sys.exit(1)
            proposed = dict(current)
            for c in changes:
                proposed[c["weight"]] = c["proposed"]
            try:
                W.save_overrides(directory, proposed, genre)
            except W.WeightsError as e:
                click.echo(f"\n  Can't apply: {e}\n", err=True)
                sys.exit(1)
            click.echo("\n  Weights updated (.kehpt_weights.json):")
            for c in changes:
                click.echo(f"    {c['weight']:<14} {c['current']:.2f} -> "
                           f"{c['proposed']:.2f}")
            click.echo(f"\n  Run `kehpt cull {directory}` to re-score. Your own "
                       f"keep/reject calls and ratings are kept.\n")
            return

    if as_json:
        click.echo(_json.dumps({**result, "genre": genre, "suggestions": notes,
                                "adjustments": changes,
                                "weights": current,
                                "has_overrides": bool(overrides)}, indent=2))
        return

    c = result["counts"]
    click.echo(f"\n  Project : {directory}")
    click.echo(f"  Genre   : {genre}")
    click.echo(f"  Weights : " + ("custom overrides in .kehpt_weights.json"
                                  if overrides else "genre defaults") + "\n")
    if not result["decided"]:
        click.echo("  You haven't made any calls in `kehpt review` yet, so there "
                   "is nothing to learn from.\n")
        return
    click.echo(f"  Frames you decided : {result['decided']} of {result['total']}")
    click.echo(f"  Agreed with the AI : {result['agreement_rate']:.0%}")
    click.echo(f"    rescued  (AI rejected, you kept)  : {c['rescued']}")
    click.echo(f"    overruled (AI kept, you rejected) : {c['overruled']}")
    click.echo(f"    changed your mind / rated a keep  : "
               f"{c['reverted'] + c['confirmed']}\n")

    click.echo(f"  {'':<10}{'frames':>7}{'sharp':>8}{'expos':>8}{'expr':>8}"
               f"{'blink':>8}")
    fmt = lambda v: "   -   " if v is None else f"{v:>7.2f} "
    for label, key in (("AI kept", "ai_kept"), ("Rescued", "rescued"),
                       ("Overruled", "overruled")):
        p = result["profiles"][key]
        click.echo(f"  {label:<10}{p['count']:>7}{fmt(p['sharpness'])}"
                   f"{fmt(p['exposure'])}{fmt(p['expression'])}"
                   f"{fmt(p['blink_share'])}")
    click.echo()
    if notes:
        click.echo("  Suggestions (nothing has been changed):")
        for n in notes:
            click.echo(f"   - {n}")
        if changes:
            click.echo(f"\n  To apply the {len(changes)} change(s) above: "
                       f"kehpt insights {directory} --apply")
    elif result["disagreements"] < MIN_DISAGREEMENTS:
        click.echo(f"  Too few disagreements to suggest anything yet "
                   f"(need {MIN_DISAGREEMENTS}, you have "
                   f"{result['disagreements']}).")
    else:
        click.echo("  No clear pattern: your calls don't differ from the AI's "
                   "in any one score.")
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
@click.option("--min-stars", type=click.IntRange(0, 5), default=0, show_default=True,
              metavar="N",
              help="Only copy frames rated at least N stars (0 copies every "
                   "keeper). Applies to Maybe frames too, so with N above 0 "
                   "an unrated Maybe is left out.")
@click.option("--xmp/--no-xmp", "include_xmp", default=True, show_default=True,
              help="Also copy each keeper's XMP sidecar (it follows any rename).")
@click.option("--dry-run", is_flag=True, default=False,
              help="Show what would be copied without copying anything.")
@click.option("--verbose", "-v", is_flag=True, default=False)
def copy_picks(directory, destination, tiers, by_scene, scene_gap,
               rename_template, include_maybes, min_stars, include_xmp, dry_run,
               verbose):
    """Copy kept frames to another folder, verifying every file by SHA-256.

    \b
    Originals are never moved or changed. Each copy is hashed and compared
    with its source before it is put in place; a mismatch stops the run.
    A kehpt_delivery.json manifest records every file and its hash.

    \b
    Examples:
      kehpt copy-picks ~/Shoots/Wedding /Volumes/Drive/Wedding_Picks --tiers
      kehpt copy-picks ~/Shoots/Wedding ~/Picks --by-scene --maybes \\
          --rename "{date}_{seq}_{name}"
      kehpt copy-picks ~/Shoots/Wedding ~/Best --min-stars 4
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
            click.echo("No Kehpt project found. Run `kehpt cull` first.")
            sys.exit(1)
        try:
            result = deliver_picks(
                db, destination, tiers=tiers, include_xmp=include_xmp,
                dry_run=dry_run, by_scene=by_scene, scene_gap=scene_gap,
                rename=rename_template, include_maybes=include_maybes,
                min_stars=min_stars,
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
    click.echo(f"  Manifest: {Path(destination) / 'kehpt_delivery.json'}\n")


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
@click.option("--rename", "rename", default=None, metavar="TEMPLATE",
              help="Rename the copies, e.g. '{date}_{seq}_{camera}'. Tokens: "
                   "{name} {seq} {date} {time} {camera}. The card's files keep "
                   "their names; sidecars follow their photo.")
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
@click.option("--cull", "cull_after", is_flag=True, default=False,
              help="After importing, cull each date folder that received new "
                   "photos (the same as running `kehpt cull` on it).")
@click.option("--genre", type=click.Choice(GENRE_CHOICES), default=None,
              help="Genre for --cull. Defaults to your config, then 'general'.")
@click.option("--target", type=float, default=None, metavar="PCT",
              help="For --cull: keep the top PCT%% of each folder.")
@click.option("--count", type=int, default=None, metavar="N",
              help="For --cull: keep exactly N images per folder.")
@click.option("--verbose", "-v", is_flag=True, default=False)
@click.pass_context
def import_cmd(ctx, source, destination, folder_format, rename, include_xmp,
               backup_dir, dry_run, yes, list_cards, cull_after, genre, target,
               count, verbose):
    """Copy photos from a card or folder into dated folders, verified.

    \b
    Every file is copied to a temporary name, hashed with SHA-256 and compared
    with the source before it is put in place. Files already in the library
    (same content, wherever filed) are skipped. XMP sidecars travel with
    their photos. An audit folder (scan manifest, copy log, summary) is
    written to DESTINATION/kehpt_import_logs/ for every run.

    \b
    Kehpt never deletes, moves or changes anything on the source. There is
    no option for it: check the audit log, then clear the card yourself.

    \b
    Examples:
      kehpt import --list-cards
      kehpt import /Volumes/EOS_DIGITAL ~/Photos/Library --dry-run
      kehpt import /Volumes/EOS_DIGITAL ~/Photos/Library --backup /Volumes/Backup/Cards
      kehpt import /Volumes/EOS_DIGITAL ~/Photos/Library --rename "{date}_{seq}_{camera}"
      kehpt import /Volumes/EOS_DIGITAL ~/Photos/Library --cull --genre wedding --count 40

    \b
    With --cull, every date folder that received new photos is then culled
    exactly as `kehpt cull` would (bursts, scores, XMP sidecars). Review the
    result afterwards with `kehpt review <folder>`.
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
    if not cull_after and (genre or target is not None or count is not None):
        raise click.UsageError("--genre, --target and --count only apply with --cull.")
    if cull_after:
        from .config import cull_default_map
        defaults = cull_default_map()
        genre = genre or defaults.get("genre") or "general"
        if target is None and count is None:
            target, count = defaults.get("target"), defaults.get("count")

    dest = Path(destination)
    lib = LibraryIndex(dest).refresh() if dest.exists() else LibraryIndex(dest)

    click.echo(f"\n  Scanning {source} ...")
    try:
        plan = plan_import(
            source, dest, folder_format=folder_format, include_xmp=include_xmp,
            library=lib, rename=rename,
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
        if cull_after and info["new"]:
            click.echo(f"\n  Would then cull {len(info['dates'])} folder(s) "
                       f"as '{genre}': {', '.join(info['dates'][:6])}")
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
            library=lib, rename=rename,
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

    if cull_after:
        from .importer import NEW
        folders = sorted({i["dest"].parent for i in plan
                          if i["kind"] == "image" and i["status"] == NEW})
        failed = []
        for n, folder in enumerate(folders, 1):
            click.echo(f"  Culling {folder.relative_to(dest)}  ({n}/{len(folders)})")
            try:
                ctx.invoke(cull, directory=str(folder), genre=genre,
                           target=target, count=count)
            except SystemExit as e:
                if e.code not in (0, None):
                    failed.append(folder)
            except Exception as e:
                # One bad folder (a corrupt file, a database error) must not
                # stop the others. Ctrl+C is not an Exception and still aborts.
                click.echo(f"  Culling {folder.name} failed: {e}", err=True)
                failed.append(folder)
        if failed:
            click.echo("  Import finished, but culling failed for: "
                       + ", ".join(str(f.relative_to(dest)) for f in failed),
                       err=True)
            sys.exit(1)
        click.echo(f"  Culled {len(folders)} folder(s). Review with: "
                   f"kehpt review <folder>\n")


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
            click.echo("No Kehpt project found. Run `kehpt cull` first.")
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
        click.echo("  Active defaults for `kehpt cull` (file + KEHPT_* env vars):")
        for key, value in cfg.items():
            click.echo(f"    {key:<18} {value}")
    else:
        click.echo("  No defaults set. Create the file as JSON, e.g.:")
        click.echo('    {"genre": "wedding", "target": 20, "workers": 8}')
    click.echo("  Command-line flags always override these.\n")


# ── taste ──────────────────────────────────────────────────────────────────────

@cli.group()
def taste():
    """Train, inspect, and apply a learned taste model from review calls.

    \b
    Typical workflow:
      kehpt taste train ~/Shoots/Wedding1
      kehpt taste status
      kehpt cull ~/Shoots/Wedding2 --taste
    """


@taste.command("train")
@click.argument(
    "directories",
    nargs=-1,
    required=True,
    metavar="SHOOT...",
    type=click.Path(exists=True, file_okay=False, dir_okay=True,
                    readable=True, resolve_path=True),
)
@click.option("--project", "project_local", is_flag=True, default=False,
              help="Save as .kehpt_taste.json inside the shoot folder instead of "
                   "the global taste model.")
@click.option("--fresh", is_flag=True, default=False,
              help="Train from scratch instead of merging with previously saved samples.")
@click.option("--out", "out_path", type=click.Path(dir_okay=False, resolve_path=True),
              default=None, help="Write the trained model to a custom path.")
@click.option("--onnx", "onnx_path",
              type=click.Path(exists=True, dir_okay=False, resolve_path=True),
              default=None, help="Optional ONNX visual embedder model file.")
@click.option("--weight", type=click.FloatRange(0.0, 1.0), default=None,
              metavar="W", help="Default blend weight to store in the model (0-1).")
@click.option("--json", "as_json", is_flag=True, default=False,
              help="Print training summary as JSON.")
def taste_train(directories, project_local, fresh, out_path, onnx_path, weight, as_json):
    """Learn your culling taste from review calls in one or more shoots."""
    import json as _json
    from .taste import TasteError, explain_model, train_from_directories

    try:
        model, target = train_from_directories(
            [Path(d) for d in directories],
            fresh=fresh,
            project_local=project_local,
            out_path=Path(out_path) if out_path else None,
            onnx_path=Path(onnx_path) if onnx_path else None,
            taste_weight=weight,
        )
    except TasteError as e:
        click.echo(f"\n  {e}\n", err=True)
        sys.exit(1)

    signals = explain_model(model, top_n=5)
    stats = model["stats"]
    if as_json:
        click.echo(_json.dumps({
            "path": str(target),
            "backend": model["backend"],
            "onnx_dim": model.get("onnx_dim", 0),
            "stats": stats,
            "top_signals": signals,
        }, indent=2))
        return

    click.echo(f"\n  Taste model saved : {target}")
    click.echo(f"  Backend           : {model['backend']}"
               + (f" + ONNX ({model['onnx_dim']}d)" if model.get("onnx_dim") else ""))
    click.echo(f"  Training set      : {stats['samples']} samples "
               f"({stats['positives']} kept, {stats['negatives']} rejected; "
               f"{stats['shoots']} shoot(s))")
    acc = f"{stats['train_accuracy']:.0%}"
    if stats.get("cv_accuracy") is not None:
        acc += f"  |  CV accuracy: {stats['cv_accuracy']:.0%}"
    click.echo(f"  Train accuracy    : {acc}")
    if signals:
        click.echo("\n  Strongest learned signals:")
        for s in signals:
            arrow = "+" if s["direction"] == "keep" else "-"
            click.echo(f"    {arrow} {s['summary']} ({s['feature']}: {s['coef']:+.2f})")
    hint = f"kehpt cull {directories[0]}" if project_local else f"kehpt cull <shoot> --taste"
    click.echo(f"\n  Next: run `{hint}` to score with your learned taste.\n")


@taste.command("apply")
@click.argument(
    "directory",
    metavar="DIRECTORY",
    type=click.Path(exists=True, file_okay=False, dir_okay=True,
                    readable=True, resolve_path=True),
)
@click.option("--model", "model_path",
              type=click.Path(exists=True, dir_okay=False, resolve_path=True),
              default=None, help="Use a specific taste model file instead of the global one.")
@click.option("--weight", type=click.FloatRange(0.0, 1.0), default=None,
              metavar="W", help="Default blend weight for this project (0-1).")
def taste_apply(directory, model_path, weight):
    """Attach the trained taste model to DIRECTORY (.kehpt_taste.json)."""
    from .taste import (TasteError, load_model, project_taste_path,
                        save_model, taste_model_path, validate_taste_weight)

    src = Path(model_path) if model_path else taste_model_path()
    try:
        model = load_model(src)
        if weight is not None:
            model["taste_weight"] = validate_taste_weight(weight)
        dest = save_model(model, project_taste_path(directory))
    except TasteError as e:
        click.echo(f"\n  {e}\n", err=True)
        sys.exit(1)

    click.echo(f"\n  Applied taste model -> {dest}")
    click.echo(f"  Run `kehpt cull {directory}` to re-score with your learned taste "
               f"(your keep/reject calls and ratings are preserved).\n")


@taste.command("status")
@click.argument(
    "directory",
    required=False,
    metavar="[DIRECTORY]",
    type=click.Path(exists=True, file_okay=False, dir_okay=True,
                    readable=True, resolve_path=True),
)
@click.option("--model", "model_path",
              type=click.Path(exists=True, dir_okay=False, resolve_path=True),
              default=None, help="Inspect a specific taste model file.")
@click.option("--json", "as_json", is_flag=True, default=False,
              help="Print model status as JSON.")
def taste_status(directory, model_path, as_json):
    """Show the active learned taste model, accuracy, and top drivers."""
    import datetime
    import json as _json
    from .taste import (TasteError, explain_model, load_model,
                        project_taste_path, taste_model_path)

    if model_path:
        path = Path(model_path)
    elif directory and project_taste_path(directory).exists():
        path = project_taste_path(directory)
    else:
        path = taste_model_path()

    try:
        model = load_model(path)
    except TasteError as e:
        if as_json:
            click.echo(_json.dumps({"exists": False, "path": str(path), "error": str(e)}, indent=2))
            sys.exit(1)
        click.echo(f"\n  No taste model at {path}.")
        click.echo("  Review frames in `kehpt review` and run `kehpt taste train <shoot>`.\n")
        return

    signals = explain_model(model, top_n=6)
    stats = model.get("stats", {})
    if as_json:
        click.echo(_json.dumps({
            "exists": True,
            "path": str(path),
            "backend": model["backend"],
            "onnx_dim": model.get("onnx_dim", 0),
            "trained_at": model.get("trained_at"),
            "stats": stats,
            "top_signals": signals,
        }, indent=2))
        return

    ts = model.get("trained_at")
    when = (datetime.datetime.fromtimestamp(ts).strftime("%Y-%m-%d %H:%M")
            if ts else "unknown")
    click.echo(f"\n  Taste model : {path}")
    click.echo(f"  Trained     : {when}  (backend: {model['backend']}"
               + (f", ONNX {model['onnx_dim']}d" if model.get("onnx_dim") else "") + ")")
    click.echo(f"  Samples     : {stats.get('samples', 0)} "
               f"({stats.get('positives', 0)} kept, {stats.get('negatives', 0)} rejected, "
               f"{stats.get('shoots', 0)} shoot(s))")
    if stats.get("train_accuracy") is not None:
        acc = f"{stats['train_accuracy']:.0%}"
        if stats.get("cv_accuracy") is not None:
            acc += f"  |  CV: {stats['cv_accuracy']:.0%}"
        click.echo(f"  Accuracy    : {acc}")
    if signals:
        click.echo("\n  Learned preferences:")
        for s in signals:
            arrow = "+" if s["direction"] == "keep" else "-"
            click.echo(f"    {arrow} {s['summary']} ({s['feature']}: {s['coef']:+.2f})")
    click.echo()


@taste.command("predict")
@click.argument(
    "directory",
    metavar="DIRECTORY",
    type=click.Path(exists=True, file_okay=False, dir_okay=True,
                    readable=True, resolve_path=True),
)
@click.option("--model", "model_path",
              type=click.Path(exists=True, dir_okay=False, resolve_path=True),
              default=None, help="Use a specific taste model file.")
@click.option("--weight", type=click.FloatRange(0.0, 1.0), default=None,
              metavar="W", help="Preview blend weight (0-1, default 0.30).")
@click.option("--top", "top_n", type=int, default=5, show_default=True,
              help="How many top/shifted frames to show.")
@click.option("--json", "as_json", is_flag=True, default=False,
              help="Print full per-frame predictions as JSON.")
def taste_predict(directory, model_path, weight, top_n, as_json):
    """Preview how the learned taste model scores frames in DIRECTORY."""
    import json as _json
    from .db import ProjectDB
    from .taste import (DEFAULT_TASTE_WEIGHT, TasteError, load_model,
                        preview_predictions, project_taste_path, taste_model_path)

    if model_path:
        m_path = Path(model_path)
    elif project_taste_path(directory).exists():
        m_path = project_taste_path(directory)
    else:
        m_path = taste_model_path()

    db = ProjectDB(Path(directory))
    with db.connect():
        if db.image_count() == 0:
            click.echo("No Kehpt project found. Run `kehpt cull` first.")
            sys.exit(1)
        try:
            model = load_model(m_path)
            eff_w = weight if weight is not None else float(model.get("taste_weight", DEFAULT_TASTE_WEIGHT))
            result = preview_predictions(db, model, taste_weight=eff_w, top_n=top_n)
        except TasteError as e:
            click.echo(f"\n  {e}\n", err=True)
            sys.exit(1)

    if as_json:
        click.echo(_json.dumps(result, indent=2))
        return

    click.echo(f"\n  Project : {directory}")
    click.echo(f"  Model   : {m_path}  (preview weight {result['taste_weight']:.2f})")
    click.echo(f"  Frames  : {result['total']}  (mean taste score: {result['mean_taste']:.2f})\n")
    click.echo("  Top taste matches:")
    for f in result["top_preferred"]:
        click.echo(f"    {f['filename']:<24} taste {f['taste_score']:.2f}  "
                   f"IQA {f['composite']:.2f} -> {f['blended']:.2f}")
    click.echo("\n  Biggest upward shifts:")
    for f in result["biggest_lifts"]:
        click.echo(f"    {f['filename']:<24} {f['delta']:+.2f}  "
                   f"({f['composite']:.2f} -> {f['blended']:.2f}, taste {f['taste_score']:.2f})")
    click.echo()


@taste.command("reset")
@click.argument(
    "directory",
    required=False,
    metavar="[DIRECTORY]",
    type=click.Path(exists=True, file_okay=False, dir_okay=True,
                    readable=True, resolve_path=True),
)
@click.option("--global", "remove_global", is_flag=True, default=False,
              help="Remove the global taste model (~/.kehpt/taste_model.json).")
def taste_reset(directory, remove_global):
    """Remove a project's .kehpt_taste.json (or the global model with --global)."""
    from .taste import project_taste_path, remove_model, taste_model_path

    if remove_global:
        path = taste_model_path()
        if remove_model(path):
            click.echo(f"\n  Global taste model removed ({path}).\n")
        else:
            click.echo("\n  No global taste model found.\n")
        return

    if not directory:
        raise click.UsageError("Provide DIRECTORY or pass --global.")
    path = project_taste_path(directory)
    if remove_model(path):
        click.echo(f"\n  Project taste model removed. Run `kehpt cull {directory}` "
                   f"to restore rule-based scores.\n")
    else:
        click.echo("\n  This project has no .kehpt_taste.json file.\n")


cli.add_command(library)
cli.add_command(develop)
cli.add_command(gallery)
cli.add_command(learn_style)


def main():
    if len(sys.argv) == 1:
        from .ui.tui import run_tui
        run_tui()
    else:
        cli()


if __name__ == "__main__":
    main()
