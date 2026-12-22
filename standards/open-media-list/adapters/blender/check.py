"""Exercise native .ml handover for a newly authored Blender VSE project."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import wave

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
EXAMPLE = ROOT / "examples/complete/data"
MEDIA = {
    "A/C0001.MP4": "5106227382dbba5ebc125d9e62496d8310b5109e7c8aaf57fbbd383b3d0c54e5",
    "B/C0001.MP4": "88b4d9fd39b093b4b445c268d37ec3890f3bf15a0e0e4d0d3f3c1a40552c573c",
    "B/C0001.XML": "2ed73aeabe32b5ab573b2015c0d7467ced13ff427514dcda234d78320375acd7",
    "sound/tone.wav": "29064efa631f7dcaa1e429ecb662939c8528d85e5c066205b80bcf021e393adc",
}
EDIT = "cut.blend"


def check(condition, message):
    if not condition:
        raise RuntimeError(message)


def run(work, *args, expected_code=0):
    command = subprocess.run(args, cwd=work, stdout=subprocess.PIPE,
                             stderr=subprocess.STDOUT, text=True, timeout=120)
    if command.returncode != expected_code:
        raise RuntimeError(f"{args[0]} failed ({command.returncode})\n{command.stdout}")
    return command.stdout


def blender(mode, project, output):
    output.mkdir()
    run(output, "blender", "--background", "--factory-startup", "--disable-autoexec",
        "--python-exit-code", "1", *([project] if mode in ("inspect", "discover") else []),
        "--python", HERE / "scene.py", "--", mode, project, output)


def pcm(path):
    with wave.open(str(path), "rb") as audio:
        check((audio.getframerate(), audio.getnchannels(), audio.getsampwidth()) == (48000, 1, 2),
              "Expected 48 kHz mono 16-bit PCM")
        return audio.readframes(audio.getnframes())


def inspect(project, output):
    blender("inspect", project, output)
    report = json.loads((output / "check.json").read_text())
    check(len(report["frames"]) == 24 and len(set(report["frames"])) > 1, "Expected moving image")
    mixed = pcm(output / "audio.wav")
    original = pcm(project.parent / "sound/tone.wav")
    check(len(original) == 96000 and any(original) and mixed[:96000] == original,
          "Mixdown does not reproduce the source tone over the 24-frame timeline")
    report.update(mixSamples=len(mixed) // 2, mixSha256=sha256(mixed).hexdigest())
    return report


def author_and_scan(source, work, gap=False):
    stem = "overlay" if gap else "cut"
    edit = source / (stem + ".blend")
    blender("author-gap" if gap else "author", edit, work / ("author-" + stem))
    output = work / ("scan-" + stem)
    blender("discover", edit, output)
    path = output / "report.json"
    report = json.loads(path.read_text())
    # These fixture expectations never feed the exporter. Only the scan report does.
    expected = ["A/C0001.MP4" if gap else "B/C0001.MP4", "sound/tone.wav"]
    check(report["sha256"] == sha256(edit.read_bytes()).hexdigest(), "Scan digest mismatch")
    check(report["refs"] == expected, "Wrong strip references discovered")
    issues = ["Unsupported strip COLOR on channel 3"] if gap else []
    check(report["issues"] == issues, "Unexpected discovery gaps")
    return edit, path, report


def export(work, edit, output, report, *options, expected_code=0):
    return run(work, sys.executable, "-B", ROOT / "tools/discover.py", edit, output,
               "--blender-report", report, *options, expected_code=expected_code)


def test_gap(work, source, snapshots):
    edit, report_path, report = author_and_scan(source, work, gap=True)
    output = snapshots / "partial"
    export(work, edit, output, report_path, expected_code=2)
    offline = output / "offline/Project.ml"
    plan = json.loads(run(work, sys.executable, "-B", ROOT / "tools/oml.py", "plan", offline, expected_code=2))
    check(not plan["declaredCoverageComplete"] and "Blender scanner reported gap 1" in plan["unresolved"],
          "Discovery gap lost in package")
    refused = work / "refused"
    failure = run(work, sys.executable, "-B", ROOT / "tools/oml.py", "recover", offline,
                  "--store", f"shelf={output / 'complete/data'}", "--out", refused,
                  "--select", "data/" + edit.name, expected_code=1)
    check("INCOMPLETE" in failure and not refused.exists(), "Partial edit should not be recovered")
    return report_path, report["issues"]


def handover(work):
    recovered = work / "recovered"
    with TemporaryDirectory(dir=work) as snapshots:
        package = Path(snapshots) / "packages"
        with TemporaryDirectory(dir=work) as source:
            source = Path(source)
            for path, digest in MEDIA.items():
                data = (EXAMPLE / path).read_bytes()
                check(sha256(data).hexdigest() == digest, "Unexpected test media: " + path)
                (source / path).parent.mkdir(exist_ok=True)
                (source / path).write_bytes(data)
            gap_path, gap_issues = test_gap(work, source, Path(snapshots))
            edit, report_path, report = author_and_scan(source, work)
            before = inspect(edit, work / "before")
            expected = {k: v for k, v in MEDIA.items() if not k.startswith("A/")}
            expected[EDIT] = report["sha256"]
            stale = work / "wrong-report"
            failure = export(work, edit, stale, gap_path, expected_code=1)
            check("REPORT" in failure and not stale.exists(), "Report for different edit was accepted")
            export(work, edit, package, report_path, "--paired-xml")
            plan = json.loads(run(work, sys.executable, "-B", ROOT / "tools/oml.py",
                                  "plan", package / "offline/Project.ml"))
            discovered = plan["edits"][0]
            check(plan["declaredCoverageComplete"] and discovered["discovery"] in ("scan", "mixed")
                  and discovered["method"], "Missing discovery method or incomplete result")
            check({f["localPath"] for f in plan["files"]} == {"data/" + p for p in expected},
                  "Unexpected files in package")

        check(not source.exists(), "Authoring folder still present")
        command = [sys.executable, "-B", ROOT / "tools/oml.py", "recover",
                   package / "offline/Project.ml", "--select", "data/" + EDIT]
        shelf = package / "complete/data"
        wrong = Path(snapshots) / "wrong"
        # Duplicate the three required shelf files but substitute card A's movie at B's path.
        for path in expected.keys() - {EDIT}:
            (wrong / path).parent.mkdir(parents=True, exist_ok=True)
            src = EXAMPLE / "A/C0001.MP4" if path == "B/C0001.MP4" else shelf / path
            (wrong / path).write_bytes(src.read_bytes())
        failure = json.loads(run(work, *command, "--store", f"shelf={wrong}", "--out", recovered,
                                 expected_code=1))
        check("MISMATCH: data/B/C0001.MP4" in failure["error"] and not recovered.exists(),
              "Incorrect card must fail without publishing a recovery directory")
        receipt = json.loads(run(work, *command, "--store", f"shelf={shelf}", "--out", recovered))
        stores = {r["path"]: r["store"] for r in receipt["verified"]}
        check(stores == {"data/" + p: "package" if p == EDIT else "shelf" for p in expected},
              "Unexpected media selection or copy source")

    check(not package.exists(), "Snapshots still present")
    data = recovered / "data"
    actual = {p.relative_to(data).as_posix(): sha256(p.read_bytes()).hexdigest()
              for p in recovered.rglob("*") if p.is_file()}
    check(actual == expected, "Restored bytes or paths differ")
    after = inspect(data / EDIT, work / "after")
    check(before == after, "Frame pixels, audio or paths differ after reopening")
    frames = after.pop("frames")
    return dict(status="pass", **after, refs=report["refs"], issues=report["issues"],
                discovery=discovered, gapIssues=gap_issues, partialRecoveryRejected=True,
                staleReportRejected=True, recovered=stores, framesCompared=len(frames),
                frameSequenceSha256=sha256("".join(frames).encode("ascii")).hexdigest(),
                sourcePcmSamplesMatched=48000, unusedCardExcluded=True, wrongCardRejected=True)


if __name__ == "__main__":
    if len(sys.argv) != 1:
        raise SystemExit("Usage: python adapters/blender/check.py")
    with TemporaryDirectory(prefix="oml-blender-") as folder:
        print(json.dumps(handover(Path(folder).resolve()), indent=2))
