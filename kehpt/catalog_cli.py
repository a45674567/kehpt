"""Command line for the local media library."""

import json
import sqlite3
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
@click.pass_obj
def scan(store, folder, name, depth):
    """Index or refresh a source. Light and deep scans keep offline previews."""
    click.echo(json.dumps(catalog.scan(store, folder, name, depth)))


@library.command()
@click.argument("query", required=False, default="")
@click.option("--album")
@click.option("--drive")
@click.option("--similar", type=int, help="Rank similar photographs using a file ID.")
@click.option("--save", metavar="NAME", help="Save this text search as a smart bin.")
@click.option("--bin", "saved", metavar="NAME", help="Run a saved search.")
@click.option("--limit", default=100, type=click.IntRange(1, 10000))
@click.option("--offset", default=0, type=click.IntRange(min=0))
@click.pass_obj
def find(store, query, album, drive, similar, save, saved, limit, offset):
    """Search cached names, paths, drives, cameras and tags."""
    with catalog.connect(store) as db:
        if saved:
            row = db.execute(
                "SELECT query FROM searches WHERE name=?", (saved,)
            ).fetchone()
            if not row:
                raise ValueError("Unknown saved search")
            query = row[0]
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
            db.execute("INSERT OR REPLACE INTO searches VALUES (?,?)", (save, query))
        for row in catalog.search(db, query, album, similar, limit, offset, drive):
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
