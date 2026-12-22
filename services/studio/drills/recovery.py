"""Run two isolated Linux guests with a private wire and separate 64 MiB ext4 disks."""

import argparse
import json
import os
import queue
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

from build_guest import build
from certificates import issue

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import review
import sync_server
from rehearse_media import KEY, sample
from store import Vault, require, sha


def disks(work):
    server = work / "server"
    client = work / "client"
    client.mkdir()
    hub = Vault(server / "vault")
    issue(work, server / "tls", client / "tls", "10.77.0.1")
    manifest = sample(work, 2)
    rev = hub.publish(manifest)["revision"]
    review.change(hub, "person", "editor", True)
    raw = bytearray((manifest.parent / KEY).read_bytes())
    sync_server.issue(hub, rev, KEY, "editor", client / "ticket", media_limit=len(raw))
    raw[1024 : 1024 + 192000] = bytes(192000)
    for node, folder in enumerate((server, client), 1):
        disk = work / f"{node}.raw"
        with disk.open("xb") as image:
            image.truncate(64 * 2**20)
        subprocess.run(
            ["mke2fs", "-t", "ext4", "-q", "-m", "0", "-d", folder, disk], check=True
        )
    return sha(raw)


def boot(work, kernel, archive, phase, node, wire):
    args = [
        "qemu-system-x86_64",
        "-nodefaults",
        "-no-reboot",
        "-display",
        "none",
        "-serial",
        "stdio",
        "-monitor",
        "none",
        "-cpu",
        "max",
        "-accel",
        "tcg",
        "-m",
        "768",
    ]
    for key, option in [("QEMU_DATA", "-L"), ("QEMU_BIOS", "-bios")]:
        if os.getenv(key):
            args.extend([option, os.environ[key]])
    args.extend(
        [
            "-kernel",
            kernel,
            "-initrd",
            archive,
            "-append",
            f"console=ttyS0 quiet panic=1 node={node} phase={phase}",
            "-drive",
            f"file={work}/{node}.raw,format=raw,if=virtio,cache=writeback",
            "-netdev",
            f"socket,id=link,fd={wire.fileno()}",
            "-device",
            f"virtio-net-pci,netdev=link,romfile=,mac=52:54:00:12:34:0{node}",
        ]
    )
    return subprocess.Popen(
        args,
        pass_fds=(wire.fileno(),),
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )


def log(node, guest, events):
    for line in guest.stdout:
        if line.startswith("DRILL "):
            events.put((node, json.loads(line[6:])))
        else:
            print(f"guest {node}: {line.strip()}", file=sys.stderr)
    events.put((node, {"event": "exited"}))


def cycle(work, kernel, archive, phase, results):
    guests = []
    events = queue.Queue()
    left, right = socket.socketpair()
    try:
        with left, right:
            for node, wire in enumerate((left, right), 1):
                proc = boot(work, kernel, archive, phase, node, wire)
                guests.append(proc)
                threading.Thread(
                    target=log, args=(node, proc, events), daemon=True
                ).start()
        deadline = time.monotonic() + 180
        while True:
            node, event = events.get(timeout=max(0, deadline - time.monotonic()))
            require(event["event"] != "exited", f"Guest {node} stopped")
            results.append(event)
            print(event["event"], phase, file=sys.stderr, flush=True)
            if event["event"] in ("cut", "complete"):
                break
    finally:
        for proc in guests:
            proc.kill()
        for proc in guests:
            proc.wait()


def run(kernel, modules):
    results = []
    with tempfile.TemporaryDirectory() as temp:
        work = Path(temp)
        expected = disks(work)
        archive = build(work, modules)
        for phase in range(5):
            cycle(work, kernel, archive, phase, results)
    require(
        [e["event"] for e in results]
        == [
            "restart",
            "disk-full",
            "refused",
            "cut",
            "restart",
            "cut",
            "restart",
            "cut",
            "restart",
            "verified",
            "cut",
            "restart",
            "verified",
            "complete",
        ],
        "Missing event",
    )
    require(
        all(e["digest"] == expected for e in results if "digest" in e), "Wrong edit"
    )
    return {
        "kernel": kernel.name,
        "emulator": subprocess.check_output(
            ["qemu-system-x86_64", "--version"], text=True
        ).splitlines()[0],
        "scope": "Two TCG guests on one host, mutual TLS over private virtual Ethernet and separate 64 MiB ext4 images. QEMU process termination leaves host caches intact.",
        "events": results,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kernel", type=Path)
    parser.add_argument("modules", type=Path)
    args = parser.parse_args()
    print(json.dumps(run(args.kernel, args.modules), indent=2))
