"""Temporary local issuer and SCIM user lifecycle tests."""

import os
import secrets
import subprocess
import tempfile
import time
from pathlib import Path
from unittest import TestCase, main
from unittest.mock import patch

import jwt
from cryptography.hazmat.primitives.asymmetric import rsa
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat

import media
import review
import review_fixture
from store import Vault
from test_studio import BIN, sample


class Workforce(TestCase):
    def test_scim_and_issuer(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            sample(root)
            subprocess.run(
                [BIN, "oml", "export", "job.json", "pkg"],
                cwd=root,
                capture_output=True,
                check=True,
            )
            vault = Vault(root / "vault")
            rev = vault.publish(root / "pkg/Project.ml")["revision"]
            media.index(vault, rev)
            fid = media.search(vault, rev, "private.mov")[0]["fid"]
            key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
            pub = root / "test.pem"
            pub.write_bytes(
                key.public_key().public_bytes(
                    Encoding.PEM, PublicFormat.SubjectPublicKeyInfo
                )
            )
            secret = secrets.token_urlsafe(32)
            issuer = "https://issuer.example.org"
            with patch.dict(
                os.environ,
                {
                    "KEHPT_SCIM_SECRET": secret,
                    "KEHPT_OIDC_ISSUER": issuer,
                    "KEHPT_OIDC_AUDIENCE": "studio",
                    "KEHPT_OIDC_PUBLIC_KEY": str(pub),
                },
            ):
                app = review_fixture.application(self, vault)
            with review_fixture.client(app) as client:
                headers = {"Authorization": "Bearer " + secret}
                url = "/scim/v2/Users"
                account = {"userName": "editor"}
                self.assertEqual(client.post(url, json=account).status_code, 403)
                self.assertEqual(
                    client.post(url, json=account, headers=headers).status_code, 201
                )
                invite = review.invite(vault, rev, [fid], subject="editor")
                data = {"token": invite["fragment"][1:]}
                claims = {
                    "iss": issuer,
                    "aud": "studio",
                    "iat": int(time.time()),
                    "exp": int(time.time()) + 600,
                    "sub": "editor",
                }
                for changes, status in [
                    ({"sub": "other"}, 403),
                    ({"aud": "wrong"}, 403),
                    ({"exp": 1}, 403),
                    ({"iss": "https://other.example.org"}, 403),
                    ({"iat": claims["iat"] + 60}, 403),
                    ({"nbf": claims["iat"] + 60}, 403),
                    ({}, 200),
                ]:
                    signed = jwt.encode(claims | changes, key, algorithm="RS256")
                    result = client.post(
                        "/session",
                        json=data,
                        headers={"Authorization": "Bearer " + signed, "x-kehpt": "1"},
                    )
                    self.assertEqual(result.status_code, status)
                self.assertEqual(client.get("/collection").status_code, 200)
                self.assertEqual(
                    client.put(
                        url + "/editor",
                        json=account | {"active": False},
                        headers=headers,
                    ).status_code,
                    200,
                )
                self.assertEqual(client.get("/collection").status_code, 403)


if __name__ == "__main__":
    main()
