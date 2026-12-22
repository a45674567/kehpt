"""Local Linux playback experiment. Runs FFmpeg and a three-cut MLT edit offline."""

import argparse
import json
import math
import os
import subprocess
import tempfile
from pathlib import Path
from time import perf_counter_ns
from unittest.mock import patch

from drive import Drive, build_map
from drive_http import bridge
from store import HERE, Vault, require, sha

SAMPLE = HERE.parents[1] / "examples/oml-review"
MOVIE = "data/Sequence.mp4"
BLOCK = 65536
CUTS = ((72, 95), (12, 35), (100, 123))


def run(*args):
    result = subprocess.run(args, check=False, capture_output=True, timeout=60)
    require(
        result.returncode == 0, f"{args[0]} failed. Check the installed media tools."
    )
    return result.stdout


def frame(source, at):
    start = perf_counter_ns()
    result = run(
        "ffmpeg",
        "-nostdin",
        "-v",
        "error",
        "-ss",
        str(at),
        "-i",
        source,
        "-map",
        "0:v:0",
        "-frames:v",
        "1",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "yuv420p",
        "-",
    )
    elapsed = round((perf_counter_ns() - start) / 1e6, 3)
    require(len(result) == 640 * 360 * 3 // 2, "Missing decoded frame")
    return sha(result), elapsed


def edit(source, out):
    args = ["melt", "-profile", "atsc_720p_24"]
    for start, end in CUTS:
        args.extend((source, f"in={start}", f"out={end}"))
    run(
        *args,
        "-consumer",
        f"avformat:{out}",
        "vcodec=ffv1",
        "acodec=pcm_s16le",
        "ar=48000",
        "real_time=-1",
    )
    common = ("ffmpeg", "-nostdin", "-v", "error", "-i", out)
    hashes = run(*common, "-map", "0:v:0", "-f", "framehash", "-").splitlines()
    frames = [
        row.split(b",")[-1].strip()
        for row in hashes
        if row and not row.startswith(b"#")
    ]
    pcm = run(*common, "-map", "0:a:0", "-ac", "2", "-ar", "48000", "-f", "s16le", "-")
    require(len(frames) == 72 and len(pcm) == 144000 * 4, "Missing frames or audio")
    return {
        "frames": len(frames),
        "frameSequenceSha256": sha(b"".join(frames)),
        "stereoSampleFrames": len(pcm) // 4,
        "pcmSha256": sha(pcm),
    }


def summarize(trials):
    times = sorted(row["ms"] for row in trials)
    return {
        "runs": len(times),
        "medianMs": round(
            (times[(len(times) - 1) // 2] + times[len(times) // 2]) / 2, 3
        ),
        "p95Ms": times[math.ceil(len(times) * 0.95) - 1],
        "trials": trials,
    }


def measure(root, runs):
    index = root / "index"
    ref = build_map(SAMPLE / "Project.ml", index, BLOCK)
    local = str(SAMPLE / MOVIE)
    config = root / "alias.conf"
    config.write_text(f"[sample]\ntype=alias\nremote={SAMPLE.parent}\n")

    def project(name):
        return Drive(
            Vault(root / name),
            "sample",
            SAMPLE.name,
            index,
            ref["mapSha256"],
            4 * BLOCK,
        )

    def offline():
        return patch.dict(os.environ, {"RCLONE_CONFIG": str(root / "empty.conf")})

    trials = {"local": [], "cold": [], "repeat": [], "warm": []}
    versions = {
        name: run(name, flag).decode().splitlines()[0]
        for name, flag in (
            ("melt", "-version"),
            ("ffmpeg", "-version"),
            ("rclone", "version"),
        )
    }
    with patch.dict(
        os.environ, {"RCLONE_CONFIG": str(config), "NO_PROXY": "127.0.0.1"}
    ):
        for i in range(runs + 1):
            at = 0 if i == 0 else ((i * 37) % 132 + 1) / 24
            digest, elapsed = frame(local, at)
            trials["local"].append({"atSeconds": at, "ms": elapsed})
            with project(f"read-{i}") as drive:
                for label in ("cold", "repeat", "warm"):
                    extra = 0
                    if label == "warm":
                        previous = drive.status()["remoteBytes"]
                        drive.preload(MOVIE)
                        extra = drive.status()["remoteBytes"] - previous
                    before = drive.status()
                    # Drain closed HTTP requests before attributing any trailing fetches.
                    with bridge(drive) as url:
                        remote, elapsed = frame(url + MOVIE, at)
                    require(remote == digest, "Seek frame differed")
                    status = drive.status()
                    reads = status["remoteReads"] - before["remoteReads"]
                    require(label != "warm" or reads == 0, "Unexpected warm fetch")
                    trials[label].append(
                        {
                            "atSeconds": at,
                            "ms": elapsed,
                            "preloadBytes": extra,
                            "remoteReads": reads,
                            "remoteBytes": status["remoteBytes"]
                            - before["remoteBytes"],
                            "hits": status["hits"] - before["hits"],
                        }
                    )
        reference = edit(local, root / "local.mkv")
        with project("timeline") as drive, bridge(drive) as url:
            cold = edit(url + MOVIE, root / "cold.mkv")
        cold_status = drive.status()
        # Reopen a persistent cache without any working remote.
        with offline(), project("timeline") as drive, bridge(drive) as url:
            warm = edit(url + MOVIE, root / "offline.mkv")
        warm_status = drive.status()
        require(
            cold == warm == reference and warm_status["remoteReads"] == 0,
            "Rendered timeline differs",
        )
    return {
        "versions": versions,
        "map": ref,
        "mediaBytes": Path(local).stat().st_size,
        "setup": "Linux, rclone local alias, loopback, 64 KiB blocks, 256 KiB cache, no prefetch. Each FFmpeg trial launches a new process. OS page cache retained. Repeat is immediate. Warm explicitly fills remaining blocks before timing.",
        "firstFrame": {name: rows[0] for name, rows in trials.items()},
        "seeks": {name: summarize(rows[1:]) for name, rows in trials.items()},
        "edit": {
            "cutsInclusive": CUTS,
            "output": reference,
            "matched": ["local", "cold", "reopenedOffline"],
            "cold": cold_status,
            "reopenedOffline": warm_status,
        },
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runs", type=int, default=20)
    opts = parser.parse_args()
    require(1 <= opts.runs <= 100, "Use 1 to 100 seeks")
    with tempfile.TemporaryDirectory() as tmp:
        print(json.dumps(measure(Path(tmp), opts.runs), indent=2))
