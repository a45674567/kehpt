"""Local rendering, colour transfer and static proof delivery.

Only derived JPEGs are written. Source metadata and absolute paths stay out of
the gallery. The profile is three explicit 256-entry channel curves.
"""

import io
import json
import math
from pathlib import Path
from uuid import uuid4

import click
import cv2
import numpy as np
import rawpy
from jinja2 import Environment, PackageLoader
from PIL import Image, ImageCms, ImageEnhance, ImageOps

from .db import ProjectDB
from .delivery import sha256_file
from .ingestion import RAW_EXTENSIONS, SUPPORTED_EXTENSIONS
from .storage import atomic_text, confined, publish_new, staged


def load_image(path):
    if path.suffix.lower() in RAW_EXTENSIONS:
        with rawpy.imread(str(path)) as raw:
            return Image.fromarray(
                raw.postprocess(
                    use_camera_wb=True, output_bps=8, output_color=rawpy.ColorSpace.sRGB
                )
            )
    with Image.open(path) as source:
        im = ImageOps.exif_transpose(source)
        if im.mode.startswith("I;16"):
            return Image.fromarray((np.asarray(im) >> 8).astype("uint8")).convert("RGB")
        if im.info.get("icc_profile"):
            profile = ImageCms.ImageCmsProfile(io.BytesIO(im.info["icc_profile"]))
            im = ImageCms.profileToProfile(
                im, profile, ImageCms.createProfile("sRGB"), outputMode="RGB"
            )
        return im.convert("RGB")


def learn(pairs):
    """Fit monotone RGB tone curves from corresponding before/after distributions."""
    samples = []
    for pair in pairs:
        before, after = [load_image(Path(p)).resize((256, 256)) for p in pair]
        channels = []
        for x, y in zip(before.split(), after.split()):
            percentiles = np.linspace(0, 100, 51)
            sx = np.percentile(np.asarray(x), percentiles)
            sy = np.percentile(np.asarray(y), percentiles)
            if sx[-1] - sx[0] < 16:
                raise ValueError(
                    "Choose samples with a wider range of tones in each channel"
                )
            values, first = np.unique(sx, return_index=True)
            # Anchor the unobserved ends to avoid clipping the whole next shoot.
            channels.append(
                np.interp(np.arange(256), [-1, *values, 256], [0, *sy[first], 255])
            )
        samples.append(channels)
    return {
        "version": 1,
        "samples": len(samples),
        "curves": np.rint(np.median(samples, axis=0)).astype(int).tolist(),
    }


def read_style(path):
    if path.stat().st_size > 65536:
        raise ValueError("Style file is too large")
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict) or data.get("version") != 1:
        raise ValueError("Expected a Kehpt style profile")
    curves = data.get("curves")
    if (
        not isinstance(curves, list)
        or len(curves) != 3
        or any(
            not isinstance(c, list)
            or len(c) != 256
            or any(type(v) is not int or not 0 <= v <= 255 for v in c)
            or c != sorted(c)
            for c in curves
        )
    ):
        raise ValueError("Invalid RGB tone curves")
    return [v for c in curves for v in c]


