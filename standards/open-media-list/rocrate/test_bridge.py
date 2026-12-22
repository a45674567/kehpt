"""Run with python3 rocrate/test_bridge.py -v."""
import json
from pathlib import Path
import tempfile
import unittest

import bridge as b

EXAMPLES = Path(__file__).resolve().parents[1] / 'examples'
SOURCE = EXAMPLES / 'complete/Project.ml'


class Exchange(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name)
        self.crate = self.folder / 'crate'
        self.back = self.folder / 'back'
        b.convert('export', SOURCE, self.crate, True)
        self.meta = self.crate / b.META
        self.doc = json.loads(self.meta.read_text())
        self.nodes = self.doc['@graph']

    def reject(self):
        with self.assertRaises((ValueError, OSError)):
            b.convert('import', self.crate, self.back, True)
        self.assertFalse(self.back.exists())

    def test_consent(self):
        for action, src in [('export', SOURCE), ('import', self.crate)]:
            with self.assertRaisesRegex(ValueError, 'allow-loss'):
                b.convert(action, src, self.back)
            self.assertFalse(self.back.exists())

    def test_inventory(self):
        out = b.convert('import', self.crate, self.back, True)
        original = b.oml.load(SOURCE)
        restored = b.oml.load(self.back / 'Project.ml')
        files = [f for f in restored.values() if f['kind'] == 'file']
        self.assertEqual(out['verifiedFiles'], len(files))
        self.assertEqual(len(files), len(self.nodes) - 2)
        self.assertTrue(out['lossy'])
        for f in files:
            old = original[f['id']]
            for key in ('path', 'size', 'mime', 'name', 'sha256'):
                self.assertEqual(f[key], old[key])
            self.assertEqual(f['role'], 'document')
            self.assertNotIn(f['asset'], original)
            self.assertNotIn('requires', f)
            self.assertEqual((SOURCE.parent / f['path']).read_bytes(),
                             (self.back / f['path']).read_bytes())
        project = restored[self.nodes[1]['identifier']]
        self.assertNotIn('parent', project)
        self.assertNotEqual(project['revision'], original[project['id']]['revision'])

    def test_plain_files(self):
        del self.nodes[1]['identifier']
        f = self.nodes[2]
        f['identifier'] = 'not-a-uuid'
        del f['encodingFormat'], f['name']
        f['contentSize'] = int(f['contentSize'])
        self.meta.write_text(json.dumps(self.doc))
        out = b.convert('import', self.crate, self.back, True)
        self.assertEqual(out['generatedIdentifiersFor'], ['./', f['@id']])
        graph = b.oml.load(self.back / 'Project.ml')
        item = next(n for n in graph.values() if n.get('path') == f['@id'])
        self.assertEqual(item['mime'], 'application/octet-stream')

    def test_corruption(self):
        path = self.crate / self.nodes[-1]['@id']
        path.write_bytes(bytes(path.stat().st_size))
        self.reject()

    def test_links(self):
        path = self.crate / self.nodes[-1]['@id']
        path.unlink()
        path.symlink_to(SOURCE.parent / self.nodes[-1]['@id'])
        self.reject()

    def test_untrusted_graph(self):
        for field, value in [('sha256', '0' * 64), ('contentSize', '0'),
                             ('identifier', self.nodes[1]['identifier']),
                             ('@type', 'Dataset'), ('unknown', 'extension')]:
            node = dict(self.nodes[2])
            self.nodes[2][field] = value
            self.meta.write_text(json.dumps(self.doc))
            self.reject()
            self.nodes[2] = node
        for path in ('data/../a', 'https://example.org/a', 'data/a%20b'):
            self.nodes[1]['hasPart'][0]['@id'] = self.nodes[2]['@id'] = path
            self.meta.write_text(json.dumps(self.doc))
            self.reject()

    def test_duplicate_keys(self):
        self.meta.write_text('{"@graph": [],' + self.meta.read_text()[1:])
        self.reject()

    def test_existing_target(self):
        self.back.mkdir()
        with self.assertRaisesRegex(ValueError, 'OUTPUT'):
            b.convert('import', self.crate, self.back, True)
        self.assertFalse(list(self.back.iterdir()))

    def test_external_only(self):
        with self.assertRaisesRegex(ValueError, 'EXTERNAL'):
            b.convert('export', EXAMPLES / 'otio-offline/Project.ml', self.back, True)
        self.assertFalse(self.back.exists())


if __name__ == '__main__':
    unittest.main()
