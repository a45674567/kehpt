"""Measure Develop input to observed pixels on a private Linux virtual display.

Use the matching packaged kehpt-desktop and engine. See docs/release-checklist.md.
Only the generated 64 MP negative is opened. No app installation is required.
"""

import argparse
import ctypes as c
import hashlib
import json
import math
import os
import statistics
import subprocess as sp
import sys
import tempfile
import threading
import time
from pathlib import Path

now = time.monotonic
FIXTURE = Path(__file__).resolve().parents[2] / "test_data/image/fixture.rs"
DIGEST = "1d9968bd8519bcffdcfd5a672dad079f4d2419eac351056625cf513b056732fe"


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def elapsed(start):
    return round(1000 * (now() - start), 3)


def percentile95(values):
    return sorted(values)[math.ceil(0.95 * len(values)) - 1]


def sha256(path):
    h = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def fixture(home):
    shoot = home / "shoot"
    shoot.mkdir()
    generator = home / "fixture"
    sp.run(["rustc", "--edition=2021", "-O", FIXTURE, "-o", generator], check=True)
    image = shoot / "test.dng"
    sp.run([generator, image, "--64mp"], check=True)
    digest = sha256(image)
    require(digest == DIGEST, "unexpected DNG fixture")
    versions = [
        {
            "id": name,
            "name": name,
            "settings": {"exposure": ev, "linear": {}},
            "star": 0,
            "flag": 0,
            "label": "",
            "keywords": [],
            "collections": [],
        }
        for name, ev in [("master", 0), ("alternate", -1.5)]
    ]
    (shoot / "test.dng.kehpt.json").write_text(
        json.dumps(
            {
                "format": "kehpt.photo/1",
                "source": digest,
                "versions": versions,
            }
        )
    )
    # A wide inspector allows 240 distinct pointer positions.
    config = home / ".kehpt"
    config.mkdir()
    (config / "workspace.json").write_text(
        json.dumps(
            {
                k: {
                    "widths": [222, 410],
                    "open": [k in ("library", "cull"), k != "library"],
                    "front": "Inspector" if k == "cull" else "Sources",
                }
                for k in ("library", "cull", "develop", "deliver")
            }
        )
    )
    return shoot


def bind(lib, name, result, *args):
    fn = getattr(lib, name)
    fn.restype, fn.argtypes = result, args
    return fn


def marker(cells):
    bits = sum(int(value > 127) << i for i, value in enumerate(cells))
    if bits & 255 == 0xA5 and bits >> 40 == 0x5A:
        return (bits >> 8) & 0xFFFFFFFF
    return None


class Screen:
    """Independent X connections for injection and scanline capture."""

    def __init__(self):
        x, xt = c.CDLL("libX11.so.6"), c.CDLL("libXtst.so.6")
        ptr, i, u = c.c_void_p, c.c_int, c.c_ulong
        require(x.XInitThreads(), "Xlib thread support unavailable")
        connect = bind(x, "XOpenDisplay", ptr, c.c_char_p)
        self.reader, self.sender = connect(None), connect(None)
        require(self.reader and self.sender, "cannot connect to Xvfb")
        self.root = bind(x, "XDefaultRootWindow", u, ptr)(self.reader)
        self.get = bind(x, "XGetImage", ptr, ptr, u, i, i, c.c_uint, c.c_uint, u, i)
        self.pixel = bind(x, "XGetPixel", u, ptr, i, i)
        self.destroy = bind(x, "XDestroyImage", i, ptr)
        self.flush = bind(x, "XFlush", i, ptr)
        self.motion = bind(xt, "XTestFakeMotionEvent", i, ptr, i, i, i, u)
        self.press = bind(xt, "XTestFakeButtonEvent", i, ptr, c.c_uint, i, u)

    def move(self, x, y=445):
        self.motion(self.sender, 0, x, y, 0)
        self.flush(self.sender)

    def button(self, down):
        self.press(self.sender, 1, down, 0)
        self.flush(self.sender)

    def sample(self):
        # One snapshot contains both the guard cells and the photograph.
        image = self.get(self.reader, self.root, 0, 330, 551, 1, -1, 2)
        require(image, "screen capture failed")
        try:
            frame = marker(
                self.pixel(image, 27 + 3 * bit, 0) & 255 for bit in range(48)
            )
            rgb = [
                self.pixel(image, x, 0) & 0xFFFFFF for x in (300, 365, 393, 500, 550)
            ]
            return frame, rgb
        finally:
            self.destroy(image)