def soften_faces(image, strength):
    """Apply an edge-preserving filter only inside feathered face ellipses."""
    small = image.copy()
    small.thumbnail((1024, 1024))
    gray = cv2.cvtColor(np.asarray(small), cv2.COLOR_RGB2GRAY)
    detector = cv2.CascadeClassifier(
        cv2.data.haarcascades + "haarcascade_frontalface_default.xml"
    )
    if detector.empty():
        raise ValueError("OpenCV face detector unavailable")
    boxes = detector.detectMultiScale(
        gray, scaleFactor=1.1, minNeighbors=5, minSize=(40, 40)
    )
    result = image.copy()
    for x, y, w, h in boxes:
        sx, sy = image.width / small.width, image.height / small.height
        box = (round(x * sx), round(y * sy), round((x + w) * sx), round((y + h) * sy))
        patch = image.crop(box)
        pixels = np.asarray(patch)
        smooth = cv2.bilateralFilter(pixels, 9, 32, 7)
        mask = np.zeros(pixels.shape[:2], np.uint8)
        cv2.ellipse(
            mask,
            (patch.width // 2, patch.height // 2),
            (int(patch.width * 0.41), int(patch.height * 0.46)),
            0,
            0,
            360,
            round(255 * strength),
            -1,
        )
        mask = cv2.GaussianBlur(mask, (0, 0), max(1, patch.width * 0.025))
        result.paste(Image.fromarray(smooth), box, Image.fromarray(mask))
    return result, len(boxes)


def render(image, look, exposure, contrast, saturation, curves, soften):
    if not all(math.isfinite(v) for v in (exposure, contrast, saturation, soften)):
        raise ValueError("Adjustments must be finite")
    if exposure:
        # Scale linear light, then encode back to sRGB.
        x = np.arange(256) / 255
        light = (
            np.where(x <= 0.04045, x / 12.92, ((x + 0.055) / 1.055) ** 2.4)
            * 2**exposure
        )
        srgb = np.where(
            light <= 0.0031308, light * 12.92, 1.055 * light ** (1 / 2.4) - 0.055
        )
        image = image.point(np.rint(srgb.clip(0, 1) * 255).astype(int).tolist() * 3)
    if curves:
        image = image.point(curves)
    if look == "warm":
        image = image.point(
            [min(255, round(v * f)) for f in (1.05, 1, 0.93) for v in range(256)]
        )
    if look == "mono":
        image = ImageOps.grayscale(image).convert("RGB")
    if contrast != 1:
        image = ImageEnhance.Contrast(image).enhance(contrast)
    if saturation != 1:
        image = ImageEnhance.Color(image).enhance(saturation)
    if soften:
        return soften_faces(image, soften)
    return image, 0


def export_images(
    project,
    dest,
    *,
    min_stars=0,
    look="neutral",
    exposure=0,
    contrast=1,
    saturation=1,
    style=None,
    soften=0,
    max_edge=None,
    gallery_title=None,
):
    project, dest = Path(project).resolve(), Path(dest).resolve()
    if project == dest or project in dest.parents:
        raise ValueError("Export to a new folder outside the shoot")
    if not (project / ".kehpt.db").is_file():
        raise ValueError("Run kehpt cull on this shoot first")
    curves = read_style(style) if style else None
    with ProjectDB(project) as db:
        rows = [
            r
            for r in db.get_selections()
            if r["selected"] and (r["star"] or 0) >= min_stars
        ]
    if not rows:
        raise ValueError("No kept images match this rating")
    files = []
    for row in rows:
        path = confined(project, Path(row["path"]))
        if path.suffix.lower() not in SUPPORTED_EXTENSIONS or not path.is_file():
            raise ValueError(f"Missing or unsupported photo: {path.name}")
        files.append((row["id"], path))
    dest.mkdir(parents=True, exist_ok=False)
    gallery_id = uuid4().hex
    report = {
        "completed": False,
        "look": look,
        "exposure": exposure,
        "contrast": contrast,
        "saturation": saturation,
        "soften": soften,
        "max_edge": max_edge,
        "style_sha256": sha256_file(style) if style else None,
        "entries": [],
    }
    try:
        for image_id, path in files:
            image = load_image(path)
            if max_edge:
                image.thumbnail((max_edge, max_edge), Image.Resampling.LANCZOS)
            image, faces = render(
                image, look, exposure, contrast, saturation, curves, soften
            )
            target = dest / f"photo-{image_id:06d}.jpg"
            with staged(target) as tmp:
                image.save(tmp, "JPEG", quality=93, optimize=True)
                with Image.open(tmp) as check:
                    check.load()
                    if check.size != image.size:
                        raise ValueError("Rendered image size mismatch")
                digest = sha256_file(tmp)
                publish_new(tmp, target)
            entry = dict(
                id=image_id, file=target.name, sha256=digest, faces_softened=faces
            )
            if gallery_title is None:
                entry["source"] = path.relative_to(project).as_posix()
            report["entries"].append(entry)
        if gallery_title is not None:
            env = Environment(loader=PackageLoader("kehpt.ui"), autoescape=True)
            html = env.get_template("proof.html").render(
                title=gallery_title, photos=report["entries"], gallery_id=gallery_id
            )
            atomic_text(dest / "index.html", html)
            report["gallery_id"] = gallery_id
        report["completed"] = True
    finally:
        atomic_text(dest / "manifest.json", json.dumps(report, indent=2))
    return report


@click.command("learn-style")
@click.argument("output", type=click.Path(path_type=Path, dir_okay=False))
@click.option(
    "--pair",
    nargs=2,
    multiple=True,
    required=True,
    type=click.Path(exists=True, dir_okay=False, path_type=Path),
    metavar="BEFORE AFTER",
)
def learn_style(output, pair):
    """Learn a global colour profile from paired originals and edits."""
    try:
        profile = learn(pair)
        with staged(output) as tmp:
            tmp.write_text(json.dumps(profile), encoding="utf-8")
            publish_new(tmp, output)
    except Exception as exc:
        raise click.ClickException(f"Could not learn style: {exc}") from exc
    click.echo(f"Saved {output} from {len(pair)} pairs")


def options(func):
    for opt in [
        click.argument("dest", type=click.Path(file_okay=False, path_type=Path)),
        click.argument(
            "project", type=click.Path(exists=True, file_okay=False, path_type=Path)
        ),
        click.option("--min-stars", type=click.IntRange(0, 5), default=0),
        click.option(
            "--look", type=click.Choice(["neutral", "warm", "mono"]), default="neutral"
        ),
        click.option(
            "--style", type=click.Path(exists=True, dir_okay=False, path_type=Path)
        ),
        click.option(
            "--exposure",
            type=click.FloatRange(-4, 4),
            default=0.0,
            help="Exposure compensation in stops.",
        ),
        click.option("--contrast", type=click.FloatRange(0, 2), default=1.0),
        click.option("--saturation", type=click.FloatRange(0, 2), default=1.0),
        click.option(
            "--soften",
            type=click.FloatRange(0, 1),
            default=0.0,
            help="Experimental face smoothing strength.",
        ),
    ]:
        func = opt(func)
    return func


def _export(**kwargs):
    try:
        report = export_images(**kwargs)
    except Exception as exc:
        raise click.ClickException(f"Export incomplete: {exc}") from exc
    click.echo(f"Rendered {len(report['entries'])} photographs in {kwargs['dest']}")


@click.command()
@options
@click.option(
    "--max-edge",
    type=click.IntRange(64, 30000),
    help="Maximum output dimension in pixels.",
)
def develop(**kwargs):
    """Render kept originals to JPEG in a new destination folder."""
    _export(**kwargs)


@click.command()
@options
@click.option("--title", default="Proofs", help="Gallery title.")
@click.option(
    "--max-edge", type=click.IntRange(64, 4096), default=1600, show_default=True
)
def gallery(title, **kwargs):
    """Build a shareable static proof gallery with downloadable JPEGs."""
    _export(gallery_title=title, **kwargs)
