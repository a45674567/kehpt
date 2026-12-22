"""Independent CLI processes, separate vaults, real loopback HTTP and synthetic captions."""

import argparse
import json
import os
import socket
import subprocess
import sys
import tempfile
import time
from contextlib import contextmanager
from pathlib import Path

import httpx

import review
import sync_server
from store import HERE, Vault, require, sha

SAMPLE = HERE.parents[1] / "examples/oml-review"
KEY = "data/Captions.srt"


def command(workspace, *, server=False):
    """Select each peer independently for the compatibility tests."""
    binary = os.getenv("KEHPT_SYNC_SERVER" if server else "KEHPT_SYNC_CLIENT")
    entry = [binary] if binary else [sys.executable, str(HERE / "studio.py")]
    return [*entry, "--vault", str(workspace), "sync"]


@contextmanager
def coordinator(workspace):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    with subprocess.Popen(
        [*command(workspace, server=True), "serve", "--port", str(port)],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    ) as process:
        try:
            with httpx.Client(trust_env=False, timeout=1) as probe:
                for _ in range(150):
                    require(process.poll() is None, "Coordinator stopped")
                    try:
                        response = probe.get(f"http://127.0.0.1:{port}/v1/submission")
                        if response.status_code == 403:
                            break
                    except httpx.TransportError:
                        pass
                    time.sleep(0.05)
                else:
                    raise ValueError("Coordinator startup timed out")
            yield port
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()


def api(case, vault):
    """Use live HTTP for Rust, keeping the reference tests in process."""
    if os.getenv("KEHPT_SYNC_SERVER"):
        port = case.enterContext(coordinator(vault.root))
        return case.enterContext(
            httpx.Client(
                base_url=f"http://127.0.0.1:{port}", trust_env=False, timeout=60
            )
        )
    from fastapi.testclient import TestClient

    return case.enterContext(TestClient(sync_server.app(vault)))


def cli(root, *args, code=0, timeout=40):
    result = subprocess.run(
        [*command(root), *map(str, args)],
        capture_output=True,
        check=False,
        timeout=timeout,
    )
    require(
        result.returncode == code,
        f"Unexpected result for sync {args[0]} ({result.returncode})",
    )
    if code == 1:
        require(b"HTTP 403" in result.stderr, "Expected a permissions refusal")
        return None
    return json.loads(result.stdout)


def trial(root, output, order):
    hub = Vault(root / "hub")
    base = hub.publish(SAMPLE / "Project.ml")["revision"]
    original = (SAMPLE / KEY).read_bytes()
    changes = {
        "A": original.replace(b"colour and motion", b"colour and movement"),
        "B": original.replace(b"sound and timing", b"audio sync"),
        "C": original.replace(b"Test pattern", b"Edited pattern"),
    }
    ids = {}
    for name in changes:
        review.change(hub, "person", name, True)
        ids[name] = sync_server.issue(hub, base, KEY, name, root / name)["id"]
    with coordinator(hub.root) as port:
        for name in changes:
            path = root / (name + ".srt")
            cli(root / ("client-" + name), "fetch", root / name, path, "--port", port)
            require(path.read_bytes() == original, "Fetch mismatch")
    # The server is stopped. Each editor queues and exits, then loses the working file.
    for name, data in changes.items():
        path = root / (name + ".srt")
        path.write_bytes(data)
        cli(root / ("client-" + name), "queue", root / name, path)
        path.rename(root / (name + ".previous"))
    sync_server.revoke(hub, ids["C"])
    states = {}
    with coordinator(hub.root) as port:
        for i, name in enumerate(order):
            client = root / ("client-" + name)
            action = ("push", root / name, "--port", port)
            result = cli(client, *action, code=3 if i else 0)
            require(
                result == cli(client, *action, code=3 if i else 0),
                "Replay changed receipt",
            )
            require(result["digest"] == sha(changes[name]), "Receipt digest mismatch")
            states[name] = result["state"]
            folder = "Current" if not i else "Conflict"
            hub.checkout(result["revision"], output / folder)
            require(
                (output / folder / KEY).read_bytes() == changes[name], "Lost submission"
            )
            require(
                hub.check(result["revision"])["verified"] == 2, "Incomplete package"
            )
        cli(root / "client-C", "push", root / "C", "--port", port, code=1)
    cli(root / "client-C", "export", ids["C"], root / "recovered.srt")
    require(
        (root / "recovered.srt").read_bytes() == changes["C"], "Missing local draft"
    )
    require(
        len(hub.revisions()) == 3
        and states == {order[0]: "current", order[1]: "conflict"},
        "Unexpected revision set",
    )
    current = next(r["rev"] for r in hub.revisions() if r["current"])
    require((hub.folder(current) / KEY).read_bytes() == changes[order[0]], "Wrong head")
    hub.checkout(base, output / "Original")
    return {
        "order": order,
        "results": states,
        "revokedSubmission": "refused",
        "revokedDraftRecovered": True,
        "submissionsRetried": 2,
        "revisionsIncludingBase": 3,
        "bytesFetchedPerEditor": len(original),
        "acceptedFileBytes": sum(len(changes[n]) for n in order),
        "movieBytesPerPackage": (SAMPLE / "data/Sequence.mp4").stat().st_size,
    }


def run(output):
    output.mkdir(mode=0o700)
    report = {
        "scope": "Linux loopback, coordinator restart and three isolated client vaults. Application payload sizes exclude HTTP headers, status messages and local package copies.",
        "trials": [],
    }
    for order in ("AB", "BA"):
        case = output / order
        case.mkdir()
        with tempfile.TemporaryDirectory() as temp:
            report["trials"].append(trial(Path(temp), case, order))
    data = json.dumps(report, indent=2)
    (output / "Outcome.json").write_text(data + "\n")
    print(data)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "output", type=Path, help="New directory for verified caption branches"
    )
    run(parser.parse_args().output)
