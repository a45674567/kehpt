"""Real FFmpeg fixtures for proxy timing, verified retries and damaged sources."""

import json
import subprocess
import sys
import tempfile
import unittest
from fractions import Fraction
from pathlib import Path
from unittest.mock import patch

import catalogue
import media
import review
import review_fixture
import timing
from store import HERE, Vault
from test_studio import BIN


def fixture(path):
    # The source has a 2-second origin, delayed audio and two video cadences.
    subprocess.run(
        [
            "ffmpeg",
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=duration=3:size=192x128:rate=25",
            "-itsoffset",
            "0.35",
            "-f",
            "lavfi",
            "-i",
            "sine=duration=2:sample_rate=48000",
            "-vf",
            "select='if(lt(t,1),1,not(mod(n,3)))'",
            "-fps_mode",
            "vfr",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-output_ts_offset",
            "2",
            "-timecode",
            "01:02:03:04",
            "-metadata",
            "title=PrivateTitle",
            str(path),
        ],
        check=True,
    )


class Timeline(unittest.TestCase):
    def setUp(self):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        self.root = Path(d.name)
        self.v = Vault(self.root / "vault")
        self.clip = self.root / "scene.mov"
        fixture(self.clip)

    def publish(self, *names, folder="one", parent=None):
        job = self.root / "job.json"
        job.write_text(
            json.dumps(
                {
                    "purpose": "archive",
                    "files": [{"path": name, "role": "original"} for name in names],
                }
            )
        )
        args = [BIN, "oml", "export", job, folder]
        if parent:
            args += ["--parent", parent + "/Project.ml"]
        subprocess.run(args, cwd=self.root, check=True, capture_output=True)
        rev = self.v.publish(self.root / folder / "Project.ml")["revision"]
        return rev, media.search(self.v, rev, self.clip.name)[0]["fid"]

    def info(self, rev, fid):
        with self.v.connect() as db:
            return json.loads(
                db.execute(
                    "SELECT info FROM assets WHERE rev=? AND fid=?", (rev, fid)
                ).fetchone()[0]
            )

    def test_every_vfr_frame_and_audio_offset(self):
        rev, fid = self.publish(self.clip.name)
        result = media.index(self.v, rev)
        self.assertEqual(result["failed"], [])
        info = self.info(rev, fid)
        clock = info["timeline"]
        self.assertEqual(
            catalogue.metadata(self.v, rev, fid)["resolved"]["timecode"]["value"],
            "01:02:03:04",
        )
        self.assertEqual(clock["frames"], 41)
        self.assertEqual(Fraction(clock["maxDrift"]), 0)
        audio = clock["audio"]
        self.assertGreater(Fraction(audio["sourceOffset"]), Fraction(3, 10))
        self.assertLessEqual(
            abs(Fraction(audio["proxyOffset"]) - Fraction(audio["sourceOffset"])),
            Fraction(audio["tolerance"]),
        )
        proxy = self.v.root / "renders" / info["render"] / "proxy.mp4"
        tags = json.dumps(timing.probe(proxy))
        self.assertNotIn("PrivateTitle", tags)
        self.assertNotIn("01:02:03:04", tags)
        # Independent answer key from the generation filter, including every held frame.
        frames = [i * 40 for i in range(75) if i < 25 or i % 3 == 0]
        for n, start in enumerate(frames):
            end = frames[n + 1] if n + 1 < len(frames) else 2920
            for ms in (start, end - 1):
                answer = timing.locate(self.v, rev, fid, ms)
                self.assertEqual(answer["frame"], n)
                self.assertEqual(
                    Fraction(answer["sourceSeconds"]), 2 + Fraction(start, 1000)
                )
                self.assertEqual(
                    answer["proxyPts"] * Fraction(answer["proxyTimeBase"]),
                    Fraction(start, 1000),
                )
        for ms in (-1, 2920):
            with self.assertRaises(ValueError):
                timing.locate(self.v, rev, fid, ms)
        hit = json.loads(
            subprocess.check_output(
                [
                    sys.executable,
                    HERE / "studio.py",
                    "--vault",
                    self.v.root,
                    "locate",
                    rev,
                    fid,
                    "1110",
                    "--png",
                    self.root / "answer.png",
                ]
            )
        )
        self.assertEqual(hit["frame"], 25)
        self.assertEqual(hit["sourceSeconds"], "77/25")
        independently_sought = subprocess.check_output(
            [
                "ffmpeg",
                "-nostdin",
                "-v",
                "error",
                "-ss",
                "1.08",
                "-i",
                self.clip,
                "-map",
                "0:v:0",
                "-frames:v",
                "1",
                "-f",
                "image2pipe",
                "-c:v",
                "png",
                "-",
            ]
        )
        self.assertEqual((self.root / "answer.png").read_bytes(), independently_sought)
        for unsuitable in (
            self.root / "answer.png",
            self.v.root / "inside.png",
            self.root / "fake.jpg",
        ):
            with self.assertRaises(ValueError):
                timing.save_frame(self.v, hit, unsuitable)

    def test_corruption_repair_and_no_unverified_playback(self):
        rev, fid = self.publish(self.clip.name)
        self.assertEqual(media.index(self.v, rev)["failed"], [])
        info = self.info(rev, fid)
        folder = self.v.root / "renders" / info["render"]
        ticket = review.invite(self.v, rev, [fid])
        with review_fixture.client(
            review_fixture.application(self, self.v), headers={"x-kehpt": "1"}
        ) as client:
            self.assertEqual(
                client.post(
                    "/session", json={"token": ticket["fragment"][1:]}
                ).status_code,
                200,
            )
            url = f"/media/{fid}/video"
            self.assertEqual(client.get(url).status_code, 200)
            proxy = folder / "proxy.mp4"
            proxy.write_bytes(b"z" * proxy.stat().st_size)
            self.assertEqual(client.get(url).status_code, 403)
            with self.assertRaises(ValueError):
                timing.locate(self.v, rev, fid, 0)
            self.assertEqual(
                media.index(self.v, rev), {"indexed": 1, "reused": 0, "failed": []}
            )
            self.assertEqual(client.get(url).status_code, 200)
        (folder / "frames.bin").write_bytes(b"partial")
        with self.assertRaises(ValueError):
            timing.locate(self.v, rev, fid, 1110)
        media.index(self.v, rev)
        self.assertEqual(timing.locate(self.v, rev, fid, 1110)["frame"], 25)
        self.assertEqual(self.v.check(rev)["verified"], 1)

    def test_interrupted_encoder_keeps_completed_sibling(self):
        second = self.root / "second.mp4"
        subprocess.run(
            [
                "ffmpeg",
                "-v",
                "error",
                "-i",
                self.clip,
                "-vf",
                "hue=s=0",
                "-an",
                "-c:v",
                "libx264",
                second,
            ],
            check=True,
        )
        rev, fid = self.publish(self.clip.name, second.name)
        real = media.tool
        stopped = []

        def interrupt(*args):
            if args[-1].endswith("/proxy.mp4") and any(
                a.endswith("/second.mp4") for a in args
            ):
                # Kill only this test's throttled encoder as soon as it writes a frame.
                command = list(args)
                command[1:1] = ["-progress", "pipe:1", "-re"]
                with subprocess.Popen(
                    command, stdout=subprocess.PIPE, stderr=subprocess.PIPE
                ) as proc:
                    try:
                        stopped.append(proc.stdout.readline())
                    finally:
                        proc.kill()
                        proc.wait(timeout=5)
                raise subprocess.CalledProcessError(proc.returncode, command)
            return real(*args)

        with patch("media.tool", side_effect=interrupt):
            result = media.index(self.v, rev)
        self.assertTrue(stopped[0].startswith(b"frame="))
        self.assertEqual(result["indexed"], 1)
        self.assertEqual(len(result["failed"]), 1)
        self.assertEqual(timing.locate(self.v, rev, fid, 0)["frame"], 0)
        self.assertEqual(len(list((self.v.root / "renders").iterdir())), 1)
        retry = media.index(Vault(self.v.root), rev)
        self.assertEqual(retry, {"indexed": 2, "reused": 1, "failed": []})
        self.assertEqual(
            len(list((self.v.root / "renders").glob("*/complete.json"))), 2
        )

    def test_damaged_codec_returns_partial_status(self):
        (self.root / "bad.mov").write_bytes(b"invalid camera data")
        rev, fid = self.publish("bad.mov", self.clip.name)
        p = subprocess.run(
            [sys.executable, HERE / "studio.py", "--vault", self.v.root, "index", rev],
            check=False,
            capture_output=True,
            text=True,
        )
        self.assertEqual(p.returncode, 2, p.stderr)
        out = json.loads(p.stdout)
        self.assertEqual(len(out["failed"]), 1)
        self.assertEqual(out["indexed"], 1)
        self.assertEqual(timing.locate(self.v, rev, fid, 0)["frame"], 0)
        with self.assertRaises(ValueError):
            review.invite(self.v, rev, [out["failed"][0]["file"]])

    def test_changed_colour_creates_independent_cache(self):
        old, fid = self.publish(self.clip.name)
        self.assertEqual(media.index(self.v, old)["indexed"], 1)
        old_info = self.info(old, fid)
        self.clip.rename(self.root / "before.mov")
        subprocess.run(
            [
                "ffmpeg",
                "-v",
                "error",
                "-i",
                self.root / "before.mov",
                "-vf",
                "hue=s=0",
                "-c:v",
                "libx264",
                "-c:a",
                "copy",
                self.clip,
            ],
            check=True,
        )
        new, new_id = self.publish(self.clip.name, folder="two", parent="one")
        self.assertNotEqual(new_id, fid)
        result = media.index(self.v, new)
        self.assertEqual(result, {"indexed": 1, "reused": 0, "failed": []})
        current = self.info(new, new_id)
        self.assertNotEqual(old_info["render"], current["render"])
        self.assertNotEqual(
            old_info["artifacts"]["poster.jpg"], current["artifacts"]["poster.jpg"]
        )
        self.assertEqual(timing.locate(self.v, old, fid, 0)["frame"], 0)


if __name__ == "__main__":
    unittest.main()
