"""Local proxy generation and operator-only time-based search. No upload or model download."""

import csv
import json
import re
import shutil
import subprocess
import tempfile
from pathlib import Path

from store import audit, require, sha, syncdir

VIDEO = {".mp4", ".mov", ".mxf", ".mkv", ".webm", ".avi", ".m4v"}
STILLS = {".jpeg", ".jpg", ".png", ".tif", ".tiff", ".webp"}
SCENE = re.compile(r"pts_time:([0-9.]+)")


def tool(*cmd):
    return subprocess.run(cmd, capture_output=True, check=True, timeout=3600).stdout


def render(vault, rev, row):
    source = vault.folder(rev) / row["path"]
    suffix = source.suffix.lower()
    require(suffix in STILLS | VIDEO, "Unsupported preview type")
    options = ["-protocol_whitelist", "file,pipe", "-i", str(source)]
    probe = json.loads(
        tool(
            "ffprobe",
            "-v",
            "error",
            "-of",
            "json",
            "-show_streams",
            "-show_format",
            *options,
        )
    )
    video = next(
        stream for stream in probe["streams"] if stream["codec_type"] == "video"
    )
    info = {
        k: video.get(k)
        for k in (
            "codec_name",
            "width",
            "height",
            "time_base",
            "avg_frame_rate",
            "start_time",
        )
    }
    info["duration"] = probe["format"].get("duration")
    info["timecode"] = video.get("tags", {}).get(
        "timecode", probe["format"].get("tags", {}).get("timecode")
    )
    if shutil.which("exiftool"):
        tags = json.loads(
            tool(
                "exiftool",
                "-json",
                "-G1",
                "-EXIF:All",
                "-XMP:All",
                "-IPTC:All",
                str(source),
            )
        )[0]
        tags.pop("SourceFile", None)
        info["embedded"] = tags  # local, never exposed in the guest response
    recipe = "web-960-v1"
    key = sha((row["digest"] + recipe + suffix).encode())
    dest = vault.root / "renders" / key
    info.update(render=key, recipe=recipe, mode="video" if suffix in VIDEO else "photo")
    ff = [
        "ffmpeg",
        "-nostdin",
        "-v",
        "error",
        *options,
        "-map_metadata",
        "-1",
        "-map_chapters",
        "-1",
    ]
    if not dest.exists():
        with tempfile.TemporaryDirectory(dir=dest.parent) as tmp:
            stage = Path(tmp) / "build"
            stage.mkdir()
            tool(
                *ff,
                "-vf",
                "scale=min(960\\,iw):-2",
                "-frames:v",
                "1",
                str(stage / "poster.jpg"),
            )
            if suffix in VIDEO:
                tool(
                    *ff,
                    "-map",
                    "0:v:0",
                    "-map",
                    "0:a:0?",
                    "-vf",
                    "scale=min(960\\,iw):-2,pad=ceil(iw/2)*2:ceil(ih/2)*2",
                    "-fps_mode",
                    "vfr",
                    "-pix_fmt",
                    "yuv420p",
                    "-c:v",
                    "libx264",
                    "-preset",
                    "veryfast",
                    "-crf",
                    "23",
                    "-c:a",
                    "aac",
                    "-movflags",
                    "+faststart",
                    str(stage / "proxy.mp4"),
                )
                if any(s["codec_type"] == "audio" for s in probe["streams"]):
                    tool(
                        *ff,
                        "-filter_complex",
                        "[0:a:0]showwavespic=s=960x100:colors=0x59c9ae",
                        "-frames:v",
                        "1",
                        str(stage / "wave.png"),
                    )
                output = tool(
                    *ff,
                    "-vf",
                    "select='gt(scene,0.32)',metadata=print:file=-",
                    "-an",
                    "-f",
                    "null",
                    "-",
                )
                (stage / "cuts.json").write_text(
                    json.dumps(
                        sorted(
                            {
                                0,
                                *[
                                    round(float(x) * 1000)
                                    for x in SCENE.findall(output.decode())
                                ],
                            }
                        )
                    )
                )
            stage.rename(dest)
            syncdir(dest.parent)
    spans = []
    if suffix in VIDEO:
        starts = json.loads((dest / "cuts.json").read_text())
        stop = round(float(info["duration"] or 0) * 1000)
        for n, start in enumerate(starts):
            end = starts[n + 1] if n + 1 < len(starts) else max(stop, start)
            spans.append((rev, row["fid"], start, end, "shot", f"Shot {n + 1}"))
    info["waveform"] = (dest / "wave.png").exists()
    # Bound decoding work for long cuts. Full shot boundaries remain searchable.
    samples = []
    points = [s[2] for s in spans[:120]] if spans else [0]
    for ms in points:
        sample = visual_samples(source, ms / 1000)
        samples.append({"start_ms": ms, "rgb": sample.hex()})
    info["samples"] = samples
    info["visual_sample_limit"] = 120
    return info, spans


