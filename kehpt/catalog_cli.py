"""Command line for the local media library."""

import json
import sqlite3
import sys
from pathlib import Path

import click

from . import catalog
from .delivery import IntegrityError


class CatalogGroup(click.Group):
    def invoke(self, ctx):
        try:
            return super().invoke(ctx)
        except (ValueError, OSError, IntegrityError, sqlite3.Error) as exc:
            raise click.ClickException(str(exc)) from exc


@click.group(cls=CatalogGroup)
@click.option(
    "--store",
    type=click.Path(path_type=Path),
    envvar="KEHPT_CATALOG",
    default=lambda: Path.home() / ".kehpt" / "catalog",
    help="Catalogue folder, separate from the indexed drives.",
)
@click.pass_context
def library(ctx, store):
    """Index drives, find files offline and gather albums."""
    ctx.obj = store.expanduser().resolve()


@library.command()
@click.argument("folder", type=click.Path(exists=True, file_okay=False, path_type=Path))
@click.option("--name", required=True, help="Stable display name for the drive.")
@click.option(
    "--depth", type=click.Choice(catalog.DEPTHS), default="metadata", show_default=True
)
@click.option(
    "--semantic",
    is_flag=True,
    help="Index photos for local description search after scanning.",
)
@click.pass_obj
def scan(store, folder, name, depth, semantic):
    """Index or refresh a source. Light and deep scans keep offline previews."""
    if semantic and depth == "metadata":
        raise click.UsageError("Choose --depth light or deep to index photos")
    click.echo(json.dumps(catalog.scan(store, folder, name, depth)))
    if semantic:
        _index(store, name)


def _index(store, drive):
    from .semantic import index_photos

    def progress(done, total):
        if sys.stderr.isatty():
            click.echo(f"Indexed {done} of {total} pending photos", err=True)

    click.echo(json.dumps(index_photos(store, drive, progress)))


@library.command("index-photos")
@click.option("--drive", help="Index one named drive, including when disconnected.")
@click.pass_obj
def index_photos(store, drive):
    """Build or update the semantic index from cached photo previews."""
    _index(store, drive)


@library.command()
@click.argument("query", required=False, default="")
@click.option("--album")
@click.option("--drive")
@click.option("--similar", type=int, help="Rank similar photographs using a file ID.")
@click.option(
    "--semantic",
    is_flag=True,
    help="Rank by a description or the content of --similar ID.",
)
@click.option("--save", metavar="NAME", help="Save this text search as a smart bin.")
@click.option("--bin", "saved", metavar="NAME", help="Run a saved search.")
@click.option("--limit", default=100, type=click.IntRange(1, 10000))
@click.option("--offset", default=0, type=click.IntRange(min=0))
@click.pass_obj
def find(store, query, album, drive, similar, save, saved, limit, offset, semantic):
    """Search cached names, tags, media details, captions and speech."""
    with catalog.connect(store) as db:
        if saved:
            matches = catalog.saved_searches(db, saved)
            if not matches:
                raise ValueError("Unknown saved search")
            query = matches[0]["query"]
            semantic = matches[0]["mode"] == "semantic"
        rows = catalog.search(
            db, query, album, similar, limit, offset, drive, semantic=semantic
        )
        if save:
            if (
                not save.strip()
                or not query.strip()
                or album
                or drive
                or similar is not None
            ):
                raise ValueError(
                    "Save a non-empty text search without additional filters"
                )
            catalog.save_search(db, save, query, semantic)
        for row in rows:
            status = "" if row["present"] else " [missing]"
            click.echo(
                f"{row['id']}\t{row['source']}\t{row['path']}{status}\t{row['tags'] or ''}"
            )


@library.command()
@click.argument("kind", type=click.Choice(["tag", "album"]))
@click.argument("name")
@click.argument("ids", nargs=-1, type=int, required=True)
@click.option("--remove", is_flag=True)
@click.pass_obj
def label(store, kind, name, ids, remove):
    """Add or remove tags and album memberships by file ID."""
    with catalog.connect(store) as db:
        catalog.label(db, ids, kind, name, remove)
    click.echo(f"Updated {len(set(ids))} files")


@library.command()
@click.argument("album")
@click.argument("dest", type=click.Path(file_okay=False, path_type=Path))
@click.option("--dry-run", is_flag=True)
@click.pass_obj
def gather(store, album, dest, dry_run):
    """Locate required drives and make verified copies of an album."""
    with catalog.connect(store) as db:
        result = catalog.gather(db, album, dest, dry_run)
    if result["missing"]:
        raise click.ClickException(
            "Connect or rescan these sources:\n" + "\n".join(result["missing"])
        )
    click.echo(json.dumps({k: v for k, v in result.items() if k != "entries"}))


@library.command()
@click.option("--port", default=7843, type=click.IntRange(1, 65535))
@click.pass_obj
def browse(store, port):
    """Browse offline photos, drives, tags, albums and saved searches."""
    from .ui.library import create_library
    from .ui.local import serve_local

    click.echo(f"Library at http://127.0.0.1:{port}")
    serve_local(create_library(store), "127.0.0.1", port)


@library.command()
@click.argument("drive")
@click.argument("ids", nargs=-1, type=click.IntRange(1, 2**63 - 1))
@click.option(
    "--language", help="Spoken language code, such as en or fr. Default is automatic."
)
@click.option(
    "--force", is_flag=True, help="Reprocess files with a current transcript."
)
@click.pass_obj
def transcribe(store, drive, ids, language, force):
    """Transcribe audio and video on a drive, optionally limiting to file IDs."""
    from .speech import transcribe as run

    def progress(i, total, path):
        click.echo(f"[{i}/{total}] {path}", err=True)

    result = run(store, drive, ids, language, force, progress)
    click.echo(json.dumps(result))
    if result["errors"]:
        raise click.ClickException(
            "Some files could not be transcribed. Correct the errors and retry."
        )


@library.command()
@click.argument("asset", type=click.IntRange(1, 2**63 - 1))
@click.pass_obj
def transcript(store, asset):
    """Show an indexed transcript with approximate timestamps."""
    from .speech import read_transcript, timestamp

    with catalog.connect(store) as db:
        name, language, segments = read_transcript(db, asset)
    click.echo(f"{name} ({language or 'unknown language'})")
    for start, text in segments:
        click.echo(f"{timestamp(start)}  {text}")
    if not segments:
        click.echo("No speech detected.")
