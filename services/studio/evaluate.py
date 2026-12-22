"""Local moment retrieval evaluation. Keep the answer key separate from the search index."""

import argparse
import json
import math
import os
import subprocess
import tempfile
from pathlib import Path
from time import perf_counter_ns

import media
import timing
from store import HERE, Vault, require


def score(hits, expected):
    """Rank distinct moments. Missing ranks count as misses."""
    top = list(dict.fromkeys(hits))[:5]
    good = [rank for rank, hit in enumerate(top, 1) if hit in expected]
    return {
        "returned": len(top),
        "relevant": len(expected),
        "matches": len(good),
        "precisionAt5": len(good) / 5,
        "recallAt5": len(good) / len(expected),
        "firstRelevantRank": good[0] if good else None,
    }


def retrieve(v, rev, case, paths):
    if "query" in case:
        found = media.search(v, rev, case["query"], fields=["fid", "start_ms"])
        return [
            (r["fid"], r["start_ms"])
            for r in found
            if r["start_ms"] is not None and r["fid"] in paths
        ]
    reference = case["reference"]
    ranked = media.similar(v, rev, paths[reference], case["at_ms"] / 1000, limit=1000)
    return [
        (r["file"], r["start_ms"])
        for r in ranked
        if r["file"] != reference and r["file"] in paths
    ]


def percentile(values, p):
    return round(sorted(values)[math.ceil(p * len(values)) - 1], 3)


def evaluate(v, labels, runs):
    require(type(runs) is int and 1 <= runs <= 1000, "Use 1 to 1000 repetitions")
    rev = labels["revision"]
    v.check(rev)
    folder = v.folder(rev)
    with v.connect() as db:
        paths = {
            r["fid"]: folder / r["path"]
            for r in db.execute("SELECT fid,path,info FROM assets WHERE rev=?", (rev,))
            if json.loads(r["info"]).get("timeline")
            and json.loads(r["info"]).get("render")
        }
    cases = labels["queries"]
    require(isinstance(cases, list) and cases, "Supply labelled queries")
    results = []
    times = {}
    for index, case in enumerate(cases):
        require(
            ("query" in case) != ("reference" in case), "Choose one retrieval method"
        )
        if "query" in case:
            method = "text"
            require(
                isinstance(case["query"], str) and case["query"].strip(),
                "Use nonempty text",
            )
        else:
            method = "visual"
            require(
                case["reference"] in paths, "Reference must be indexed in this revision"
            )
            require(
                type(case["at_ms"]) is int and case["at_ms"] >= 0,
                "Invalid reference time",
            )
        gold = set()
        for entry in case["relevant"]:
            key = (entry["file"], entry["start_ms"])
            require(
                key[0] in paths and key[0] != case.get("reference") and key not in gold,
                "Unknown, duplicate or self-labelled moment",
            )
            timing.locate(v, rev, *key)
            gold.add(key)
        require(gold, "Each query needs a relevant moment")
        # One untimed warm-up. Include reference decoding and exclude answer checking.
        hits = retrieve(v, rev, case, paths)
        metrics = score(hits, gold)
        elapsed = []
        for _ in range(runs):
            start = perf_counter_ns()
            sample = retrieve(v, rev, case, paths)
            elapsed.append((perf_counter_ns() - start) / 1e6)
            require(sample == hits, "Results changed during measurement")
        times.setdefault(method, []).extend(elapsed)
        top = list(dict.fromkeys(hits))[:5]
        seeks = [timing.locate(v, rev, *hit) for hit in top]
        results.append(
            {
                "case": index + 1,
                "method": method,
                **metrics,
                "mappedMoments": len(seeks),
                "p95Ms": percentile(elapsed, 0.95),
            }
        )
    grouped = {}
    for method, measurements in times.items():
        group = [case for case in results if case["method"] == method]
        grouped[method] = {
            "queries": len(group),
            "samples": len(measurements),
            "meanPrecisionAt5": round(
                sum(x["precisionAt5"] for x in group) / len(group), 4
            ),
            "p50Ms": percentile(measurements, 0.5),
            "p95Ms": percentile(measurements, 0.95),
        }
    return {
        "videos": len(paths),
        "repetitions": runs,
        "methods": grouped,
        "cases": results,
    }


