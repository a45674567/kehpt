"""Black-box tests. No Python package dependencies. Run with the executable path."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

binary = Path(sys.argv[1]).resolve()
suite = Path(__file__).resolve().parent.parent / "conformance"
cases = json.loads((suite / "cases.json").read_text(encoding="utf-8"))["cases"]


def invoke(code, *args):
    result = subprocess.run([binary, *args], capture_output=True, timeout=15)
    if result.returncode != code:
        raise AssertionError((args, result.returncode, result.stderr))
    if code == 1:
        assert not result.stdout and result.stderr, args
    return result.stdout


def sealed(body):
    return body + b"seal\t" + hashlib.sha256(body).hexdigest().encode() + b"\n"


def exercise(folder, case):
    original = (suite / case["file"]).read_bytes()
    src = folder / "input.ml"
    dst = folder / (case["id"] + ".out")
    src.write_bytes(original)
    selection = [case["select"]] if case["select"] else []
    if case["valid"]:
        expected = case["plan"]
        code = 0 if expected["declaredCoverageComplete"] else 2
        assert json.loads(invoke(code, "plan", src, *selection)) == expected
        invoke(0, "rewrite", src, dst)
        # Reconstruct only the framing. Every record byte should survive.
        body = b"Open Media List 0.5\n" + original[:-70].split(b"\n", 1)[1]
        assert dst.read_bytes() == sealed(body)
        assert json.loads(invoke(code, "plan", dst, *selection)) == expected
        invoke(1, "rewrite", src, dst)
        assert dst.read_bytes() == sealed(body)
    else:
        invoke(1, "plan", src, *selection)
        invoke(1, "rewrite", src, dst)
        assert not dst.exists()
    assert src.read_bytes() == original


def creation(folder):
    src = folder / "bits.bin"
    out = folder / "fresh.ml"
    data = bytes(range(256)) * 513
    src.write_bytes(data)
    invoke(0, "create", src, out)
    wire = out.read_bytes()
    assert wire.startswith(b"Open Media List 0.5\n") and wire == sealed(wire[:-70])
    assert b"sha256\t" + hashlib.sha256(data).hexdigest().encode() + b"\n" in wire
    assert b"store\tshelf\n" in wire and b"key\tbits.bin\n" in wire
    assert b"role\toriginal\n" in wire
    plan = json.loads(invoke(0, "plan", out, "data/bits.bin"))
    assert plan["externalBytes"] == plan["totalBytes"] == str(len(data))
    invoke(1, "plan", out, "data/BITS.bin")
    invoke(1, "create", src, out)
    assert wire == out.read_bytes()
    src.write_bytes(b"")
    other = folder / "empty.ml"
    invoke(0, "create", src, other)
    empty = json.loads(invoke(0, "plan", other))
    assert empty["totalBytes"] == "0"
    for key in ("selected", "projectId", "revision"):
        assert empty[key] != plan[key]
    reserved = folder / "lPt8.wav"
    reserved.write_bytes(data)
    invoke(1, "create", reserved, folder / "reserved-name.ml")


def extra(folder):
    src = folder / "input.ml"
    cut = (suite / "valid/cut.ml").read_bytes()[:-70]
    for bad in (b"\xc0\x80", b"\xed\xa0\x80", b"\xf4\x90\x80\x80", b"\xe0\x80\x80",
                "\u00a0\ufeff\u205f".encode()):
        src.write_bytes(sealed(cut.replace(b"end\n", b"x-org.test.str\t" + bad + b"\nend\n", 1)))
        invoke(1, "plan", src)
    label = '  "🌊" \\  '
    src.write_bytes(sealed(cut.replace(b"role\toriginal\n",
                                     b"role\toriginal\nunresolved\t" + label.encode() + b"\n", 1)))
    assert json.loads(invoke(2, "plan", src))["unresolved"] == [label]
    src.write_bytes((suite / "valid/embedded.ml").read_bytes())
    other = folder / "elsewhere"
    other.mkdir()
    invoke(1, "rewrite", src, other / "moved.ml")
    assert not (other / "moved.ml").exists()


with tempfile.TemporaryDirectory() as tmp:
    folder = Path(tmp)
    for case in cases:
        exercise(folder, case)
    creation(folder)
    extra(folder)
print(f"Passed {len(cases)} plan and rewrite cases plus creation and edge checks")
