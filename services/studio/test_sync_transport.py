"""End-to-end TLS checks with disposable certificates and a real Studio listener."""

import socket
import ssl
import subprocess
import tempfile
import time
import unittest
from contextlib import contextmanager
from pathlib import Path

import httpx

import review
import sync_client
import sync_server
import sync_transport
from drills.certificates import issue
from rehearse_sync import KEY, SAMPLE, cli, command
from store import Vault, sha


@contextmanager
def listener(workspace, credentials):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    with subprocess.Popen(
        [
            *command(workspace, server=True),
            "serve",
            "--tls-dir",
            credentials,
            "--port",
            str(port),
        ],
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    ) as process:
        try:
            for _ in range(150):
                if process.poll() is not None:
                    raise RuntimeError("TLS coordinator stopped")
                try:
                    with socket.create_connection(("127.0.0.1", port), timeout=1):
                        break
                except OSError:
                    time.sleep(0.05)
            else:
                raise RuntimeError("TLS coordinator timed out")
            yield port
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()


class Transport(unittest.TestCase):
    def test_plaintext_restricted_to_loopback(self):
        for fn in (sync_transport.server_options, sync_transport.client_context):
            self.assertFalse(fn("127.0.0.1", None))
            for address in ("10.1.2.3", "172.16.15.3", "192.168.0.7"):
                with self.assertRaisesRegex(ValueError, "tls-dir"):
                    fn(address, None)
            for address in (
                "0.0.0.0",
                "8.8.8.8",
                "localhost",
                "::",
                "127.0.0.1/path",
                "127.0.0.1:90",
            ):
                with self.assertRaises(ValueError):
                    fn(address, Path("/unused"))

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name)
        self.server = self.work / "hub-tls"
        self.editor = self.work / "editor-tls"

    def identities(self, ip="127.0.0.1"):
        issue(self.work, self.server, self.editor, ip)
        self.hub = Vault(self.work / "hub")
        self.local = self.work / "local"
        self.ticket = self.work / "ticket"
        base = self.hub.publish(SAMPLE / "Project.ml")["revision"]
        review.change(self.hub, "person", "operator", True)
        sync_server.issue(self.hub, base, KEY, "operator", self.ticket)
        self.info = sync_client.ticket(self.ticket)

    def test_permissions_and_missing_credentials(self):
        self.identities()
        credentials = self.editor
        key = credentials / "key.pem"
        credentials.chmod(0o755)
        with self.assertRaisesRegex(ValueError, "0700"):
            sync_transport.client_context("127.0.0.1", credentials)
        credentials.chmod(0o700)
        key.chmod(0o644)
        with self.assertRaisesRegex(ValueError, "0600"):
            sync_transport.server_options("10.0.0.1", credentials)
        key.chmod(0o600)
        other = key.rename(self.work / "other")
        with self.assertRaises(FileNotFoundError):
            sync_transport.client_context("127.0.0.1", credentials)
        key.symlink_to(other)
        with self.assertRaises(ValueError):
            sync_transport.client_context("127.0.0.1", credentials)

    def test_server_address_must_match(self):
        self.identities("10.1.2.3")
        with listener(self.hub.root, self.server) as port:
            client = sync_client.Client(self.info, port, tls_dir=self.editor)
            with self.assertRaisesRegex(ValueError, "Secure sync failed") as caught:
                client.status()
            self.assertIn("IP address mismatch", str(caught.exception.__cause__))
            failed = subprocess.run(
                [
                    *command(self.local),
                    "status",
                    self.ticket,
                    "--port",
                    str(port),
                    "--tls-dir",
                    self.editor,
                ],
                check=False,
                timeout=30,
                capture_output=True,
            )
            self.assertEqual(failed.returncode, 1)
            self.assertIn(b"Secure sync failed", failed.stderr)
            self.assertNotIn(self.info["secret"].encode(), failed.stderr)

    def test_client_certificate_and_ticket_both_required(self):
        self.identities()
        other = self.work / "untrusted"
        other.mkdir()
        issue(other, other / "server", other / "editor", "127.0.0.1")
        with listener(self.hub.root, self.server) as port:
            client = sync_client.Client(self.info, port, tls_dir=self.editor)
            self.assertEqual(client.status()["state"], "open")
            uncredentialed = ssl.create_default_context(
                cafile=str(self.editor / "ca.pem")
            )
            for include_foreign_cert in (False, True):
                if include_foreign_cert:
                    uncredentialed.load_cert_chain(
                        other / "editor/cert.pem", other / "editor/key.pem"
                    )
                with (
                    httpx.Client(
                        verify=uncredentialed, trust_env=False, timeout=5
                    ) as probe,
                    self.assertRaises(httpx.TransportError),
                ):
                    probe.get(client.url + "submission", headers=client.headers)
            wrong = dict(self.info, secret="0" * 64)
            with self.assertRaisesRegex(ValueError, "403"):
                sync_client.Client(wrong, port, tls_dir=self.editor).status()
            with self.assertRaisesRegex(ValueError, "Secure sync failed"):
                sync_client.Client(self.info, port, tls_dir=other / "editor").status()
            sync_server.revoke(self.hub, self.info["id"])
            with self.assertRaisesRegex(ValueError, "403"):
                client.status()

    def test_cli_transfer_and_replay(self):
        self.identities()
        working = self.work / "working.srt"
        with listener(self.hub.root, self.server) as port:
            args = ("--port", port, "--host", "127.0.0.1", "--tls-dir", self.editor)
            cli(self.local, "fetch", self.ticket, working, *args)
            self.assertEqual(working.read_bytes(), (SAMPLE / KEY).read_bytes())
        draft = working.read_bytes().replace(b"colour", b"color")
        working.write_bytes(draft)
        cli(self.local, "queue", self.ticket, working)
        with listener(self.hub.root, self.server) as port:
            args = ("--port", port, "--tls-dir", self.editor)
            receipt = cli(self.local, "push", self.ticket, *args)
            self.assertEqual(receipt["digest"], sha(draft))
            self.assertEqual(receipt, cli(self.local, "push", self.ticket, *args))
            self.assertEqual(receipt, cli(self.local, "status", self.ticket, *args))
        self.assertEqual(len(self.hub.revisions()), 2)
