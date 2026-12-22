"""Offline conversion between Open Media List 0.5 and a SHA-256 BagIt 1.0 subset."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import sys
from tempfile import TemporaryDirectory

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
import oml

DECL = 'bagit.txt'
PAYLOAD = 'manifest-sha256.txt'
TAGS = 'tagmanifest-sha256.txt'
NATIVE = 'Source.ml'
INFO = 'bag-info.txt'
HEADER = b'BagIt-Version: 1.0\nTag-File-Character-Encoding: UTF-8\n'
MAX_FILES = 10000


def need(ok, message):
    if not ok:
        raise ValueError(message)


def read(root, name):
    with oml.opened(root, name) as f:
        data = f.read(oml.LIMIT + 1)
    need(len(data) <= oml.LIMIT, 'Tag exceeds 16 MiB')
    return data


def sha(data):
    return hashlib.sha256(data).hexdigest()


def manifest(entries):
    return ''.join(f'{entries[p]}  {p}\n' for p in sorted(entries)).encode('ascii')


def parse_manifest(data):
    out = {}
    for line in data.decode('ascii').replace('\r\n', '\n').removesuffix('\n').split('\n'):
        m = re.fullmatch(r'([0-9a-fA-F]{64})[ \t]+([^\s]+)', line)
        need(m, 'Malformed SHA-256 manifest')
        digest, path = m.groups()
        oml.check_path(path)
        need(path not in out, 'Duplicate manifest path')
        out[path] = digest.lower()
        need(len(out) <= MAX_FILES, 'Too many files')
    need(out, 'Empty manifest')
    return out


def embedded(graph):
    copies = {n['file'] for n in graph.values()
              if n['kind'] == 'copy' and n['store'] == 'package'}
    files = {f['path']: f for f in graph.values() if f['kind'] == 'file'}
    need(len(files) <= MAX_FILES, 'Too many files')
    need(copies == {f['id'] for f in files.values()}, 'Every representation must be embedded')
    return files


def payload_sizes(root):
    sizes = {}
    stack = [Path('data')]
    entries = 0
    while stack:
        folder = stack.pop()
        need(stat.S_ISDIR((root / folder).lstat().st_mode), 'Expected real directory')
        with os.scandir(root / folder) as listing:
            for entry in listing:
                entries += 1
                need(entries <= MAX_FILES * 2, 'Too many payload entries')
                path = (folder / entry.name).as_posix()
                oml.check_path(path)
                info = entry.stat(follow_symlinks=False)
                if stat.S_ISDIR(info.st_mode):
                    stack.append(Path(path))
                else:
                    need(stat.S_ISREG(info.st_mode) and info.st_nlink == 1, 'Unsafe payload entry')
                    sizes[path] = info.st_size
    return sizes


def oxum(sizes):
    return f'{sum(sizes.values())}.{len(sizes)}'


def inspect_bag(root):
    """Check tag fixity, structure and exact payload inventory before staging bytes."""
    tags = {}
    for item in root.iterdir():
        if item.name == 'data':
            continue
        need(item.name in (DECL, PAYLOAD, TAGS, NATIVE, INFO), 'Unsupported bag entry')
        need(item.is_file() and not item.is_symlink(), 'Expected regular tag files')
        tags[item.name] = read(root, item.name)
    need(DECL in tags and PAYLOAD in tags, 'Missing BagIt declarations')
    need(tags[DECL].replace(b'\r\n', b'\n') == HEADER, 'Expected BagIt 1.0 and UTF-8')
    if TAGS in tags:
        expected = parse_manifest(tags.pop(TAGS))
        need(expected == {p: sha(data) for p, data in tags.items()}, 'Tag inventory or digest mismatch')
    else:
        need(NATIVE not in tags, 'Source.ml requires a covering tag manifest')
    hashes = parse_manifest(tags[PAYLOAD])
    sizes = payload_sizes(root)
    need(sizes.keys() == hashes.keys(), 'Payload inventory mismatch')
    if INFO in tags:
        for line in tags[INFO].decode('utf-8').splitlines():
            need(re.fullmatch(r'[A-Za-z][A-Za-z0-9-]*:[ \t]+[^\x00-\x1f]+', line),
                 'Unsupported bag-info field')
            label, value = line.split(':', 1)
            if label.lower() == 'payload-oxum':
                need(value.strip() == oxum(sizes), 'Payload-Oxum mismatch')
    if NATIVE in tags:
        graph = oml.validate(oml.parse(tags[NATIVE]))
        files = embedded(graph)
        need({p: f['sha256'] for p, f in files.items()} == hashes and
             {p: int(f['size']) for p, f in files.items()} == sizes, 'Source.ml and payload disagree')
        return files, graph
    files = {}
    for p in sorted(sizes):
        files[p] = dict(kind='file', id=oml.fresh(), asset=oml.fresh(), name=Path(p).name,
                        path=p, mime='application/octet-stream', role='document',
                        size=str(sizes[p]), sha256=hashes[p])
    return files, None


def transfer(source, stage, files):
    """Read each source and independently recheck each staged file."""
    checked = {}
    for path, record in sorted(files.items()):
        dst = stage / path
        dst.parent.mkdir(parents=True, exist_ok=True)
        with oml.opened(source, path) as src, dst.open('xb') as sink:
            oml.check_bytes(src, record, sink)
        with oml.opened(stage, path) as saved:
            oml.check_bytes(saved, record)
        checked[path] = oml.now()
    return checked


def export_bag(path, stage):
    original = read(path.parent, path.name)
    graph = oml.validate(oml.parse(original))
    files = embedded(graph)
    checked = transfer(path.parent, stage, files)
    sizes = {p: int(f['size']) for p, f in files.items()}
    tags = {DECL: HEADER, NATIVE: original,
            PAYLOAD: manifest({p: f['sha256'] for p, f in files.items()}),
            INFO: f'Payload-Oxum: {oxum(sizes)}\n'.encode('ascii')}
    tags[TAGS] = manifest({name: sha(data) for name, data in tags.items()})
    for name, data in tags.items():
        with (stage / name).open('xb') as f:
            f.write(data)
    inspect_bag(stage)
    return graph, checked, 'preserved-source-tag'


def import_bag(root, stage):
    files, old = inspect_bag(root)
    if old:
        previous = {r['id'] for r in old.values() if r['kind'] == 'copy' and r['store'] == 'package'}
        rows = [r.copy() for r in old.values()
                if r['id'] not in previous and r.get('copy') not in previous]
        project = next(r for r in rows if r['kind'] == 'project')
        project['parent'] = [project['revision']]
        project['revision'] = oml.fresh()
    else:
        project = dict(kind='project', id=oml.fresh(), revision=oml.fresh(),
                       name='BagIt payload', description='File inventory only. Editorial dependencies unknown.',
                       license='No rights inferred. Consult the sender.',
                       recovery='Verify the included files. No project dependencies were supplied.')
        rows = [project]
        for f in files.values():
            rows.extend([dict(kind='asset', id=f['asset'], name=f['name']), f])
    for f in files.values():
        rows.append(dict(kind='copy', id=oml.fresh(), store='package', file=f['id'], key=f['path']))
    project['published'] = oml.now()
    oml.validate(rows)
    checked = transfer(root, stage, files)
    events = [dict(kind='event', id=oml.fresh(), copy=c['id'], at=checked[c['key']],
                   outcome='verified', agent='OML BagIt importer')
              for c in rows if c['kind'] == 'copy' and c['store'] == 'package']
    project['published'] = oml.now()
    out = stage / 'Project.ml'
    out.write_bytes(oml.encode(rows + events))
    graph = oml.load(out)
    if old:
        oml.relink(old, graph)
    return graph, checked, 'source-tag' if old else 'flat-inventory'


def convert(action, source, destination):
    need(hasattr(os, 'O_NOFOLLOW') and os.open in os.supports_dir_fd, 'POSIX required')
    need(action in ('export', 'import'), 'Unknown direction')
    source, destination = Path(source), Path(destination)
    root = source.parent if action == 'export' else source
    need(stat.S_ISDIR(root.lstat().st_mode), 'Expected a real input directory')
    need(destination.parent.is_dir() and not os.path.lexists(destination), 'New destination required')
    need(not destination.resolve().is_relative_to(root.resolve()), 'Output inside source')
    with TemporaryDirectory(dir=destination.parent) as tmp:
        stage = Path(tmp) / 'result'
        stage.mkdir(mode=0o700)
        operation = export_bag if action == 'export' else import_bag
        graph, checked, mode = operation(source, stage)
        need(not os.path.lexists(destination), 'Destination appeared')
        stage.rename(destination)
    project = next(r for r in graph.values() if r['kind'] == 'project')
    return dict(mode=mode, project=project['id'], revision=project['revision'],
                filesVerified=len(checked), output=str(destination), senderAuthenticated=False,
                relationships='unknown' if mode == 'flat-inventory' else 'declared only',
                editor='untested')


if __name__ == '__main__':
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('action', choices=['export', 'import'])
    cli.add_argument('source', type=Path)
    cli.add_argument('new_directory', type=Path)
    args = cli.parse_args()
    try:
        print(json.dumps(convert(args.action, args.source, args.new_directory)))
    except (ValueError, OSError, RecursionError) as exc:
        print(json.dumps({'error': str(exc)}), file=sys.stderr)
        sys.exit(1)
