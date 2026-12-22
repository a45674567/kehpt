"""Exercise the real rclone client against synthetic local files and a loopback object store."""

import os
import shutil
import tempfile
import threading
import unittest
from concurrent.futures import ThreadPoolExecutor
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from unittest.mock import patch

import costs
import transfer
from store import HERE, Vault, sha, snapshot

SAMPLE = HERE.parents[1] / "examples/oml-review"
LIST = SAMPLE / "Project.ml"
REV = snapshot(LIST)[2]["revision"]
SEAL = sha(LIST.read_bytes())
CARD = costs.load(HERE / "example-rates.json")
BLOCK = 65536
SIZE = 224136


class Workspace(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.v = Vault(self.root / "vault")
        costs.configure(self.v, CARD)


class Budget(Workspace):
    def test_forecast_offline(self):
        with patch.dict(os.environ, {"PATH": ""}):
            bill = costs.forecast(LIST, CARD, part_bytes=BLOCK)
        self.assertEqual(bill["storedBytes"], 225540)
        self.assertEqual(bill["downloadBytes"], 226944)
        self.assertEqual(bill["readOperations"], 11)
        self.assertEqual(bill["egressUsd"], "0.000020429")
        self.assertEqual(bill["onePullUsd"], "0.000024829")
        self.assertEqual(bill["totalUsd"], "0.000030017")
        storage = costs.forecast(LIST, CARD, months=12, copies=2, downloads=0)
        self.assertEqual(storage["totalUsd"], "0.000124499")
        self.assertEqual(storage["readOperations"], 0)
        self.assertFalse(costs.status(self.v)["usage"])

    def test_reject_invalid_inputs_before_network(self):
        with patch("transfer.command") as run:
            for remote, prefix in (
                ("-option", "job"),
                ("cloud", "../job"),
                ("cloud", "job/../private"),
            ):
                with self.assertRaises(ValueError):
                    self.v.pull(remote, prefix, 0)
            for args in (
                {"part_bytes": 0},
                {"part_bytes": 67108865},
                {"expect": "bad"},
            ):
                with self.assertRaises(ValueError):
                    self.v.pull("cloud", "job", 0, **args)
            run.assert_not_called()
        for value in (1, -2, "1e6", "0.0000001", "-1", "NaN"):
            with self.assertRaises(ValueError):
                costs.configure(self.v, dict(CARD, monthlyPullLimitUsd=value))
        bad = self.root / "card.json"
        bad.write_text('{"a":1,"a":2}')
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            costs.load(bad)
        self.assertEqual(costs.status(self.v)["rates"], CARD)

    def test_atomic_limit_and_rollover(self):
        rates = dict(CARD, readUsdPer1000="1", monthlyPullLimitUsd="0.003")
        costs.configure(self.v, rates)

        def reserve(_):
            try:
                costs.check(self.v, [(0, 1)], category="stat")
                return True
            except ValueError:
                return False

        with (
            patch("costs.month", return_value="2030-12"),
            ThreadPoolExecutor(8) as pool,
        ):
            self.assertEqual(sum(pool.map(reserve, range(24))), 3)
            self.assertEqual(costs.status(self.v)["remainingUsd"], "0.000000000")
            costs.configure(self.v, dict(rates, monthlyPullLimitUsd="0.001"))
            self.assertEqual(costs.status(self.v)["reservedUsd"], "0.003000000")
            self.assertFalse(reserve(None))
        with patch("costs.month", return_value="2031-01"):
            self.assertTrue(reserve(None))
            self.assertFalse(reserve(None))

    def test_zero_limit_blocks_even_free_reads(self):
        costs.configure(self.v, dict(CARD, monthlyPullLimitUsd="0", readUsdPer1000="0"))
        with (
            patch("transfer.command") as run,
            self.assertRaisesRegex(ValueError, "Monthly"),
        ):
            self.v.pull("cloud", "job", SIZE, dry=True)
        run.assert_not_called()


@unittest.skipUnless(shutil.which("rclone"), "requires rclone")
class LocalRemote(Workspace):
    def setUp(self):
        super().setUp()
        self.package = shutil.copytree(SAMPLE, self.root / "job")
        self.config = self.root / "rclone.conf"
        self.config.write_text(f"[localtest]\ntype = alias\nremote = {self.root}\n")
        self.enterContext(patch.dict(os.environ, {"RCLONE_CONFIG": str(self.config)}))

    def pull(self, **kwargs):
        return self.v.pull("localtest", "job", SIZE, part_bytes=BLOCK, **kwargs)

    def test_offline_restore_and_corruption(self):
        result = self.pull(expect=SEAL)
        self.assertTrue(result["pinned"])
        self.assertEqual(result["partsRead"], 5)
        self.assertEqual(result["downloadedBytes"], SIZE)
        self.assertEqual(
            costs.status(self.v)["reservedUsd"],
            costs.forecast(LIST, CARD, part_bytes=BLOCK)["onePullUsd"],
        )
        self.assertEqual(self.pull()["downloadedBytes"], 0)
        self.package.rename(self.root / "offline")
        with patch.dict(os.environ, {"PATH": ""}):
            self.v.backup(self.root / "restore")
            recovered = Vault(self.root / "restore")
            self.assertEqual(costs.status(recovered), costs.status(self.v))
            self.assertEqual(recovered.pin_status(REV)["verified"], 2)
            recovered.checkout(REV, self.root / "out")
            for key in ("Project.ml", "data/Captions.srt", "data/Sequence.mp4"):
                self.assertEqual(
                    (self.root / "out" / key).read_bytes(), (SAMPLE / key).read_bytes()
                )
            (self.v.folder(REV) / "data/Sequence.mp4").write_bytes(b"bad")
            self.assertEqual(self.v.pin_status(REV)["state"], "damaged")
            self.assertTrue(recovered.pin_status(REV)["pinned"])

    def test_dry_run_expected_version_and_limit(self):
        costs.configure(self.v, dict(CARD, monthlyPullLimitUsd="0.000020"))
        (self.package / "unlisted").write_bytes(b"other")
        plan = self.v.pull("localtest", "job", 0, True, part_bytes=BLOCK)
        self.assertEqual(plan["manifestSha256"], SEAL)
        self.assertEqual(len(plan["objects"]), 2)
        self.assertFalse(plan["coldPull"]["withinLimit"])
        self.assertFalse(plan["byteBudgetOk"])
        with self.assertRaisesRegex(ValueError, "Unexpected"):
            self.pull(expect="0" * 64)
        with self.assertRaisesRegex(ValueError, "Monthly"):
            self.pull()
        self.assertEqual(
            {u["category"] for u in costs.status(self.v)["usage"]}, {"stat", "manifest"}
        )
        self.assertFalse(self.v.revisions())

    def test_changed_list_before_publish(self):
        read = transfer.Source.manifest
        seen = []

        def changed(source):
            data = read(source)
            seen.append(data)
            return data if len(seen) == 1 else data.replace(b"review", b"change")

        with (
            patch.object(transfer.Source, "manifest", changed),
            self.assertRaisesRegex(ValueError, "manifest changed"),
        ):
            self.pull()
        self.assertEqual(self.v.pin_status(REV)["state"], "absent")
        self.assertEqual(self.pull()["reusedBytes"], SIZE)

    def test_wrong_file_directory_and_digest(self):
        obj = self.package / "data/Captions.srt"
        original = obj.read_bytes()
        obj.write_bytes(original + b"x")
        with self.assertRaisesRegex(ValueError, "size changed"):
            self.pull()
        obj.write_bytes(b"x" * len(original))
        with self.assertRaisesRegex(ValueError, "MISMATCH"):
            self.pull()
        obj.rename(self.root / "old")
        obj.mkdir()
        (obj / "other").write_bytes(original)
        with self.assertRaisesRegex(ValueError, "regular remote"):
            self.pull()
        self.assertFalse(self.v.pin_status(REV)["pinned"])
        self.assertFalse(
            (self.v.root / "staging" / ("pull-" + SEAL) / sha(original)).exists()
        )


class Objects(BaseHTTPRequestHandler):
    """Small anonymous S3 read subset. Unknown keys never return a directory listing."""

    def log_message(self, *args):
        pass

    def do_HEAD(self):
        s = self.server
        obj = s.objects.get(self.path)
        header = self.headers.get("Range")
        s.requests.append((self.command, self.path, header))
        if self.path == s.deny:
            self.send_error(403)
            return
        if obj is None:
            self.send_error(404)
            return
        start, end = 0, len(obj) - 1
        if header:
            a, b = header.removeprefix("bytes=").split("-")
            start, end = int(a), int(b) if b else end
            self.send_response(206)
            self.send_header("Content-Range", f"bytes {start}-{end}/{len(obj)}")
        else:
            self.send_response(200)
        self.send_header("Last-Modified", "Sun, 01 Jan 2023 12:00:00 GMT")
        self.send_header("Content-Length", str(end - start + 1))
        self.end_headers()
        if self.command == "GET":
            if s.drop and start >= BLOCK:
                self.close_connection = True
                return
            self.wfile.write(obj[start : end + 1])

    do_GET = do_HEAD


@unittest.skipUnless(shutil.which("rclone"), "requires rclone")
class S3Client(Workspace):
    def test_denied_interrupted_then_resumed(self):
        server = self.enterContext(ThreadingHTTPServer(("127.0.0.1", 0), Objects))
        server.objects = {
            "/bucket/job/" + key: (SAMPLE / key).read_bytes()
            for key in ("Project.ml", "data/Sequence.mp4", "data/Captions.srt")
        }
        movie = "/bucket/job/data/Sequence.mp4"
        server.requests = []
        server.deny = movie
        server.drop = False
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.shutdown)
        config = self.root / "rclone.conf"
        config.write_text(
            f"[loopback]\ntype=s3\nprovider=Other\nenv_auth=false\nendpoint=http://127.0.0.1:{server.server_port}\nregion=us-east-1\nforce_path_style=true\nno_check_bucket=true\n"
        )
        self.enterContext(
            patch.dict(
                os.environ,
                {
                    "RCLONE_CONFIG": str(config),
                    "NO_PROXY": "127.0.0.1",
                    "AWS_EC2_METADATA_DISABLED": "true",
                },
            )
        )

        def pull():
            return self.v.pull(
                "loopback", "bucket/job", SIZE, part_bytes=BLOCK, expect=SEAL
            )

        with self.assertRaisesRegex(ValueError, "Remote read failed"):
            pull()
        self.assertFalse(self.v.revisions())
        server.deny = None
        server.drop = True
        with self.assertRaisesRegex(ValueError, "Remote read failed|Incomplete remote"):
            pull()
        self.assertEqual(self.v.pin_status(REV)["state"], "absent")
        cache = self.v.root / "staging" / ("pull-" + SEAL)
        self.assertEqual((cache / sha(server.objects[movie])).stat().st_size, BLOCK)
        usage = next(
            u for u in costs.status(self.v)["usage"] if u["category"] == "media"
        )
        self.assertGreaterEqual(usage["requestedBytes"], 2 * BLOCK)
        server.drop = False
        since = len(server.requests)
        result = pull()
        self.assertTrue(result["pinned"])
        self.assertGreaterEqual(result["reusedBytes"], BLOCK)
        self.assertEqual(result["reusedBytes"] + result["downloadedBytes"], SIZE)
        offsets = [
            r
            for method, key, r in server.requests[since:]
            if key == movie and method == "GET"
        ]
        self.assertEqual(
            offsets,
            ["bytes=65536-131071", "bytes=131072-196607", "bytes=196608-223992"],
        )
        for method, key, _ in server.requests[since:]:
            self.assertIn(method, ("HEAD", "GET"))
            self.assertIn(key, {*server.objects, "/bucket/job"})
