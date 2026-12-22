"""Local proxy generation and operator-only time-based search. No upload or model download."""

import csv
import json
import re
import shutil
import subprocess
import tempfile
from pathlib import Path

import catalogue
import tagging
import timing
from store import audit, require, sha, syncdir

VIDEO = {".mp4", ".mov", ".mxf", ".mkv", ".webm", ".avi", ".m4v"}
STILLS = {".jpeg", ".jpg", ".png", ".tif", ".tiff", ".webp"}
SCENE = re.compile(r"pts_time:([0-9.]+)")


def tool(*cmd):
    return subprocess.run(cmd, capture_output=True, check=True, timeout=3600).stdout


def cached(dest, key, expected):
    if dest.is_symlink() or not dest.is_dir():
        return None
    try:
        record = dest / "complete.json"
        if record.is_symlink() or not record.is_file():
            return None
        data = json.loads(record.read_text())
        checksum = data.pop("checksum", None)
        if checksum != sha(json.dumps(data, sort_keys=True).encode()):
            return None
        hashes = data["artifacts"]
        if data["key"] != key or set(hashes) != expected:
            return None
        if "frames.bin" in expected and not isinstance(data.get("timeline"), dict):
            return None
        if all(timing.digest(dest / name) == hashes[name] for name in expected):
            return data
    except (OSError, ValueError, KeyError, TypeError, AttributeError):
        pass
    return None