def records(log, kind):
    return [
        dict(item.split("=", 1) for item in line.split()[1:] if "=" in item)
        for line in log.splitlines()
        if line.startswith(kind + " ")
    ]


def paints(log):
    return {int(row["frame"]): row for row in records(log, "paint")}


class PaintLog:
    """Consume each complete trace line once, even on a long sequence of edits."""

    def __init__(self, path):
        self.path = path
        self.offset = 0
        self.frames = {}

    def lookup(self, frame):
        if frame not in self.frames:
            with self.path.open("rb") as log:
                log.seek(self.offset)
                data = log.read()
            end = data.rfind(b"\n") + 1
            self.offset += end
            self.frames.update(paints(data[:end].decode(errors="replace")))
        return self.frames.get(frame)


def changed_frames(events):
    return [b for a, b in zip(events, events[1:]) if a["rgb"] != b["rgb"]]


def changes(events):
    return [e["ms"] for e in changed_frames(events)]


def first_change_timing(start, edit, frame):
    """Split one measured change at the desktop's input and paint markers."""
    if "mono_us" not in edit and "mono_us" not in frame:
        return None  # Packages predating the cross-process clock.
    require("mono_us" in edit and "mono_us" in frame, "partial monotonic trace")
    require(edit["revision"] == frame["revision"], "mismatched edit and frame")
    injected = int(start * 1_000_000)
    received, painted = int(edit["mono_us"]), int(frame["mono_us"])
    observed = injected + round(frame["ms"] * 1000)
    require(injected <= received <= painted <= observed, "unordered monotonic trace")
    return {
        "injected_mono_us": injected,
        "injection_to_edit_ms": (received - injected) / 1000,
        "edit_to_paint_ms": (painted - received) / 1000,
        "paint_to_sample_ms": (observed - painted) / 1000,
    }


def timing_summary(steps):
    timed = [s["timing"] for s in steps if s["timing"] is not None]
    if not timed:
        return None
    require(len(timed) == len(steps), "missing first-change intervals")
    summary = {}
    for key in ("injection_to_edit_ms", "edit_to_paint_ms", "paint_to_sample_ms"):
        values = [row[key] for row in timed]
        summary[key] = {
            "median": statistics.median(values),
            "p95": percentile95(values),
        }
    return summary


def sweep_stats(events, sent, up, log):
    frames = changed_frames(events)
    updates = [e["ms"] for e in frames]
    visible = [e for e in frames if e["ms"] <= 1000]
    bounds = [0, *(e["ms"] for e in visible), 1000]
    gaps = [b - a for a, b in zip(bounds, bounds[1:])]
    edits = {r["revision"] for r in records(log, "input") if r["kind"] == "edit"}
    exact = {r["revision"] for r in paints(log).values() if r["exact"] == "true"}
    observed = {e["revision"] for e in events[1:] if e["exact"] == "true"}
    return {
        "motions": len(sent),
        "last_send_ms": sent[-1],
        "release_ms": up,
        "on_time": sent[-1] <= 1000 and 1200 <= up <= 1220,
        "first_change_ms": updates[0] if updates else None,
        "edits": len(edits),
        "superseded": sum(
            r["revision"] in edits and r["reason"] == "superseded"
            for r in records(log, "unmatched")
        ),
        "without_exact_paint": len(edits - exact),
        "exact_paint_not_captured": len((edits & exact) - observed),
        "changed_before_release": any(ms < up for ms in updates),
        "changes_in_first_second": len(visible),
        "exact_changes_in_first_second": sum(
            e["exact"] == "true" and e["revision"] in edits for e in visible
        ),
        "worst_gap_ms": round(max(gaps), 3),
        "p95_gap_ms": round(percentile95(gaps), 3),
        "settle_ms": round(max(0, events[-1]["ms"] - up), 3),
    }


