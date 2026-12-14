"""Same-directory staging and confined paths for local media operations."""

import errno
import os
import stat
import tempfile
from contextlib import contextmanager
from pathlib import Path


def confined(root: Path, path: Path) -> Path:
    """Reject paths outside a chosen root, including symlinked descendants."""
    root = root.resolve()
    resolved = path.resolve()
    if resolved == root or root not in resolved.parents or path.is_symlink():
        raise OSError(f"Unsafe path under {root}: {path}")
    return path


@contextmanager
def staged(target: Path):
    """Use a private temporary name and clean up only our own file."""
    fd, name = tempfile.mkstemp(prefix=".kehpt-", suffix=".part", dir=target.parent)
    os.close(fd)
    temp = Path(name)
    try:
        yield temp
    finally:
        try:
            temp.unlink(missing_ok=True)
        except PermissionError:
            if os.name != "nt":
                raise
            temp.chmod(stat.S_IWRITE)
            temp.unlink()


def publish_new(temp: Path, target: Path):
    """Publish verified bytes without replacing an existing destination."""
    if os.name == "nt":
        os.rename(temp, target)  # Windows rename fails if target already exists.
        return
    try:
        os.link(temp, target)
    except OSError as exc:
        if exc.errno not in (errno.EPERM, errno.ENOTSUP, errno.ENOSYS):
            raise
        # FAT/exFAT volumes lack hard links. Reserve the name exclusively.
        with target.open("xb"):
            pass
        try:
            os.replace(temp, target)
        except OSError:
            target.unlink(missing_ok=True)
            raise


def atomic_text(target: Path, text: str):
    with staged(target) as temp:
        temp.write_text(text, encoding="utf-8")
        os.replace(temp, target)
