"""Read-only ranges against a real local rclone alias and a disconnected origin."""

import json
import os
import shutil
import subprocess
import tempfile
import threading
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from unittest.mock import patch

import costs
import httpx
from drive import BlockHashes, Drive, build_map
from drive_http import bridge, mount_args
from store import HERE, Vault, oml, sha

SAMPLE = HERE.parents[1] / "examples/oml-review"
MOVIE = "data/Sequence.mp4"
DATA = (SAMPLE / MOVIE).read_bytes()
BLOCK = 65536


class Maps(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.path = Path(temp.name)
        self.v = Vault(self.path / "vault")
        self.index = self.path / "map.json"
        self.ref = build_map(SAMPLE / "Project.ml", self.index, BLOCK)

    def test_integrity_and_invalid_maps(self):
        with self.assertRaisesRegex(ValueError, "digest"):
            Drive(self.v, "sample", "one", self.index, "0" * 64, BLOCK)
        obj = json.loads(self.index.read_bytes())
        obj["hashes"][MOVIE].pop()
        self.index.write_text(json.dumps(obj))
        with self.assertRaisesRegex(ValueError, "block map"):
            Drive(
                self.v, "sample", "one", self.index, sha(self.index.read_bytes()), BLOCK
            )
        with self.assertRaises(FileExistsError):
            build_map(SAMPLE / "Project.ml", self.index)
        package = shutil.copytree(SAMPLE, self.path / "broken")
        (package / MOVIE).write_bytes(DATA[::-1])
        with self.assertRaisesRegex(ValueError, "MISMATCH"):
            build_map(package / "Project.ml", self.path / "bad")
        self.assertFalse((self.path / "bad").exists())
        sink = BlockHashes(90001)
        for i in range(0, len(DATA), 40000):
            sink.write(DATA[i : i + 40000])
        self.assertEqual(
            sink.finish(),
            [sha(DATA[i : i + 90001]) for i in range(0, len(DATA), 90001)],
        )

    def test_mount_plan_and_pin(self):
        empty = self.path / "mount"
        empty.mkdir()
        args = mount_args(self.v, empty)
        self.assertIn("--read-only", args)
        self.assertEqual(args[args.index("--vfs-cache-mode") + 1], "off")
        with self.assertRaises(ValueError):
            mount_args(self.v, self.v.root / "renders")
        self.v.publish(SAMPLE / "Project.ml")
        with (
            patch.dict(os.environ, {"PATH": ""}),
            Drive(
                self.v, "sample", "one", self.index, self.ref["mapSha256"], BLOCK, True
            ) as d,
        ):
            self.assertEqual(b"".join(d.chunks(MOVIE, 0, len(DATA))), DATA)
            self.assertEqual(d.status()["cacheBytes"], 0)
            self.assertEqual(d.status()["pinReads"], 4)
            (self.v.folder(d.revision) / MOVIE).write_bytes(DATA[::-1])
            with self.assertRaisesRegex(ValueError, "Damaged offline pin"):
                next(d.chunks(MOVIE, 0, 1))


@unittest.skipUnless(shutil.which("rclone"), "requires rclone")
class Ranges(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.path = Path(temp.name)
        self.v = Vault(self.path / "vault")
        self.index = self.path / "map.json"
        self.ref = build_map(SAMPLE / "Project.ml", self.index, BLOCK)
        self.package = shutil.copytree(SAMPLE, self.path / "one")
        self.conf = self.path / "alias.conf"
        self.conf.write_text(f"[sample]\ntype=alias\nremote={self.path}\n")
        self.enterContext(
            patch.dict(
                os.environ, {"RCLONE_CONFIG": str(self.conf), "NO_PROXY": "127.0.0.1"}
            )
        )
        self.client = self.enterContext(httpx.Client(trust_env=False, timeout=10))

    def drive(self, prefix="one", quota=BLOCK * 2, ahead=False, vault=None):
        return Drive(
            vault or self.v,
            "sample",
            prefix,
            self.index,
            self.ref["mapSha256"],
            quota,
            ahead,
        )

    def test_lru_and_pins_are_separate(self):
        with self.drive() as d:
            self.v.publish(SAMPLE / "Project.ml")
            for i in (0, 1, 0, 2):
                offset = i * BLOCK
                self.assertEqual(
                    next(d.chunks(MOVIE, offset, offset + 5)), DATA[offset : offset + 5]
                )
                self.assertLessEqual(d.status()["cacheBytes"], 2 * BLOCK)
            self.assertEqual(d.status()["hits"], 1)
            self.assertEqual(d.status()["evictions"], 1)
            self.package.rename(self.path / "offline")
            self.assertEqual(next(d.chunks(MOVIE, 0, 10)), DATA[:10])
            with self.assertRaises(ValueError):
                next(d.chunks(MOVIE, BLOCK, BLOCK + 1))
            self.assertTrue(self.v.pin_status(d.revision)["pinned"])
        with self.drive(quota=BLOCK) as reduced:
            self.assertEqual(reduced.status()["cachedBlocks"], 1)
            self.assertEqual(b"".join(reduced.chunks(MOVIE, 0, len(DATA))), DATA)
            self.assertEqual(reduced.status()["remoteReads"], 0)

    def test_simultaneous_drives_workspace_and_map_isolation(self):
        shutil.copytree(SAMPLE, self.path / "two")
        other = Vault(self.path / "separate")
        with (
            self.drive() as left,
            self.drive("two") as right,
            self.drive(vault=other) as separate,
            ThreadPoolExecutor(8) as workers,
        ):
            with self.assertRaisesRegex(ValueError, "already"):
                self.drive()

            def read(d):
                return next(d.chunks(MOVIE, 5, 100))

            self.assertEqual(
                list(workers.map(read, [left, right, separate, left] * 3)),
                [DATA[5:100]] * 12,
            )
            self.assertEqual(len({d.folder for d in (left, right, separate)}), 3)
            for d in (left, right, separate):
                self.assertEqual(d.status()["remoteReads"], 1)
        self.package.rename(self.path / "offline")
        self.index = self.path / "other-blocks"
        self.ref = build_map(SAMPLE / "Project.ml", self.index, BLOCK * 2)
        with self.drive() as changed, self.assertRaises(ValueError):
            read(changed)

    def test_same_path_new_revision_and_simultaneous_bridges(self):
        shutil.copytree(SAMPLE, self.path / "two")
        headers = {"Range": "bytes=0-50"}
        with self.drive() as old:
            old.preload(MOVIE, 0, 51)
        changed = DATA[::-1]
        (self.package / MOVIE).write_bytes(changed)
        manifest = self.package / "Project.ml"
        records = oml.parse(manifest.read_bytes())
        for record in records:
            if record["kind"] == "project":
                record["revision"] = oml.fresh()
            if record.get("path") == MOVIE:
                record["sha256"] = sha(changed)
        manifest.write_bytes(oml.encode(records))
        with self.drive("two") as other, bridge(other) as original:
            self.index = self.path / "replacement"
            self.ref = build_map(manifest, self.index, BLOCK)
            with self.drive() as current, bridge(current) as replaced:
                self.assertNotEqual(current.revision, other.revision)
                self.assertEqual(
                    self.client.get(replaced + MOVIE, headers=headers).content,
                    changed[:51],
                )
                self.assertEqual(
                    self.client.get(original + MOVIE, headers=headers).content,
                    DATA[:51],
                )
                self.assertEqual(current.status()["remoteReads"], 1)
                self.assertEqual(current.status()["hits"], 0)
                self.assertEqual(current.status()["cachedBlocks"], 2)

    def test_speculation_respects_quota_and_usd_limit(self):
        card = costs.load(HERE / "example-rates.json")
        costs.configure(self.v, dict(card, monthlyPullLimitUsd="0.000007"))
        with self.drive(ahead=True) as d:
            self.assertEqual(next(d.chunks(MOVIE, 0, 20)), DATA[:20])
            with self.assertRaisesRegex(ValueError, "Monthly"):
                d.pending.result(timeout=5)
            self.assertEqual(d.status()["cachedBlocks"], 1)
            self.assertEqual(costs.status(self.v)["usage"][0]["operations"], 1)
        costs.configure(self.v, card)
        with self.drive(ahead=True, quota=BLOCK) as d:
            next(d.chunks(MOVIE, 0, 10))
            self.assertIsNone(d.pending.result(timeout=5))
            self.assertEqual(d.status()["remoteReads"], 0)
        with self.drive(ahead=True) as d:
            next(d.chunks(MOVIE, 0, 10))
            d.pending.result(timeout=5)
            self.assertEqual(d.status()["prefetched"], 1)
            self.assertEqual(
                costs.status(self.v)["usage"][0]["requestedBytes"], BLOCK * 2
            )

    def test_preload_and_offline_mode(self):
        with self.drive() as d:
            with self.assertRaisesRegex(ValueError, "exceed"):
                d.preload(MOVIE)
            self.assertEqual(d.status()["remoteReads"], 0)
            ready = d.preload(MOVIE, BLOCK - 1, 2)
            self.assertEqual(ready["readyBytes"], 2 * BLOCK)
            self.assertEqual(ready["lastByte"], 2 * BLOCK - 1)
        with (
            Drive(
                self.v,
                "sample",
                "one",
                self.index,
                self.ref["mapSha256"],
                2 * BLOCK,
                offline=True,
            ) as offline,
            patch.object(offline.source, "read") as fetch,
        ):
            self.assertEqual(offline.preload(MOVIE, 0, 2 * BLOCK)["hits"], 2)
            with self.assertRaisesRegex(ValueError, "unavailable offline"):
                offline.preload(MOVIE, 2 * BLOCK, 1)
            fetch.assert_not_called()
            self.assertFalse(self.v.pin_status(offline.revision)["pinned"])

    def test_hit_while_source_stalled(self):
        started = threading.Event()
        release = threading.Event()

        def delayed(*args, **kwargs):
            started.set()
            release.wait(timeout=5)
            raise ValueError("disconnected")

        with self.drive() as d, ThreadPoolExecutor(2) as pool:
            next(d.chunks(MOVIE, 0, 10))
            with patch.object(d.source, "read", delayed):
                slow = pool.submit(next, d.chunks(MOVIE, BLOCK, BLOCK + 1))
                try:
                    self.assertTrue(started.wait(2))
                    self.assertEqual(
                        pool.submit(next, d.chunks(MOVIE, 0, 10)).result(2), DATA[:10]
                    )
                finally:
                    release.set()
                with self.assertRaisesRegex(ValueError, "disconnected"):
                    slow.result()
            self.assertEqual(
                next(d.chunks(MOVIE, BLOCK, BLOCK + 1)), DATA[BLOCK : BLOCK + 1]
            )

    def test_reconnect_corruption_and_torn_response(self):
        with self.drive() as d, bridge(d) as url:
            key = url + MOVIE
            headers = {"Range": "bytes=0-50"}
            self.assertEqual(self.client.get(key, headers=headers).content, DATA[:51])
            (self.package / MOVIE).write_bytes(
                DATA[:BLOCK] + b"x" * (len(DATA) - BLOCK)
            )
            with self.assertRaises(httpx.RemoteProtocolError):
                self.client.get(key)
            self.assertEqual(
                self.client.get(key, headers={"Range": "bytes=65536-"}).status_code, 503
            )
            self.assertEqual(d.status()["cachedBlocks"], 1)
            (self.package / MOVIE).write_bytes(DATA)
            self.assertEqual(self.client.get(key).content, DATA)
            self.assertFalse(self.v.pin_status(d.revision)["pinned"])
            (d.folder / next(reversed(d.entries))).write_bytes(b"x")
            self.package.rename(self.path / "offline")
            tail = {"Range": "bytes=-10"}
            self.assertEqual(self.client.get(key, headers=tail).status_code, 503)
            self.assertEqual(d.status()["corrupt"], 1)
            (self.path / "offline").rename(self.package)
            self.assertEqual(self.client.get(key, headers=tail).content, DATA[-10:])

    def test_real_http_backend_and_ranges(self):
        (self.package / "secret.txt").write_bytes(b"outside")
        with self.drive() as d, bridge(d) as url:
            key = url + MOVIE
            self.assertEqual(
                self.client.head(key).headers["content-length"], str(len(DATA))
            )
            self.assertEqual(
                self.client.get(url + "Project.ml").content,
                (SAMPLE / "Project.ml").read_bytes(),
            )
            for bad in (
                url + "secret.txt",
                url + "%2e%2e/secret.txt",
                url.split("/")[0] + "//" + url.split("/")[2] + "/" + MOVIE,
            ):
                self.assertEqual(self.client.get(bad).status_code, 404)
            self.assertEqual(self.client.put(key, content=b"x").status_code, 501)
            for value in (
                "bytes=-0",
                "bytes=10-3",
                "bytes=0-5,6-9",
                "bytes=999999-",
                "bytes=-",
            ):
                invalid = self.client.get(key, headers={"Range": value})
                self.assertEqual(invalid.status_code, 416)
                self.assertEqual(
                    invalid.headers["content-range"], f"bytes */{len(DATA)}"
                )

            def rclone(*args):
                return subprocess.run(
                    ["rclone", *args],
                    check=True,
                    env={**os.environ, "RCLONE_HTTP_URL": url},
                    capture_output=True,
                    timeout=15,
                ).stdout

            names = rclone("lsf", ":http:", "-R", "--files-only").decode().splitlines()
            self.assertEqual(sorted(names), ["Project.ml", "data/Captions.srt", MOVIE])
            self.assertEqual(d.status()["remoteReads"], 0)
            self.assertEqual(
                rclone("cat", ":http:" + MOVIE, "--offset", "65530", "--count", "45"),
                DATA[65530:65575],
            )
            res = self.client.get(key, headers={"Range": "bytes=65530-65574"})
            self.assertEqual(res.status_code, 206)
            self.assertEqual(res.content, DATA[65530:65575])
            self.assertEqual(
                res.headers["content-range"], f"bytes 65530-65574/{len(DATA)}"
            )
            self.assertEqual(d.status()["remoteReads"], 2)
