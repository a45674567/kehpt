"""Explicit mutual TLS for a single private IPv4 endpoint. No discovery or fallback."""

import ipaddress
import os
import ssl
import stat
from pathlib import Path

from store import require

LOCAL = "127.0.0.1"
NETWORKS = tuple(
    ipaddress.ip_network(cidr)
    for cidr in ("10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16")
)


def options(parser):
    parser.add_argument(
        "--host",
        default=LOCAL,
        help="Coordinator private IPv4 address. Requires --tls-dir outside 127.0.0.1",
    )
    parser.add_argument(
        "--tls-dir",
        type=Path,
        help="Enable mutual TLS with ca.pem, cert.pem and key.pem",
    )


def credentials(host, directory):
    address = ipaddress.IPv4Address(host)
    require(
        str(address) == host
        and (host == LOCAL or any(address in net for net in NETWORKS)),
        "Use 127.0.0.1 or a private IPv4 address",
    )
    if directory is None:
        require(host == LOCAL, "Private network sync requires --tls-dir on both ends")
        return None
    folder = Path(directory)
    meta = folder.lstat()
    require(
        stat.S_ISDIR(meta.st_mode)
        and meta.st_uid == os.getuid()
        and not meta.st_mode & 0o077,
        "Use an owned private TLS directory (0700)",
    )
    files = tuple(folder / name for name in ("ca.pem", "cert.pem", "key.pem"))
    for file in files:
        meta = file.lstat()
        require(
            stat.S_ISREG(meta.st_mode)
            and meta.st_uid == os.getuid()
            and not meta.st_mode & 0o022,
            "Use regular owned TLS files without group or other write access",
        )
    key_meta = files[2].lstat()
    require(
        not key_meta.st_mode & 0o077 and key_meta.st_nlink == 1,
        "Use an unshared private key (0600)",
    )
    return files


def client_context(host, directory):
    files = credentials(host, directory)
    if files is None:
        return None
    ca, cert, key = files
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    context.minimum_version = ssl.TLSVersion.TLSv1_2
    context.load_verify_locations(cafile=ca)
    context.load_cert_chain(cert, key, password=lambda: "")
    return context


def server_options(host, directory):
    files = credentials(host, directory)
    if files is None:
        return {}
    ca, cert, key = files
    return {
        "ssl_ca_certs": str(ca),
        "ssl_certfile": str(cert),
        "ssl_keyfile": str(key),
        "ssl_cert_reqs": ssl.CERT_REQUIRED,
        "ssl_version": ssl.PROTOCOL_TLS_SERVER,
    }
