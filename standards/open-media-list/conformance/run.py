#!/usr/bin/env python3
"""Run the portable manifest expectations and native POSIX fault scenarios."""
from contextlib import redirect_stdout
import errno
from hashlib import sha256, sha512
import io
import json
import os
from pathlib import Path
from shutil import copytree
import stat
import sys
from tempfile import TemporaryDirectory
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / 'tools'))
import oml


def check(ok, detail):
    if not ok:
        raise AssertionError(detail)


def manifest(case):
    file = HERE / case['file']
    try:
        graph = oml.load(file)
    except ValueError:
        if case['valid']:
            raise
        return
    check(case['valid'], 'accepted an invalid input')
    plan = oml.inventory(graph, case['select'])
    for key, expected in case['plan'].items():
        check(plan[key] == expected, f'{key} expected {expected}, got {plan[key]}')
    check(len(oml.by_file(graph)) == 5, 'enumerate all five representations')
    # Include list order and exact text, even the combining accent and final spaces.
    output = oml.encode(graph.values())
    check(oml.validate(oml.parse(output)) == graph, 'rewrite changed record contents')
    check('  cafe\u0301 東京  '.encode() in output, 'opaque extension changed')


def snapshot(root):
    result = {}
    for path in root.rglob('*'):
        info = path.lstat()
        value = (path.read_bytes() if stat.S_ISREG(info.st_mode) else
                 os.readlink(path) if stat.S_ISLNK(info.st_mode) else None)
        result[str(path.relative_to(root))] = (info.st_mode, info.st_ino, info.st_mtime_ns, value)
    return result


def fault(case, spec, directory, fixtures):
    name = case['id']
    src = directory / 'input'
    shelf = copytree(HERE / 'shelf', src / 'shelf')
    manifest = src / 'Project.ml'
    raw = (HERE / fixtures[case['manifest']]).read_bytes()
    target = directory / 'output'
    side = shelf / 'B/C001.xml'
    if name == 'wrong-card':
        (shelf / 'B/C001.bin').write_bytes((shelf / 'A/C001.bin').read_bytes())
    elif name == 'same-length':
        side.write_bytes(b'<y/>')
    elif name == 'bad-sha512':
        body = raw[:-70].replace(sha512(side.read_bytes()).hexdigest().encode(), b'0'*128)
        raw = body + b'seal\t' + sha256(body).hexdigest().encode() + b'\n'
    elif name in ('missing-sidecar','symlink','hardlink','fifo'):
        outside = src / 'outside.xml'
        outside.write_bytes(side.read_bytes())
        side.unlink()
        if name == 'symlink':
            side.symlink_to(outside)
        elif name == 'hardlink':
            os.link(outside, side)
        elif name == 'fifo':
            os.mkfifo(side)
    elif name == 'existing-target':
        target.mkdir()
        (target/'sentinel').write_bytes(b'KEEP')
    elif name == 'inside-source':
        target = shelf / 'new'
    manifest.write_bytes(raw)
    before = snapshot(src)
    fixed = snapshot(target) if target.exists() else None
    argv = ['oml.py', case['action'], str(manifest), '--select', spec['selection']]
    if name != 'unmapped':
        argv += ['--store', 'shelf=' + str(shelf)]
    if case['action'] == 'recover':
        argv += ['--out', str(target)]
    original = oml.check_bytes
    injected = False

    def check_bytes(stream, f, sink=None):
        nonlocal injected
        if f['path'] == spec['order'][1] and sink is not None:
            if name in ('interrupt', 'damaged-stage'):
                write = sink.stream.write

                def broken_write(block):
                    nonlocal injected
                    injected = True
                    if name == 'interrupt':
                        write(block[:1])
                        raise OSError(errno.ENOSPC, 'injected output interruption')
                    return write(b'!' + block[1:])

                with patch.object(sink.stream, 'write', broken_write):
                    return original(stream, f, sink)
        return original(stream, f, sink)

    result = {}
    log = io.StringIO()
    with patch.object(sys, 'argv', argv), patch.object(oml, 'check_bytes', check_bytes), redirect_stdout(log):
        try:
            status = oml.main(result)
        except (OSError, ValueError) as exc:
            status = 1
            result['error'] = str(exc)
    if status != 1:
        result = json.loads(log.getvalue())
    if name in ('interrupt','damaged-stage'):
        check(injected, 'fault never reached')
        check(result.get('outputFailure') == dict(path=spec['order'][1],phase=case['phase']),
              'output failure missing or confused with source damage')
    check(status == case['exit'], f'expected exit {case["exit"]}, got {status}: {result}')
    check(before == snapshot(src), 'input changed')
    if fixed is not None:
        check(target.is_dir() and snapshot(target) == fixed, 'existing target modified')
    elif case['action'] == 'recover' and status == 0:
        actual = {str(f.relative_to(target)): f.read_bytes() for f in target.rglob('*') if f.is_file()}
        expected = {p: (shelf/p[5:]).read_bytes() for p in spec['order']}
        check(actual == expected, 'wrong or extra restored files')
        check([r['path'] for r in result['staged']] == spec['order'], 'missing read-back checks')
    else:
        check(not os.path.lexists(target), 'unexpected published output')
    if status == 1:
        check('output' not in result, 'failed receipt claimed publication')
    if 'outcomes' in case:
        rows = result['copies']
        check([r['path'] for r in rows] == spec['order'], 'unexpected selection')
        check([r['outcome'] for r in rows] == case['outcomes'], rows)
        graph = oml.load(manifest)
        for row in rows:
            copy = graph[row['copy']]
            check(copy['kind'] == 'copy' and copy['store'] == 'shelf'
                  and graph[copy['file']]['path'] == row['path'], 'wrong copy in receipt')
            if row['outcome'] != 'unchecked':
                oml.timestamp(row['checkedAt'])
        verified = [r['path'] for r in rows if r['outcome'] == 'verified']
        check([r['path'] for r in result['verified']] == verified, 'lost prior successes')
    for path in case.get('priorVerified', []):
        check(path in [r['path'] for r in result['verified']], 'prior observations lost')
    if name == 'version-skip':
        check(result['notChecked'] == spec['order'][:1], 'version silently substituted')
    if name.startswith('version-'):
        check(result['copies'][0].get('reason') == 'unsupported-version', 'missing version diagnostic')
    if name == 'unmapped':
        check(all(r.get('reason') == 'unmapped' for r in result['copies']), 'missing mapping diagnostic')
    if name == 'history':
        events = [r['outcome'] for r in oml.load(manifest).values() if r['kind'] == 'event']
        check(events == ['verified','missing'], 'historical evidence overwritten')


def main():
    suite = json.loads((HERE/'cases.json').read_text())
    faults = json.loads((HERE/'faults.json').read_text())
    fixtures = {c['id']: c['file'] for c in suite['cases']}
    rows = []
    for group, data in [('manifest',suite),('fault',faults)]:
        for case in data['cases']:
            row = dict(group=group, id=case['id'], passed=True)
            try:
                if group == 'manifest':
                    manifest(case)
                else:
                    with TemporaryDirectory() as tmp:
                        fault(case, faults, Path(tmp), fixtures)
            except Exception as error:
                row.update(passed=False, error=f'{type(error).__name__}: {error}')
            rows.append(row)
    ok = sum(r['passed'] for r in rows)
    print(json.dumps(dict(suite=suite['suite'],total=len(rows),passed=ok,
                          failed=len(rows)-ok,results=rows), indent=2))
    return 0 if ok == len(rows) else 1


if __name__ == '__main__':
    sys.exit(main())
