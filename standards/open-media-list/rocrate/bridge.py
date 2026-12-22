"""Exchange a flat, embedded RO-Crate 1.3 inventory with Open Media List 0.5."""
import argparse
import json
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
import oml
from oml import require

META = 'ro-crate-metadata.json'
SPEC = 'https://w3id.org/ro/crate/1.3'
CONTEXT = SPEC + '/context'
DESCRIPTOR = {'@id': META, '@type': 'CreativeWork', 'about': {'@id': './'},
              'conformsTo': {'@id': SPEC}}
LOSSES = [
    'Independent inventory only. Keep the source and any governing agreements.',
    'No asset grouping or asset IDs, roles, edit coverage, dependencies, alternatives or lineage.',
    'No copy identity, external stores, history, revision chain, recovery policy or extensions.',
    'No source paths, SHA-512 declarations or machine-readable obligations.',
    'Import assigns one new asset per file and uses document for every role.',
]


def export_crate(source):
    graph = oml.load(source)
    files, pending = oml.select(graph)
    require(not pending, 'INCOMPLETE', 'unresolved project dependencies')
    embedded = {c['file'] for c in graph.values()
                if c['kind'] == 'copy' and c['store'] == 'package'}
    require(all(f['id'] in embedded for f in files), 'EXTERNAL', 'need embedded copies')
    project = next(x for x in graph.values() if x['kind'] == 'project')
    root = {'@id': './', '@type': 'Dataset', 'identifier': project['id'],
            'name': project['name'], 'description': project['description'],
            'datePublished': project['published'], 'license': project['license'],
            'hasPart': [{'@id': f['path']} for f in files]}
    nodes = [{'@id': f['path'], '@type': 'File', 'identifier': f['id'],
              'name': f['name'], 'encodingFormat': f['mime'],
              'contentSize': f['size'], 'sha256': f['sha256']} for f in files]
    data = {'@context': CONTEXT, '@graph': [DESCRIPTOR, root, *nodes]}
    payload = (json.dumps(data, ensure_ascii=False, indent=2) + '\n').encode()
    require(len(payload) <= oml.LIMIT, 'LIMIT', META)
    return files, payload, []


def unique(pairs):
    result = dict(pairs)
    require(len(pairs) == len(result), 'DUPLICATE', 'JSON key')
    return result


def import_crate(source):
    with oml.opened(source, META) as stream:
        raw = stream.read(oml.LIMIT + 1)
    require(len(raw) <= oml.LIMIT, 'LIMIT', META)
    doc = json.loads(raw.decode('utf-8'), object_pairs_hook=unique)
    require(isinstance(doc, dict) and set(doc) == {'@context', '@graph'} and
            doc['@context'] == CONTEXT and isinstance(doc['@graph'], list),
            'CONTEXT', 'expected plain RO-Crate 1.3')
    nodes = {}
    for node in doc['@graph']:
        require(isinstance(node, dict) and isinstance(node.get('@id'), str),
                'NODE', 'expected entity with string @id')
        key = node['@id']
        require(key not in nodes, 'DUPLICATE', key)
        nodes[key] = node
    require(nodes.pop(META, None) == DESCRIPTOR, 'DESCRIPTOR', META)
    root = nodes.pop('./', {})
    require(root.get('@type') == 'Dataset' and isinstance(root.get('hasPart'), list)
            and root['hasPart'], 'DATASET', './')
    require(set(root) <= {'@id', '@type', 'identifier', 'name', 'description',
                          'datePublished', 'license', 'hasPart'}, 'FIELDS', './')
    generated = []

    def text(obj, field, default=None):
        value = obj.get(field, default)
        require(isinstance(value, str) and value.strip(), 'LITERAL', field)
        return value

    def identifier(obj):
        if 'identifier' in obj:
            value = text(obj, 'identifier')
            if oml.UUID.fullmatch(value):
                return value
        generated.append(obj['@id'])
        return oml.fresh()

    project = dict(kind='project', id=identifier(root), name=text(root, 'name'),
                   description=text(root, 'description'), published=text(root, 'datePublished'),
                   license=text(root, 'license'), revision=oml.fresh(),
                   recovery='Inventory only. Every role is a placeholder. Consult the source crate and agreements.')
    records = [project]
    files = []
    for ref in root['hasPart']:
        require(isinstance(ref, dict) and set(ref) == {'@id'} and
                isinstance(ref['@id'], str), 'REFERENCE', 'hasPart')
        path = ref['@id']
        oml.check_path(path)
        require(path.startswith('data/'), 'PATH', path)
        node = nodes.pop(path, {})
        require(node.get('@type') == 'File', 'FILE', path)
        require(set(node) <= {'@id', '@type', 'identifier', 'name', 'encodingFormat',
                              'contentSize', 'sha256'}, 'FIELDS', path)
        size = node.get('contentSize')
        require(type(size) in (int, str), 'SIZE', path)
        name = text(node, 'name', path.split('/')[-1])
        asset = dict(kind='asset', id=oml.fresh(), name=name)
        f = dict(kind='file', id=identifier(node), asset=asset['id'], name=name, path=path,
                 mime=text(node, 'encodingFormat', 'application/octet-stream'),
                 size=str(size), sha256=text(node, 'sha256'), role='document')
        records.extend([asset, f, dict(kind='copy', id=oml.fresh(), file=f['id'],
                                       store='package', key=path)])
        files.append(f)
    require(not nodes, 'EXTRA', 'unreferenced or contextual entities')
    return files, oml.encode(records), generated


def convert(action, source, target, allow_loss=False):
    require(allow_loss, 'LOSS', 'use --allow-loss to accept this projection')
    require(hasattr(os, 'O_NOFOLLOW') and os.open in os.supports_dir_fd,
            'PLATFORM', 'POSIX required')
    exporting = action == 'export'
    require(exporting or action == 'import', 'ACTION', action)
    base = source.parent if exporting else source
    require(target.parent.is_dir() and not os.path.lexists(target)
            and not target.resolve().is_relative_to(base.resolve()),
            'OUTPUT', 'use a new directory outside the source')
    files, payload, generated = export_crate(source) if exporting else import_crate(source)
    with TemporaryDirectory(dir=target.parent) as tmp:
        stage = Path(tmp) / 'inventory'
        stage.mkdir(mode=0o700)
        for f in files:
            path = f['path']
            dest = stage / path
            dest.parent.mkdir(parents=True, exist_ok=True)
            with oml.opened(base, path) as stream, dest.open('xb') as sink:
                oml.check_bytes(stream, f, sink)
            with oml.opened(stage, path) as saved:
                oml.check_bytes(saved, f)
        metadata = stage / (META if exporting else 'Project.ml')
        with metadata.open('xb') as out:
            out.write(payload)
        if exporting:
            import_crate(stage)
        else:
            oml.load(metadata)
        require(not os.path.lexists(target), 'OUTPUT', 'destination appeared')
        stage.rename(target)
    return dict(output=str(target), verifiedFiles=len(files), generatedIdentifiersFor=generated,
                lossy=True, losses=LOSSES, editor='untested')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__, epilog=' '.join(LOSSES))
    parser.add_argument('action', choices=['export', 'import'])
    parser.add_argument('source', type=Path)
    parser.add_argument('target', type=Path)
    parser.add_argument('--allow-loss', action='store_true', help='accept inventory-only conversion')
    try:
        print(json.dumps(convert(**vars(parser.parse_args())), indent=2))
    except (ValueError, OSError, RecursionError) as error:
        print(json.dumps(dict(error=str(error), losses=LOSSES)), file=sys.stderr)
        sys.exit(1)
