"""Assemble a disposable Linux initramfs for the Studio fault drill. No host mounts."""

import importlib.util
import lzma
import re
import shutil
import subprocess
import sys
import sysconfig
from pathlib import Path

HERE = Path(__file__).resolve().parent
INIT = """#!/bin/busybox sh
set -e
/bin/busybox --install -s /bin
export PATH=/bin
mount -t devtmpfs devtmpfs /dev
mount -t proc proc /proc
mount -t sysfs sysfs /sys
for name in failover net_failover virtio_net virtio_blk; do
  if [ -f /$name.ko ]; then insmod /$name.ko; fi
done
ip link set lo up
ip link set eth0 up
ip addr add 10.77.0.$node/30 dev eth0
mount -t ext4 /dev/vda /data
chown -R 0:0 /data
export PYTHONHOME=/py PYTHONPATH=/app/services/studio:/deps PYTHONUTF8=1
exec /py/bin/python3 -B -u /guest.py
"""


def tree(src, dst):
    shutil.copytree(
        src,
        dst,
        ignore=shutil.ignore_patterns(
            "__pycache__", "site-packages", "dist-packages", "test", "tests", "*.pyc"
        ),
    )


def build(work, modules):
    root = work / "initrd"
    for d in (
        "bin",
        "dev",
        "sys",
        "proc",
        "data",
        "tmp",
        "etc",
        "py/bin",
        "app/services/studio",
        "app/standards/open-media-list/tools",
    ):
        (root / d).mkdir(parents=True)
    shutil.copyfile(HERE / "guest.py", root / "guest.py")
    shutil.copy(HERE.parent / "schema.sql", root / "app/services/studio")
    shutil.copy(shutil.which("busybox"), root / "bin/busybox")
    for name in ("failover", "net_failover", "virtio_net", "virtio_blk"):
        path = next(modules.rglob(name + ".ko*"), None)
        if path:
            raw = path.read_bytes()
            if path.suffix == ".xz":
                raw = lzma.decompress(raw)
            elif path.suffix == ".zst":
                raw = subprocess.check_output(["zstd", "-dc", path])
            (root / (name + ".ko")).write_bytes(raw)
    for path in HERE.parent.glob("*.py"):
        if not path.name.startswith(("test", "rehearse")):
            shutil.copy(path, root / "app/services/studio")
    reader = Path("standards/open-media-list/tools/oml.py")
    shutil.copy(HERE.parents[2] / reader, root / "app" / reader)
    shutil.copy(sys.executable, root / "py/bin/python3")
    lib = root / f"py/lib/python{sys.version_info.major}.{sys.version_info.minor}"
    tree(sysconfig.get_path("stdlib"), lib)
    site = root / "deps"
    site.mkdir()
    names = [
        "fastapi",
        "pydantic",
        "starlette",
        "annotated_doc",
        "annotated_types",
        "typing_extensions",
        "typing_inspection",
        "pydantic_core",
        "anyio",
        "click",
        "h11",
        "httpcore",
        "httpx",
        "certifi",
        "idna",
        "uvicorn",
        "sniffio",
    ]
    for name in names:
        spec = importlib.util.find_spec(name)
        if spec:
            src = Path(spec.origin)
            if spec.submodule_search_locations:
                tree(src.parent, site / name)
            else:
                shutil.copy(src, site)
    for binary in [root / "py/bin/python3", *lib.rglob("*.so"), *site.rglob("*.so")]:
        deps = subprocess.run(
            ["ldd", binary], capture_output=True, text=True, check=True
        ).stdout
        for src in re.findall(r"(?:=> |\s)(/\S+) \(", deps):
            dest = root / src.lstrip("/")
            if not dest.exists():
                dest.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(src, dest)
                dest.chmod(0o755)
    (root / "init").write_text(INIT)
    (root / "init").chmod(0o755)
    # Precompile only the isolated guest tree to reduce boot time under emulation.
    subprocess.run([sys.executable, "-m", "compileall", "-q", root], check=True)
    archive = work / "guest.cpio"
    with archive.open("wb") as out:
        subprocess.run(
            ["cpio", "-o", "--quiet", "--format=newc", "--null"],
            input=b"".join(
                str(p.relative_to(root)).encode() + b"\0"
                for p in sorted(root.rglob("*"))
            ),
            stdout=out,
            cwd=root,
            check=True,
        )
    return archive