def render(vault, rev, row):
    source = vault.folder(rev) / row["path"]
    suffix = source.suffix.lower()
    require(suffix in STILLS | VIDEO, "Unsupported preview type")
    options = ["-protocol_whitelist", "file,pipe", "-i", str(source)]
    probe = timing.probe(source)
    video = timing.stream(probe, "video")
    require(
        video and not video.get("disposition", {}).get("attached_pic"),
        "Expected a playable video or photograph",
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
    info["stream_timecode"] = video.get("tags", {}).get("timecode")
    info["format_timecode"] = probe["format"].get("tags", {}).get("timecode")
    info["timecode"] = info["stream_timecode"] or info["format_timecode"]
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
    recipe = "web-960-v2-pts"
    key = sha((row["digest"] + recipe + suffix).encode())
    dest = vault.root / "renders" / key
    info.update(render=key, recipe=recipe, mode="video" if suffix in VIDEO else "photo")
    ff = [
        "ffmpeg",
        "-nostdin",
        "-v",
        "error",
        "-xerror",
        *options,
        "-map_metadata:s",
        "-1",
        "-map_metadata",
        "-1",
        "-map_chapters",
        "-1",
    ]
    expected = {"poster.jpg"}
    if suffix in VIDEO:
        expected.update(("proxy.mp4", "frames.bin", "cuts.json"))
        if timing.stream(probe, "audio"):
            expected.add("wave.png")
    receipt = cached(dest, key, expected)
    reused = receipt is not None
    if not reused:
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
            receipt = {"key": key, "source": row["digest"], "recipe": recipe}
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
                    "passthrough",
                    "-enc_time_base:v",
                    video["time_base"],
                    "-pix_fmt",
                    "yuv420p",
                    "-c:v",
                    "libx264",
                    # Keep the last VFR presentation timestamp inside the MP4 duration.
                    "-bf",
                    "0",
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
                receipt["timeline"] = timing.build(source, probe, stage)
                if timing.stream(probe, "audio"):
                    tool(
                        *ff,
                        "-filter_complex",
                        "[0:a:0]showwavespic=s=960x100:colors=0x59c9ae",
                        "-frames:v",
                        "1",
                        str(stage / "wave.png"),
                    )
                output = tool(
                    "ffmpeg",
                    "-nostdin",
                    "-v",
                    "error",
                    "-copyts",
                    "-i",
                    str(stage / "proxy.mp4"),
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
            receipt["artifacts"] = {
                name: timing.digest(stage / name) for name in sorted(expected)
            }
            receipt["checksum"] = sha(json.dumps(receipt, sort_keys=True).encode())
            (stage / "complete.json").write_text(json.dumps(receipt, sort_keys=True))
            if dest.exists() or dest.is_symlink():
                # The old cache is disposable. Never overlay a partial render.
                dest.rename(Path(tmp) / "invalid")
            stage.rename(dest)
            syncdir(dest.parent)
    info["artifacts"] = receipt["artifacts"]
    spans = []
    if suffix in VIDEO:
        info["timeline"] = receipt["timeline"]
        info["duration"] = receipt["timeline"]["duration"]
        starts = json.loads((dest / "cuts.json").read_text())
        stop = round(float(info["duration"] or 0) * 1000)
        for n, start in enumerate(starts):
            end = starts[n + 1] if n + 1 < len(starts) else max(stop, start)
            spans.append((rev, row["fid"], start, end, "shot", f"Shot {n + 1}"))
    info["waveform"] = "wave.png" in receipt["artifacts"]
    # Bound decoding work for long cuts. Full shot boundaries remain searchable.
    samples = []
    points = [s[2] for s in spans[:120]] if spans else [0]
    for ms in points:
        sample = visual_samples(
            dest / "proxy.mp4" if suffix in VIDEO else source, ms / 1000
        )
        samples.append({"start_ms": ms, "rgb": sample.hex()})
    info["samples"] = samples
    info["visual_sample_limit"] = 120
    return info, spans, reused


def index(vault, rev):
    with vault.exclusive(), vault.connect() as db:
        vault.check(rev)
        count = 0
        reused = 0
        failed = []
        for row in db.execute(
            "SELECT * FROM assets WHERE rev=? ORDER BY path", (rev,)
        ).fetchall():
            if Path(row["path"]).suffix.lower() not in VIDEO | STILLS:
                continue
            try:
                info, spans, hit = render(vault, rev, row)
            except (
                subprocess.SubprocessError,
                ValueError,
                KeyError,
                ZeroDivisionError,
            ) as exc:
                if isinstance(exc, subprocess.CalledProcessError):
                    reason = (
                        f"{Path(exc.cmd[0]).name} failed with exit {exc.returncode}"
                    )
                else:
                    reason = (
                        str(exc) if isinstance(exc, ValueError) else type(exc).__name__
                    )
                failure = {"file": row["fid"], "reason": reason}
                failed.append(failure)
                audit(db, "operator", "index-failed", {"revision": rev, **failure})
                db.commit()
                continue
            reused += int(hit)
            old = json.loads(row["info"])
            for key in ("custom", "overrides", "sharing"):
                if key in old:
                    info[key] = old[key]
            catalogue.refresh(rev, row["fid"], info)
            # A permission does not survive a different frame map.
            db.execute(
                """DELETE FROM video_consent WHERE rev=? AND fid=? AND
                         (digest<>? OR frame_map<>?)""",
                (
                    rev,
                    row["fid"],
                    row["digest"],
                    info["artifacts"].get("frames.bin", ""),
                ),
            )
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
            # Keep completed siblings usable if a later decoder fails or indexing stops.
            db.commit()
        result = {"indexed": count, "reused": reused, "failed": failed}
        audit(db, "operator", "indexed", {"revision": rev, **result})
        return result


def annotate(vault, rev, fid, file):
    """Accept explicit local metadata and timestamped transcript/tag records."""
    data = json.loads(Path(file).read_text())
    require(isinstance(data, dict), "Use a metadata object")
    overrides = catalogue.overrides(data.get("metadata", {}))
    custom = data.get("custom", {})
    require(
        isinstance(custom, dict) and all(catalogue.scalar(v) for v in custom.values()),
        "Use typed scalar fields",
    )
    with vault.exclusive(), vault.connect() as db:
        row = db.execute(
            "SELECT info,digest FROM assets WHERE rev=? AND fid=?", (rev, fid)
        ).fetchone()
        require(row, "Unknown file")
        info = json.loads(row["info"])
        info["custom"] = custom
        info["overrides"] = overrides
        catalogue.refresh(rev, fid, info)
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
        tagging.prune(db, rev, fid, row["digest"])
    return {"updated": fid}


def search(
    vault,
    rev,
    query="",
    save=None,
    view=None,
    fields=None,
    output=None,
    *,
    shared=False,
):
    with vault.connect() as db:
        db.execute("BEGIN")
        if view:
            saved = db.execute("SELECT * FROM views WHERE name=?", (view,)).fetchone()
            require(saved, "Unknown view")
            query, stored = saved["query"], json.loads(saved["fields"])
            if isinstance(stored, dict):
                require(stored.get("mode") == "shared", "Unknown view format")
                fields = stored["columns"]
                shared = True
            else:
                require(not shared, "Create a separate shared view")
                fields = stored
        if shared:
            requested = fields
            fields, results = catalogue.shared_rows(db, rev, query, fields)
            if save and fields == ["fid"] and requested != ["fid"]:
                raise ValueError(
                    "Approve the requested columns before saving this shared view"
                )
        else:
            fields = fields or ["fid", "name", "kind", "start_ms", "end_ms", "body"]
            catalogue.check_fields(fields)
            results = local_rows(db, rev, query, fields)
        if save:
            previous = db.execute(
                "SELECT fields FROM views WHERE name=?", (save,)
            ).fetchone()
            require(
                not previous or isinstance(json.loads(previous[0]), dict) == shared,
                "Use a different name for a different view mode",
            )
            config = {"mode": "shared", "columns": fields} if shared else fields
            db.execute(
                "INSERT OR REPLACE INTO views VALUES(?,?,?)",
                (save, query, json.dumps(config)),
            )
    if output:
        write_csv(output, fields, results)
    return results


def local_rows(db, rev, query, fields):
    found = []
    partial = []
    term = query.casefold()
    whole = re.compile(r"(?<!\w)" + re.escape(term) + r"(?!\w)") if term else None

    def consider(body, row):
        body = body.casefold()
        if term in body:
            if whole and not whole.search(body):
                partial.append(row)
            else:
                found.append(row)

    for r in db.execute("SELECT * FROM assets WHERE rev=? ORDER BY path", (rev,)):
        info = json.loads(r["info"])
        base = {**info, **dict(r)}
        base.update(catalogue.columns(info))
        searchable = {
            key: value
            for key, value in info.items()
            if key not in ("render", "samples", "sharing", "artifacts")
        }
        consider(
            r["name"] + " " + json.dumps(searchable, ensure_ascii=False),
            {**base, "kind": "file"},
        )
        for span in db.execute(
            """SELECT * FROM spans WHERE rev=? AND fid=?
                UNION ALL SELECT rev,fid,start_ms,end_ms,'reviewed-tag' AS kind,label AS body
                FROM tag_reviews WHERE rev=? AND fid=? AND digest=? AND state='approved'
                ORDER BY start_ms,end_ms,kind,body""",
            (rev, r["fid"], rev, r["fid"], r["digest"]),
        ):
            consider(span["body"], {**base, **dict(span)})
    return [{k: r.get(k) for k in fields} for r in found + partial]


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
        *(["-ss", str(seconds)] if seconds else []),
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