def index(vault, rev):
    with vault.exclusive(), vault.connect() as db:
        vault.check(rev)
        count = 0
        for row in db.execute("SELECT * FROM assets WHERE rev=?", (rev,)).fetchall():
            if Path(row["path"]).suffix.lower() not in VIDEO | STILLS:
                continue
            info, spans = render(vault, rev, row)
            old = json.loads(row["info"])
            if "custom" in old:
                info["custom"] = old["custom"]
            db.execute(
                "UPDATE assets SET info=? WHERE rev=? AND fid=?",
                (json.dumps(info), rev, row["fid"]),
            )
            db.execute(
                "DELETE FROM spans WHERE rev=? AND fid=? AND kind='shot'",
                (rev, row["fid"]),
            )
            db.executemany("INSERT INTO spans VALUES(?,?,?,?,?,?)", spans)
            count += 1
        audit(db, "operator", "indexed", {"revision": rev, "assets": count})
        return {"indexed": count}


def annotate(vault, rev, fid, file):
    """Accept explicit local metadata and timestamped transcript/tag records."""
    data = json.loads(Path(file).read_text())
    custom = data.get("custom", {})
    require(
        isinstance(custom, dict)
        and all(type(v) in (int, str, bool, float) for v in custom.values()),
        "Use typed scalar fields",
    )
    with vault.connect() as db:
        row = db.execute(
            "SELECT info FROM assets WHERE rev=? AND fid=?", (rev, fid)
        ).fetchone()
        require(row, "Unknown file")
        info = json.loads(row["info"])
        info["custom"] = custom
        db.execute(
            "UPDATE assets SET info=? WHERE rev=? AND fid=?",
            (json.dumps(info), rev, fid),
        )
        db.execute(
            "DELETE FROM spans WHERE rev=? AND fid=? AND kind!='shot'", (rev, fid)
        )
        for s in data.get("segments", []):
            start, end = round(s["start"] * 1000), round(s["end"] * 1000)
            kind = s.get("kind", "speech")
            require(
                kind in ("speech", "caption", "tag")
                and 0 <= start <= end
                and isinstance(s["text"], str),
                "Invalid span",
            )
            db.execute(
                "INSERT INTO spans VALUES(?,?,?,?,?,?)",
                (rev, fid, start, end, kind, s["text"]),
            )
    return {"updated": fid}


def search(vault, rev, query="", save=None, view=None, fields=None, output=None):
    with vault.connect() as db:
        if view:
            saved = db.execute("SELECT * FROM views WHERE name=?", (view,)).fetchone()
            require(saved, "Unknown view")
            query, fields = saved["query"], json.loads(saved["fields"])
        fields = fields or ["fid", "name", "kind", "start_ms", "end_ms", "body"]
        if save:
            db.execute(
                "INSERT OR REPLACE INTO views VALUES(?,?,?)",
                (save, query, json.dumps(fields)),
            )
        found = []
        for r in db.execute("SELECT * FROM assets WHERE rev=? ORDER BY path", (rev,)):
            info = json.loads(r["info"])
            base = {**info, **dict(r)}
            base.update({"custom." + k: v for k, v in info.get("custom", {}).items()})
            searchable = {
                key: value
                for key, value in info.items()
                if key not in ("render", "samples")
            }
            if (
                query.casefold()
                in (
                    r["name"] + " " + json.dumps(searchable, ensure_ascii=False)
                ).casefold()
            ):
                found.append({**base, "kind": "file"})
            for span in db.execute(
                "SELECT * FROM spans WHERE rev=? AND fid=? ORDER BY start_ms",
                (rev, r["fid"]),
            ):
                if query.casefold() in span["body"].casefold():
                    found.append({**base, **dict(span)})
        results = [{k: r.get(k) for k in fields} for r in found]
    if output:
        write_csv(output, fields, results)
    return results


def write_csv(path, fields, rows):
    def safe(val):
        return (
            "'" + val
            if isinstance(val, str) and val.lstrip().startswith(("=", "+", "-", "@"))
            else val
        )

    with Path(path).open("x", newline="", encoding="utf-8") as stream:
        writer = csv.writer(stream)
        writer.writerow([safe(k) for k in fields])
        for item in rows:
            writer.writerow([safe(item.get(k)) for k in fields])


def visual_samples(source, seconds):
    """Seek the operator's local input, compare 8x8 RGB averages without a model."""
    raw = tool(
        "ffmpeg",
        "-nostdin",
        "-v",
        "error",
        "-protocol_whitelist",
        "file,pipe",
        "-ss",
        str(seconds),
        "-i",
        str(source),
        "-vf",
        "scale=8:8:flags=area",
        "-frames:v",
        "1",
        "-pix_fmt",
        "rgb24",
        "-f",
        "rawvideo",
        "-",
    )
    require(len(raw) == 192, "Cannot read a frame at that time")
    return raw


def similar(vault, rev, reference, at=0, limit=10):
    require(0 <= at and 1 <= limit <= 1000, "Invalid reference time or result limit")
    sample = visual_samples(Path(reference).resolve(strict=True), at)
    ranked = []
    with vault.connect() as db:
        for r in db.execute("SELECT fid,info FROM assets WHERE rev=?", (rev,)):
            for point in json.loads(r["info"]).get("samples", []):
                distance = sum(
                    (x - y) ** 2
                    for x, y in zip(sample, bytes.fromhex(point["rgb"]), strict=True)
                )
                ranked.append(
                    {
                        "file": r["fid"],
                        "start_ms": point["start_ms"],
                        "squared_rgb_distance": distance,
                    }
                )
    return sorted(
        ranked,
        key=lambda hit: (hit["squared_rgb_distance"], hit["file"], hit["start_ms"]),
    )[:limit]
