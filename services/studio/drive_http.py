"""Local read-only drive bridge for byte-range clients and optional rclone FUSE."""

import argparse
import json
import os
import re
import secrets
import subprocess
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from threading import Thread

from drive import DEFAULT_BLOCK, Drive, build_map
from store import require


def interval(header, size):
    if header is None:
        return 0, size
    match = re.fullmatch(r"bytes=([0-9]{0,20})-([0-9]{0,20})", header)
    require(match and size, "Invalid range")
    lo, hi = match.groups()
    if not lo:
        require(hi and int(hi) > 0, "Invalid suffix")
        return max(0, size - int(hi)), size
    start = int(lo)
    end = min(size, int(hi) + 1) if hi else size
    require(start < end, "Invalid range")
    return start, end


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        # The URL contains a per-session secret.
        pass

    def setup(self):
        super().setup()
        self.connection.settimeout(20)

    def do_HEAD(self):
        self.do_GET()

    def do_GET(self):
        try:
            self._serve()
        except (ConnectionError, TimeoutError):
            self.close_connection = True

    def _serve(self):
        if not self.path.startswith(self.server.base):
            self.send_error(404)
            return
        drive = self.server.drive
        key = self.path[len(self.server.base) :]
        data = None
        content = "application/octet-stream"
        if key == "Project.ml":
            data = drive.manifest
        elif key in self.server.listings:
            data = self.server.listings[key]
            content = "text/html; charset=utf-8"
        elif key not in drive.sizes:
            self.send_error(404)
            return
        size = len(data) if data is not None else drive.sizes[key]
        ranges = self.headers.get_all("Range", [])
        try:
            require(len(ranges) <= 1, "Multiple ranges")
            start, stop = interval(self.headers.get("Range"), size)
        except ValueError:
            self.send_response(416)
            self.send_header("Content-Range", f"bytes */{size}")
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        chunks = (
            iter([data[start:stop]])
            if data is not None
            else drive.chunks(key, start, stop)
        )
        first = b""
        if self.command == "GET":
            try:
                first = next(chunks, b"")
            except (OSError, ValueError):
                self.send_error(503, "Verified bytes unavailable")
                return
        self.send_response(206 if ranges else 200)
        self.send_header("Content-Type", content)
        self.send_header("Content-Length", str(stop - start))
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Referrer-Policy", "no-referrer")
        self.send_header("Cache-Control", "private, no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Content-Security-Policy", "default-src 'none'; sandbox")
        if ranges:
            self.send_header("Content-Range", f"bytes {start}-{stop - 1}/{size}")
        self.end_headers()
        if self.command == "GET":
            try:
                self.wfile.write(first)
                for part in chunks:
                    self.wfile.write(part)
            except (OSError, ValueError):
                # Headers are committed. A short body is an explicit read failure.
                self.close_connection = True


class LocalServer(ThreadingHTTPServer):
    daemon_threads = False

    def __init__(self, drive):
        self.drive = drive
        self.base = "/" + secrets.token_urlsafe(32) + "/"
        dirs = {"": {"Project.ml"}}
        for path in drive.sizes:
            prefix = ""
            parts = path.split("/")
            for item in parts[:-1]:
                dirs[prefix].add(item + "/")
                prefix += item + "/"
                dirs.setdefault(prefix, set())
            dirs[prefix].add(parts[-1])
        # OML paths allow only portable ASCII segments.
        self.listings = {
            key: (
                "".join(f'<a href="{name}">{name}</a>\n' for name in sorted(names))
            ).encode()
            for key, names in dirs.items()
        }
        super().__init__(("127.0.0.1", 0), Handler)
        self.url = f"http://127.0.0.1:{self.server_port}{self.base}"


@contextmanager
def bridge(drive):
    with LocalServer(drive) as server:
        thread = Thread(target=server.serve_forever, args=(0.05,), daemon=True)
        thread.start()
        try:
            yield server.url
        finally:
            server.shutdown()
            thread.join()


def mount_args(vault, mountpoint):
    dest = Path(mountpoint).resolve()
    require(
        dest.is_dir()
        and not any(dest.iterdir())
        and not dest.is_relative_to(vault.root.resolve()),
        "Use an empty external mountpoint",
    )
    return [
        "rclone",
        "mount",
        ":http:",
        str(dest),
        "--read-only",
        "--vfs-cache-mode",
        "off",
        "--buffer-size",
        "0",
        "--vfs-read-chunk-size",
        "4M",
        "--vfs-read-chunk-size-limit",
        "4M",
    ]


def commands(sub):
    p = sub.add_parser(
        "drive-map", help="Create a verified block map from a local package"
    )
    p.add_argument("manifest")
    p.add_argument("output")
    p.add_argument("--block-bytes", type=int, default=DEFAULT_BLOCK)
    common = argparse.ArgumentParser(add_help=False)
    common.add_argument("remote")
    common.add_argument("prefix")
    common.add_argument("index")
    common.add_argument(
        "--expect", required=True, help="Trusted SHA-256 of the drive map"
    )
    common.add_argument("--cache-bytes", type=int, required=True)
    common.add_argument(
        "--offline", action="store_true", help="Allow only cached or pinned bytes"
    )
    p = sub.add_parser(
        "drive-warm", parents=[common], help="Preload or check one file or byte range"
    )
    p.add_argument("path")
    p.add_argument("--offset", type=int, default=0)
    p.add_argument("--length", type=int)
    p = sub.add_parser(
        "drive",
        parents=[common],
        help="Read a mapped project over loopback or a read-only mount",
    )
    p.add_argument(
        "--read-ahead",
        action="store_true",
        help="Allow a metered one-block prefetch into spare space",
    )
    p.add_argument(
        "--mountpoint", help="Plan a FUSE mount instead of printing a local URL"
    )
    p.add_argument("--execute", action="store_true", help="Start the requested mount")


def run(vault, a):
    if a.cmd == "drive-map":
        return build_map(a.manifest, a.output, a.block_bytes)
    if a.cmd == "drive-warm":
        with Drive(
            vault,
            a.remote,
            a.prefix,
            a.index,
            a.expect,
            a.cache_bytes,
            offline=a.offline,
        ) as drive:
            return drive.preload(a.path, a.offset, a.length)
    require(not a.execute or a.mountpoint, "Use --execute only with --mountpoint")
    args = mount_args(vault, a.mountpoint) if a.mountpoint else None
    if args and not a.execute:
        return {"command": args, "source": "Private loopback URL set at execution"}
    with Drive(
        vault,
        a.remote,
        a.prefix,
        a.index,
        a.expect,
        a.cache_bytes,
        a.read_ahead,
        offline=a.offline,
    ) as drive:
        try:
            if args:
                with bridge(drive) as url:
                    proc = subprocess.run(
                        args,
                        env={
                            **os.environ,
                            "RCLONE_HTTP_URL": url,
                            "NO_PROXY": "127.0.0.1",
                        },
                        check=False,
                    )
                    require(proc.returncode == 0, "Drive mount failed")
            else:
                with LocalServer(drive) as server:
                    print(
                        json.dumps(
                            {
                                "url": server.url,
                                "revision": drive.revision,
                                "files": list(drive.sizes),
                            }
                        ),
                        flush=True,
                    )
                    server.serve_forever()
        except KeyboardInterrupt:
            pass
        return drive.status()
