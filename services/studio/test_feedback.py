"""Exercise comment delivery without network services or third-party data."""

import base64
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from uuid import uuid4

import demo
import feedback
import media
import review
import review_fixture
import verify_delivery
from store import HERE, Vault, sha


def upload(data=b"Colour note", name="grade.txt"):
    return {"name": name, "data": base64.b64encode(data).decode()}


def comment(**kw):
    return dict(
        {
            "id": uuid4().hex,
            "kind": "comment",
            "body": "Please check the transition",
            "start_ms": 400,
            "end_ms": 520,
        },
        **kw,
    )


class Feedback(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.v = Vault(self.root / "vault")
        self.rev = self.v.publish(HERE.parents[1] / "examples/oml-review/Project.ml")[
            "revision"
        ]
        media.index(self.v, self.rev)
        self.fid = media.search(self.v, self.rev, "Sequence.mp4")[0]["fid"]
        self.url = "/notes/" + self.fid
        self.api = review_fixture.application(self, self.v)

    def login(self, grant):
        c = review_fixture.client(self.api, headers={"x-kehpt": "1"})
        self.addCleanup(c.close)
        self.assertEqual(
            c.post("/session", json={"token": grant["fragment"][1:]}).status_code, 200
        )
        return c

    def client(self, role="reviewer", **options):
        return self.login(review.invite(self.v, self.rev, [self.fid], role, **options))

    def link(self, n):
        return f"/attachments/{self.fid}/" + n["id"]

    def cli(self, *args):
        return json.loads(
            subprocess.check_output(
                [sys.executable, HERE / "studio.py", "--vault", self.v.root, *args]
            )
        )

    @unittest.skipUnless(os.getenv("KEHPT_REVIEW_BIN"), "needs both servers")
    def test_session_and_retry_across_servers(self):
        # Present each server with a session and note issued by the other.
        other = review.app(self.v)
        grant = review.invite(
            self.v, self.rev, [self.fid], "reviewer", attachments=True, handle="editor"
        )
        with (
            review_fixture.client(other, headers={"x-kehpt": "1"}) as ref,
            review_fixture.client(self.api, headers={"x-kehpt": "1"}) as native,
        ):
            for sender, receiver in ((ref, native), (native, ref)):
                result = sender.post("/session", json={"token": grant["fragment"][1:]})
                self.assertEqual(result.status_code, 200)
                cookie = result.cookies["kehpt_session"]
                receiver.cookies.clear()
                receiver.cookies.set("kehpt_session", cookie)
                event = comment(
                    attachment=upload(), mention="editor", region=[0, 1e-5, 0.2, 0.3]
                )
                for client in (sender, receiver):
                    self.assertEqual(client.post(self.url, json=event).status_code, 200)
                    self.assertEqual(
                        client.get(self.link(event)).content, b"Colour note"
                    )
                self.assertEqual(receiver.post("/logout", json={}).status_code, 200)
                self.assertEqual(sender.get("/collection").status_code, 403)
                sender.cookies.clear()
                receiver.cookies.clear()
        with self.v.connect() as db:
            for table in ("notes", "attachments", "mentions", "outbox"):
                self.assertEqual(
                    db.execute(f"SELECT count(*) FROM {table}").fetchone()[0], 2
                )

    def test_access_delivery_and_event_retries(self):
        editor = self.cli(
            "invite",
            self.rev,
            "--files",
            self.fid,
            "--role",
            "viewer",
            "--handle",
            "@Editor",
            "--attachments",
        )
        receiver = self.login(editor)
        with self.assertRaises(ValueError):
            self.client(handle="editor")
        sender = self.client(attachments=True)
        old = self.client()
        n = comment(attachment=upload(), mention="@EDITOR")
        self.assertEqual(old.post(self.url, json=n).status_code, 403)
        self.assertEqual(receiver.post(self.url, json=n).status_code, 403)
        for _ in range(2):
            self.assertEqual(sender.post(self.url, json=n).status_code, 200)
        for edit in (
            {"attachment": upload(b"other")},
            {"attachment": None},
            {"mention": None},
            {"mention": "new"},
        ):
            self.assertEqual(
                sender.post(self.url, json=dict(n, **edit)).status_code, 409
            )
        self.assertEqual(
            receiver.get("/mentions").json(),
            [{"fid": self.fid, "id": n["id"], "start_ms": 400}],
        )
        self.assertTrue(receiver.get(self.url).json()[0]["mentioned"])
        self.assertFalse(sender.get(self.url).json()[0]["mentioned"])
        self.assertNotIn("editor", sender.get(self.url).text)
        self.assertNotIn("attachment", old.get(self.url).text)
        self.assertEqual(old.get(self.link(n)).status_code, 403)
        self.assertEqual(receiver.get("/attachments/other/" + n["id"]).status_code, 403)
        url = self.link(n)
        response = receiver.get(url)
        self.assertEqual(response.content, b"Colour note")
        self.assertEqual(response.headers["content-type"], "application/octet-stream")
        self.assertIn("attachment;", response.headers["content-disposition"])
        self.assertIn("no-store", response.headers["cache-control"])
        self.assertEqual(
            sha(response.content),
            receiver.get(self.url).json()[0]["attachment"]["sha256"],
        )
        review.change(self.v, "grant", editor["id"], False)
        for path in (url, "/mentions", self.url):
            self.assertEqual(receiver.get(path).status_code, 403)
        self.assertEqual(sender.post(self.url, json=n).status_code, 200)
        self.assertEqual(
            sender.post(self.url, json=comment(mention="editor")).status_code, 422
        )
        with self.v.connect() as db:
            events = db.execute("SELECT body FROM outbox").fetchall()
            self.assertEqual(len(events), 1)
            for secret in ("editor", "Colour note", "grade.txt"):
                self.assertNotIn(secret, events[0][0])

    def test_private_reply_and_recovery(self):
        a = self.client("staff", attachments=True)
        b = self.client("staff", attachments=True, handle="team")
        guest = self.client(attachments=True, handle="guest")
        parent = comment(internal=True)
        self.assertEqual(a.post(self.url, json=parent).status_code, 200)
        n = comment(
            parent=parent["id"],
            internal=True,
            attachment=upload(b"Private file"),
            mention="team",
        )
        self.assertEqual(
            a.post(self.url, json=dict(n, mention="guest")).status_code, 422
        )
        self.assertEqual(
            a.post(self.url, json=dict(n, internal=False)).status_code, 403
        )
        self.assertEqual(a.post(self.url, json=n).status_code, 200)
        self.assertEqual(guest.get(self.url).json(), [])
        self.assertEqual(guest.get("/mentions").json(), [])
        self.assertEqual(guest.get(self.link(n)).status_code, 403)
        self.assertEqual(b.get(self.link(n)).content, b"Private file")
        self.assertEqual(b.get("/mentions").json()[0]["id"], n["id"])
        self.v.backup(self.root / "backup")
        restored = Vault(self.root / "backup")
        with restored.connect() as db:
            for table in ("grants", "sessions", "review_handles", "mentions", "outbox"):
                self.assertEqual(
                    db.execute(f"SELECT count(*) FROM {table}").fetchone()[0], 0
                )
        media.index(restored, self.rev)
        self.api = review_fixture.application(self, restored)
        reissued = self.login(
            review.invite(
                restored, self.rev, [self.fid], "staff", attachments=True, handle="team"
            )
        )
        self.assertEqual(reissued.get("/mentions").json(), [])
        self.assertEqual(reissued.get(self.link(n)).content, b"Private file")

    def test_export_and_damage(self):
        operator = self.client("staff", attachments=True, handle="editor")
        public = comment(attachment=upload(), mention="editor")
        private = comment(
            internal=True, attachment=upload(b"Staff only", "internal.txt")
        )
        for n in (public, private):
            self.assertEqual(operator.post(self.url, json=n).status_code, 200)
        default = self.root / "plain"
        self.assertEqual(
            self.cli("handover", self.rev, default)["attachmentsOmitted"], 1
        )
        self.assertFalse((default / "Attachments").exists())
        self.assertNotIn("grade.txt", (default / "Feedback.json").read_text())
        full = self.root / "full"
        receipt = self.cli("handover", self.rev, full, "--attachments")
        self.assertEqual(receipt["attachments"], 1)
        expected = sha((full / "Receipt.json").read_bytes())
        checked = json.loads(
            subprocess.check_output(
                [
                    sys.executable,
                    "-B",
                    "-S",
                    HERE / "verify_delivery.py",
                    full,
                    "--receipt-sha256",
                    expected,
                ],
                env={"PATH": ""},
                cwd=self.root,
            )
        )
        self.assertEqual(checked["verifiedAttachments"], 1)
        self.assertEqual(verify_delivery.verify(default)["attachmentsOmitted"], 1)
        with self.assertRaises(ValueError):
            verify_delivery.verify(full, "0" * 64)
        extra = full / "Attachments/extra.txt"
        extra.write_bytes(b"unlisted")
        with self.assertRaises(ValueError):
            verify_delivery.verify(full)
        extra.rename(self.root / "outside.txt")
        raw = (full / "Feedback.json").read_bytes()
        self.assertEqual(receipt["feedbackSha256"], sha(raw))
        for secret in (b"internal.txt", b"editor", private["id"].encode()):
            self.assertNotIn(secret, raw)
        item = json.loads(raw)["events"][0]["attachment"]
        self.assertEqual(list((full / "Attachments").iterdir()), [full / item["path"]])
        self.assertEqual(sha((full / item["path"]).read_bytes()), item["sha256"])
        (full / item["path"]).write_bytes(b"other")
        with self.assertRaisesRegex(ValueError, "Digest mismatch"):
            verify_delivery.verify(full)
        (full / item["path"]).rename(self.root / "original.txt")
        (full / item["path"]).symlink_to(self.root / "original.txt")
        with self.assertRaises((ValueError, OSError)):
            verify_delivery.verify(full)
        with self.v.connect() as db:
            db.execute(
                "UPDATE attachments SET data=? WHERE note=?", (b"broken", public["id"])
            )
        self.assertEqual(operator.get(self.link(public)).status_code, 403)
        with self.assertRaisesRegex(ValueError, "verification"):
            self.v.backup(self.root / "bad-backup")
        self.assertFalse((self.root / "bad-backup/backup.complete").exists())
        with self.assertRaisesRegex(ValueError, "verification"):
            review.handover(
                self.v, self.rev, self.root / "bad-export", attachments=True
            )
        self.assertFalse((self.root / "bad-export/Receipt.json").exists())

    def test_limits_and_atomicity(self):
        a = self.client(attachments=True)
        for data in (
            upload(b""),
            upload(b"\xff"),
            upload(b"abc", "../x.txt"),
            upload(b"fake", "photo.jpg"),
            upload(b"1", "x.html"),
            upload(b"1", "image.png"),
            upload(b"1", "ref.txt.exe"),
            {"name": "ref.txt", "data": "!!!"},
        ):
            self.assertEqual(
                a.post(self.url, json=comment(attachment=data)).status_code, 422
            )
        for name in ("nobody", "@", "a b"):
            self.assertEqual(
                a.post(
                    self.url, json=comment(attachment=upload(), mention=name)
                ).status_code,
                422,
            )
        self.assertEqual(
            a.post(
                self.url,
                json=comment(attachment=upload(b"a" * (feedback.MAX_FILE + 1))),
            ).status_code,
            422,
        )
        self.assertEqual(
            a.post(
                self.url, json=comment(body="x" * feedback.MAX_NOTE_REQUEST)
            ).status_code,
            413,
        )
        # Exercise the real quota in either implementation. Seed the existing
        # bytes without sending sixteen large requests over the test connection.
        with self.v.connect() as db:
            db.execute(
                """INSERT INTO notes SELECT 'seed',rev,?,'digest',id,'comment','seed',
                0,0,'null',NULL,0,0 FROM grants""",
                (self.fid,),
            )
            db.execute(
                "INSERT INTO attachments VALUES('seed','seed.txt','digest',zeroblob(?))",
                (feedback.MAX_PER_GRANT - 4,),
            )
        self.assertEqual(
            a.post(self.url, json=comment(attachment=upload())).status_code, 413
        )
        with self.v.connect() as db:
            db.execute("DELETE FROM attachments WHERE note='seed'")
            db.execute("DELETE FROM notes WHERE id='seed'")
        with self.v.connect() as db:
            for table in ("notes", "attachments", "mentions", "outbox"):
                self.assertEqual(
                    db.execute(f"SELECT count(*) FROM {table}").fetchone()[0], 0
                )
        poster = next((self.v.root / "renders").glob("*/poster.jpg")).read_bytes()
        bars = (
            HERE.parents[1] / "standards/open-media-list/examples/still/data/bars.png"
        ).read_bytes()
        for data in (
            upload(bars, "bars.png"),
            upload(poster, "shot.JPG"),
            upload(b"a" * feedback.MAX_FILE),
        ):
            n = comment(attachment=data)
            self.assertEqual(a.post(self.url, json=n).status_code, 200)
            self.assertEqual(
                a.get(self.link(n)).content, base64.b64decode(data["data"])
            )

    def test_expired_mention_keeps_no_delivery_rights(self):
        grant = review.invite(
            self.v, self.rev, [self.fid], handle="assistant", attachments=True, hours=1
        )
        target = self.login(grant)
        sender = self.client(attachments=True)
        n = comment(attachment=upload(), mention="assistant")
        self.assertEqual(sender.post(self.url, json=n).status_code, 200)
        with self.v.connect() as db:
            db.execute("UPDATE grants SET expires=0 WHERE id=?", (grant["id"],))
        self.assertEqual(target.get("/mentions").status_code, 403)
        self.assertEqual(target.get(self.link(n)).status_code, 403)
        self.assertEqual(
            sender.post(self.url, json=comment(mention="assistant")).status_code,
            422,
        )
        self.assertEqual(len(sender.get(self.url).json()), 1)

    def test_cross_revision_and_offboarding(self):
        rev, fid, _, _ = demo.comparison(self.v, self.root)
        review.change(self.v, "person", "editor-id", True)
        original = self.client(attachments=True, handle="editor", subject="editor-id")
        author = self.client(attachments=True)
        child = self.login(
            review.invite(
                self.v,
                rev,
                [fid],
                "reviewer",
                attachments=True,
                comparisons=[(fid, self.rev, self.fid)],
            )
        )
        n = comment(mention="editor", attachment=upload())
        self.assertEqual(child.post("/notes/" + fid, json=n).status_code, 422)
        self.assertEqual(author.post(self.url, json=n).status_code, 200)
        self.assertEqual(child.get(self.link(n)).status_code, 403)
        self.assertEqual(child.get(f"/attachments/{fid}/" + n["id"]).status_code, 403)
        review.change(self.v, "person", "editor-id", False)
        self.assertEqual(original.get("/mentions").status_code, 403)
        self.assertEqual(
            author.post(self.url, json=comment(mention="editor")).status_code, 422
        )


if __name__ == "__main__":
    unittest.main()
