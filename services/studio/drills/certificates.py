"""Disposable identities for synthetic drills only. The issuer never enters a guest."""

import ipaddress
import shutil
import subprocess
from pathlib import Path


def openssl(*args):
    subprocess.run(
        ["openssl", *args],
        check=True,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        stdin=subprocess.DEVNULL,
    )


def issue(work: Path, server: Path, editor: Path, host: str):
    address = ipaddress.IPv4Address(host)
    issuer = work / "issuer"
    issuer.mkdir(mode=0o700)
    key = issuer / "ca.key"
    ca = issuer / "ca.pem"
    generate = ["-nodes", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1"]
    openssl(
        "req",
        "-x509",
        "-new",
        *generate,
        "-days",
        "1",
        "-subj",
        "/CN=Temporary Studio trial CA",
        "-addext",
        "basicConstraints=critical,CA:TRUE,pathlen:0",
        "-addext",
        "keyUsage=critical,keyCertSign,cRLSign",
        "-keyout",
        key,
        "-out",
        ca,
    )
    for folder, purpose in ((server, "serverAuth"), (editor, "clientAuth")):
        folder.mkdir(mode=0o700)
        shutil.copyfile(ca, folder / "ca.pem")
        csr = issuer / (purpose + ".csr")
        ext = issuer / (purpose + ".ext")
        openssl(
            "req",
            "-new",
            *generate,
            "-subj",
            "/CN=Studio trial " + purpose,
            "-keyout",
            folder / "key.pem",
            "-out",
            csr,
        )
        (folder / "key.pem").chmod(0o600)
        ext.write_text(
            "basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature\nextendedKeyUsage="
            + purpose
            + "\n"
            + (f"subjectAltName=IP:{address}\n" if folder == server else "")
        )
        openssl(
            "x509",
            "-req",
            "-in",
            csr,
            "-CA",
            ca,
            "-CAkey",
            key,
            "-CAcreateserial",
            "-days",
            "1",
            "-extfile",
            ext,
            "-out",
            folder / "cert.pem",
        )
