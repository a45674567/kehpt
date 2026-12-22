"""Exercise the pinned kit examples with real editor libraries and Rust tools."""
import argparse
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from test_conversion import BINARY, KEHPT, KIT, load
from test_timeline import DATA, checked


def movies(root):
    import opentimelineio as otio

    print("OpenTimelineIO", otio.__version__, flush=True)
    for fmt in ("otio", "mlt"):
        edit = "cut." + fmt
        package = root / fmt
        restored = root / ("restored-" + fmt)
        checked(BINARY, "discover", DATA / edit, package, "--paired-xml")
        options = ["--audit", "--paired-xml"] if fmt == "otio" else []
        checked(KEHPT, "oml", "restore", package / "offline/Project.ml", restored,
                "--store", "shelf=" + str(package / "complete/data"), "--select",
                "data/" + edit, *options)
        recovered = restored / "data"
        if fmt == "mlt":
            render = load(KIT / "tests/render_mlt.py")
            with TemporaryDirectory() as scratch:
                render.verify(Path(scratch), DATA, recovered)
            continue

        # Never ask the OTIO reader to resolve media or evaluate an external URL.
        doc = json.loads((recovered / edit).read_bytes())
        clip = doc["tracks"]["children"][0]["children"][0]
        refs = clip["media_references"]
        first = clip["active_media_reference_key"]
        refs["OTHER"] = {**refs[first], "target_url": "A/C0001.MP4"}
        sample = root / "variant.otio"
        for key, other in [(first, "OTHER"), ("OTHER", first)]:
            clip["active_media_reference_key"] = key
            sample.write_text(json.dumps(doc))
            timeline = otio.adapters.read_from_file(
                str(sample), media_linker_name=otio.media_linker.MediaLinkingPolicy.DoNotLinkMedia
            )
            targets = [track[0].media_reference.target_url for track in timeline.tracks]
            actual = checked(BINARY, "scan", sample)
            if targets != actual["refs"] or actual["alternatives"] != [refs[other]["target_url"]]:
                raise ValueError("OTIO and Rust selected different media")
            if any((t[0].duration().value, t[0].duration().rate) != (24, 24)
                   for t in timeline.tracks):
                raise ValueError("OTIO duration changed")
            if key == first and not all((recovered / name).is_file() for name in targets):
                raise ValueError("Active media missing")
        print("PASS OTIO both active keys, 24 frames at 24 fps", flush=True)


def blender(root):
    # Blender's own API supplies a report. The Rust exporter receives no PATH
    # and an independent Python reader recovers the Rust-generated snapshots.
    fixture = load(KIT / "adapters/blender/check.py")

    def export(work, edit, output, report, *options, expected_code=0):
        p = subprocess.run(
            [BINARY, "discover", edit, output, "--blender-report", report, *options],
            cwd=work, env={"PATH": ""}, capture_output=True, text=True, timeout=60,
        )
        if p.returncode != expected_code:
            raise AssertionError((p.returncode, p.stdout, p.stderr))
        return p.stdout + p.stderr

    fixture.export = export
    print(json.dumps(fixture.handover(root), indent=2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--blender", action="store_true", help="Also run Blender 4.3 VSE")
    args = parser.parse_args()
    with TemporaryDirectory() as directory:
        movies(Path(directory))
    if args.blender:
        with TemporaryDirectory() as directory:
            blender(Path(directory).resolve())