class Trial:
    def __init__(self, app, trace, edge):
        self.app, self.trace, self.edge = app, trace, edge
        self.screen = Screen()
        self.paints = PaintLog(trace)
        self.last = None

    def capture(self, start, events):
        frame, rgb = self.screen.sample()
        ms = elapsed(start)
        if frame is None or events and frame == events[-1]["frame"]:
            return
        paint = self.paints.lookup(frame)
        if paint:
            events.append(dict(paint, frame=frame, rgb=rgb, ms=ms))

    def wait(self, start, events, edge, version=0, timeout=30, released=False):
        while now() - start < timeout:
            require(self.app.poll() is None, "desktop exited during capture")
            self.capture(start, events)
            if len(events) > 1 or (events and self.last is None):
                last = events[-1]
                if (
                    last["exact"] == "true"
                    and int(last["edge"]) == edge
                    and int(last["version"]) == version
                ) and (
                    not released
                    or any(
                        r["frame"] == str(last["frame"])
                        for r in records(self.trace.read_text(), "settled")
                    )
                ):
                    self.last = last
                    return
            time.sleep(0.003)
        raise TimeoutError(f"no matching {edge}px frame for version {version}")

    def events(self):
        return [dict(self.last, ms=0)]

    def warm(self):
        window = sp.check_output(
            ["xdotool", "search", "--sync", "--onlyvisible", "--name", "Kehpt"],
            timeout=30,
            text=True,
        ).splitlines()[0]
        sp.run(["xdotool", "windowfocus", window], check=True)
        time.sleep(1)
        sp.run(["xdotool", "key", "d"], check=True)
        self.wait(now(), [], 1600, timeout=150)
        time.sleep(1)
        self.screen.move(969)
        time.sleep(0.25)
        self.screen.button(True)
        time.sleep(0.2)
        start = now()
        self.screen.move(849)
        self.wait(start, self.events(), self.edge)
        time.sleep(0.6)

    def steps(self, count):
        results = []
        for i in range(count):
            # Alternate brighter and darker settings without revisiting one.
            x = 969 + (1 if i % 2 == 0 else -1) * (20 + 2 * ((17 * (i // 2)) % 50))
            events = self.events()
            offset = self.trace.stat().st_size
            start = now()
            self.screen.move(x)
            self.wait(start, events, self.edge)
            edits = [
                r
                for r in records(self.trace.read_bytes()[offset:].decode(), "input")
                if r["kind"] == "edit"
            ]
            changed = changed_frames(events)
            require(
                len(edits) == 1
                and changed
                and all(e["revision"] == edits[0]["revision"] for e in events[1:]),
                f"unmatched step {i + 1} at x={x}",
            )
            results.append(
                {
                    "x": x,
                    "first_ms": changed[0]["ms"],
                    "timing": first_change_timing(start, edits[0], changed[0]),
                    "exact_ms": self.last["ms"],
                    "events": events,
                }
            )
            time.sleep(0.04)
        if count:
            self.screen.move(849)
            self.wait(now(), self.events(), self.edge)
            time.sleep(0.6)
        return results

    def sweep(self, count):
        events, sent, up = self.events(), [], []
        offset = self.trace.stat().st_size
        start = now()

        def send():
            for i in range(count):
                time.sleep(max(0, start + i / count - now()))
                self.screen.move(849 + (i + 1) * (240 // count))
                sent.append(elapsed(start))
            time.sleep(max(0, start + 1.2 - now()))
            up.append(elapsed(start))
            self.screen.button(False)

        thread = threading.Thread(target=send)
        thread.start()
        while thread.is_alive():
            self.capture(start, events)
            time.sleep(0.003)
        thread.join()
        require(len(sent) == count and up, "motion injection failed")
        self.wait(start, events, 1600, released=True)
        log = self.trace.read_bytes()[offset:].decode()
        releases = records(log, "release")
        edits = [r for r in records(log, "input") if r["kind"] == "edit"]
        require(
            edits
            and len(releases) == 1
            and releases[0]["revision"]
            == edits[-1]["revision"]
            == self.last["revision"],
            "settled image came from a different edit",
        )
        return {
            "events": events,
            "sent_ms": sent,
            "summary": sweep_stats(events, sent, up[0], log),
        }

    def switch(self):
        self.screen.move(193, 690)
        time.sleep(0.2)
        events = self.events()
        start = now()
        self.screen.button(True)
        try:
            while now() - start < 0.07:
                self.capture(start, events)
                time.sleep(0.003)
        finally:
            self.screen.button(False)
        self.wait(start, events, 1600, version=1)
        require(changes(events), "alternate version had unchanged sample pixels")
        return {
            "first_ms": changes(events)[0],
            "exact_ms": self.last["ms"],
            "events": events,
        }


def worker_stats(log):
    workers = records(log, "preview")
    stages = records(log, "stages")
    transfers = records(log, "transfer")
    measured = {r["id"] for r in stages if r.get("decoded") in ("true", "false")}
    return {
        "repeat_launches": sum(r["launched"] == "true" for r in workers),
        "repeat_decodes": sum(r.get("decoded") == "true" for r in stages),
        "missing_stages": sum(r["id"] not in measured for r in workers),
        "resident": sum(r["resident"] == "true" for r in workers),
        "transfers": len(transfers),
        "shared": sum(r.get("shared") == "true" for r in transfers),
    }


def check_encoder(log, expected):
    # For this CPU-only fixture each reply is a 12-byte header and RGB8.
    # A whole number of 8-pixel blocks fits in each 4,096-pixel chunk.
    workers = records(log, "preview")
    stages = records(log, "stages")
    counts = {s["id"]: s.get("vector_pixels") for s in stages}
    require(workers and len(counts) == len(stages), "missing or ambiguous worker trace")
    for worker in workers:
        size = int(worker["bytes"]) - 12
        require(size >= 24 and size % 3 == 0, "invalid CPU preview size")
        target = size // 24 * 8 if expected == "vector" else 0
        require(
            counts.get(worker["id"]) == str(target),
            f"expected {expected} encoder on preview {worker['id']}, check vector_pixels",
        )


def check_routes(report):
    # The first sweep event is the confirmed held frame from warm-up,
    # even for a sweep-only run. Release and version changes use CPU Fit.
    expected = "gpu-confirmed" if report["gpu_requested"] else "cpu"
    held = [step["events"][-1] for step in report["steps"]]
    sweep = report["sweep"]["events"]
    held.append(sweep[0])
    held.extend(e for e in sweep[1:] if e["edge"] == "800" and e["exact"] == "true")
    require(
        all(event["source"] == expected for event in held),
        f"expected {expected} for every confirmed held frame, check for fallback",
    )
    if report["shared_requested"]:
        require(
            report["shared"] == report["transfers"] > 0,
            "expected shared memory for every RGB transfer, check for fallback",
        )


def run():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("desktop", type=Path)
    parser.add_argument("--steps", type=int, default=100)
    parser.add_argument("--motions", type=int, choices=(24, 240), default=240)
    parser.add_argument("--edge", type=int, choices=(800, 1600), default=1600)
    parser.add_argument("--expect-encoder", choices=("scalar", "vector"))
    args = parser.parse_args()
    if not 0 <= args.steps <= 100:
        parser.error("choose 0 to 100 steps")
    if os.environ.get("KEHPT_GPU_EXPOSURE") == "1" and args.edge != 800:
        parser.error("the GPU trial requires --edge 800")
    if os.environ.get("KEHPT_GPU_EXPOSURE") == "1" and args.expect_encoder:
        parser.error("--expect-encoder requires CPU previews")
    binary = args.desktop.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="kehpt-display-") as directory:
        home = Path(directory)
        shoot = fixture(home)
        trace = home / "trace"
        env = dict(
            os.environ,
            HOME=directory,
            XDG_RUNTIME_DIR=directory,
            XDG_CACHE_HOME=str(home / ".cache"),
            XDG_CONFIG_HOME=str(home / ".config"),
            KEHPT_PREVIEW_TRACE="1",
            KEHPT_PREVIEW_MARKER="1",
            KEHPT_DRAG_EDGE=str(args.edge),
            LIBGL_ALWAYS_SOFTWARE="1",
        )
        env.pop("WAYLAND_DISPLAY", None)
        with (
            trace.open("wb") as log,
            sp.Popen([binary, shoot], env=env, stdout=sp.DEVNULL, stderr=log) as app,
        ):
            try:
                trial = Trial(app, trace, args.edge)
                trial.warm()
                offset = trace.stat().st_size
                steps = trial.steps(args.steps)
                sweep = trial.sweep(args.motions)
                switch = trial.switch()
                # The desktop drains worker diagnostics independently of RGB.
                # A missing stage must never count as proof of a cache hit.
                deadline = now() + 2
                while True:
                    measured = trace.read_bytes()[offset:].decode()
                    stats = worker_stats(measured)
                    if not stats["missing_stages"] or now() >= deadline:
                        break
                    time.sleep(0.01)
                report = {
                    "fixture_sha256": DIGEST,
                    "desktop_sha256": sha256(binary),
                    "engine_sha256": sha256(binary.with_name("kehpt")),
                    "gpu_requested": env.get("KEHPT_GPU_EXPOSURE") == "1",
                    "shared_requested": env.get("KEHPT_SHARED_PREVIEW") == "1",
                    "expected_encoder": args.expect_encoder,
                    "edge": args.edge,
                    "steps": steps,
                    "sweep": sweep,
                    "switch": switch,
                    **stats,
                    "trace": [
                        s
                        for s in trace.read_text().splitlines()
                        if s.startswith(
                            (
                                "input ",
                                "queue ",
                                "paint ",
                                "release ",
                                "settled ",
                                "stages ",
                                "preview ",
                                "fit ",
                                "transfer ",
                                "unmatched ",
                                "discard ",
                            )
                        )
                    ],
                }
                if steps:
                    first = [s["first_ms"] for s in steps]
                    report.update(
                        first_median_ms=statistics.median(first),
                        first_p95_ms=percentile95(first),
                        first_intervals=timing_summary(steps),
                    )
                print(json.dumps(report), flush=True)
                check_routes(report)
                if args.expect_encoder:
                    check_encoder(measured, args.expect_encoder)
                require(
                    report["resident"] > 0
                    and not report["repeat_launches"]
                    and not report["repeat_decodes"]
                    and not report["missing_stages"],
                    "worker did not stay warm",
                )
                require(
                    sweep["summary"]["on_time"],
                    "late motion injection, rerun the trial",
                )
                require(
                    sweep["summary"]["changed_before_release"],
                    "no change before release",
                )
            except Exception:
                print(trace.read_text()[-1500:], file=sys.stderr)
                raise
            finally:
                app.terminate()
                try:
                    app.wait(timeout=5)
                except sp.TimeoutExpired:
                    app.kill()


if __name__ == "__main__":
    # Never send test clicks to an existing desktop. xvfb-run also isolates
    # X authority and removes the private server after a failed measurement.
    sys.exit(
        sp.call(
            [
                "xvfb-run",
                "-a",
                "-s",
                "-screen 0 1400x940x24 -nolisten tcp -noreset",
                sys.executable,
                "-c",
                "import sys; sys.path.insert(0, sys.argv.pop(1)); import benchmark_display as b; b.run()",
                str(Path(__file__).resolve().parent),
                *sys.argv[1:],
            ]
        )
    )