def synthetic(root):
    """Eight simple clips with known cuts. The final clip is a held-out colour reference."""
    engine = Path(
        os.environ.get("KEHPT_BIN", HERE.parents[1] / "target/debug/kehpt")
    ).resolve()
    files = []
    for i in range(8):
        name = f"clip{i}.mp4"
        files.append({"path": name, "role": "original"})
        first = "skyblue" if i != 6 else "yellow"
        second = "midnightblue" if i in (0, 2, 3, 4, 5, 7) else "maroon"
        subprocess.run(
            [
                "ffmpeg",
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                f"color={first}:size=160x96:d=1:r=10",
                "-f",
                "lavfi",
                "-i",
                f"color={second}:size=160x96:d=1:r=10",
                "-filter_complex",
                "[0:v][1:v]concat=n=2:v=1:a=0[v]",
                "-map",
                "[v]",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                root / name,
            ],
            check=True,
        )
    (root / "job.json").write_text(json.dumps({"purpose": "archive", "files": files}))
    subprocess.run(
        [engine, "oml", "export", "job.json", "package"],
        cwd=root,
        check=True,
        capture_output=True,
    )
    v = Vault(root / "workspace")
    rev = v.publish(root / "package/Project.ml")["revision"]
    report = media.index(v, rev)
    require(not report["failed"], "Indexing the synthetic fixture failed")
    with v.connect() as db:
        ids = [
            r[0]
            for r in db.execute(
                "SELECT fid FROM assets WHERE rev=? ORDER BY path", (rev,)
            )
        ]
    sea = (0, 2, 3, 4, 5)
    for i, fid in enumerate(ids[:7]):
        tags = root / "tags.json"
        tags.write_text(
            json.dumps(
                {
                    "segments": [
                        {
                            "kind": "speech",
                            "start": 0.2,
                            "end": 0.8,
                            "text": "Morning flight" if i < 6 else "Evening flight",
                        },
                        {
                            "kind": "caption",
                            "start": 1.2,
                            "end": 1.8,
                            "text": "At sea" if i in sea else "New season",
                        },
                    ]
                }
            )
        )
        media.annotate(v, rev, fid, tags)

    def relevant(indices, ms):
        return [{"file": ids[i], "start_ms": ms} for i in indices]

    return v, {
        "revision": rev,
        "queries": [
            {"query": "morning", "relevant": relevant(range(6), 200)},
            {"query": "sea", "relevant": relevant(sea, 1200)},
            {"reference": ids[7], "at_ms": 500, "relevant": relevant(range(6), 0)},
            {"reference": ids[7], "at_ms": 1500, "relevant": relevant(sea, 1000)},
        ],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--synthetic", action="store_true")
    group.add_argument("--vault", type=Path)
    parser.add_argument("--labels", type=Path)
    parser.add_argument("--runs", type=int, default=10)
    args = parser.parse_args()
    if args.synthetic:
        if args.labels:
            parser.error("Use --labels with --vault")
        with tempfile.TemporaryDirectory() as tmp:
            v, labels = synthetic(Path(tmp))
            result = evaluate(v, labels, args.runs)
            result["dataset"] = "Synthetic two-shot clips, controlled CPU test"
    else:
        if not args.labels or not (args.vault / "workspace.sqlite3").is_file():
            parser.error("Provide an existing workspace and --labels")
        result = evaluate(
            Vault(args.vault), json.loads(args.labels.read_text()), args.runs
        )
        result["dataset"] = "Operator-provided labels"
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
