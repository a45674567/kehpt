"""Run with python -m unittest discover -s bagit from the kit root."""
import hashlib
from pathlib import Path
import tempfile
import unittest

import bridge
from bridge import oml

EXAMPLES = Path(__file__).resolve().parents[1] / 'examples'
SOURCE = EXAMPLES / 'complete/Project.ml'


class TestBridge(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.base = Path(temp.name)
        self.bag = self.base / 'bag'
        self.target = self.base / 'output'

    def plain(self):
        (self.bag / 'data').mkdir(parents=True)
        (self.bag / 'bagit.txt').write_bytes(b'BagIt-Version: 1.0\r\nTag-File-Character-Encoding: UTF-8\r\n')
        lines = []
        for name, data in [('empty', b''), ('cut.otio', b'opaque')]:
            path = 'data/' + name
            (self.bag / path).write_bytes(data)
            lines.append(hashlib.sha256(data).hexdigest().upper() + ' ' + path)
        (self.bag / 'manifest-sha256.txt').write_bytes(('\r\n'.join(lines) + '\r\n').encode())

    def reject(self):
        with self.assertRaises((ValueError, OSError)):
            bridge.convert('import', self.bag, self.target)
        self.assertFalse(self.target.exists())

    def test_tagged_roundtrip(self):
        src = oml.load(SOURCE)
        bridge.convert('export', SOURCE, self.bag)
        self.assertEqual((self.bag / 'Source.ml').read_bytes(), SOURCE.read_bytes())
        result = bridge.convert('import', self.bag, self.target)
        self.assertFalse(result['senderAuthenticated'])
        dst = oml.load(self.target / 'Project.ml')
        oml.relink(src, dst)
        for key, record in src.items():
            if record['kind'] in ('file', 'asset'):
                self.assertEqual(record, dst[key])
            if record['kind'] == 'copy':
                if record['store'] == 'package':
                    self.assertNotIn(key, dst)
                else:
                    self.assertEqual(record, dst[key])
        report = oml.process(dst, None, {'package': self.target})
        self.assertEqual(len(report['verified']), result['filesVerified'])
        self.assertEqual(len([r for r in dst.values() if r.get('agent') == 'OML BagIt importer']),
                         result['filesVerified'])

    def test_plain_no_inferred_edit(self):
        self.plain()
        report = bridge.convert('import', self.bag, self.target)
        self.assertEqual(report['relationships'], 'unknown')
        graph = oml.load(self.target / 'Project.ml')
        files = [r for r in graph.values() if r['kind'] == 'file']
        self.assertEqual(len({r['asset'] for r in files}), 2)
        self.assertTrue(all(r['role'] == 'document' and 'requires' not in r for r in files))
        self.assertEqual((self.target / 'data/cut.otio').read_bytes(), b'opaque')

    def test_tag_tampering_and_no_fallback(self):
        bridge.convert('export', SOURCE, self.bag)
        (self.bag / 'Source.ml').write_bytes(b'changed')
        self.reject()
        (self.bag / 'tagmanifest-sha256.txt').unlink()
        self.reject()

    def test_same_size_corruption(self):
        self.plain()
        (self.bag / 'data/cut.otio').write_bytes(b'change')
        self.reject()

    def test_extra_missing_and_duplicate(self):
        self.plain()
        payload = self.bag / 'data/empty'
        payload.rename(self.bag / 'data/extra')
        self.reject()
        payload.touch()
        self.reject()
        (self.bag / 'data/extra').unlink()
        manifest = self.bag / 'manifest-sha256.txt'
        manifest.write_bytes(manifest.read_bytes() * 2)
        self.reject()

    def test_unsafe_entries(self):
        self.plain()
        for name in ('fetch.txt', 'manifest-md5.txt', 'data/AUX.txt', 'data/new name'):
            path = self.bag / name
            path.touch()
            self.reject()
            path.unlink()
        path = self.bag / 'data/empty'
        path.unlink()
        path.symlink_to('cut.otio')
        self.reject()
        path.unlink()
        path.hardlink_to(self.bag / 'data/cut.otio')
        self.reject()
        path.unlink()
        path.touch()
        manifest = self.bag / 'manifest-sha256.txt'
        manifest.write_bytes(manifest.read_bytes().replace(b'data/empty', b'data/../empty'))
        self.reject()

    def test_offline_refused_and_existing_destination_untouched(self):
        with self.assertRaisesRegex(ValueError, 'embedded'):
            bridge.convert('export', EXAMPLES / 'otio-offline/Project.ml', self.target)
        self.assertFalse(self.target.exists())
        self.target.mkdir()
        with self.assertRaises(ValueError):
            bridge.convert('export', SOURCE, self.target)
        self.assertEqual(list(self.target.iterdir()), [])


if __name__ == '__main__':
    unittest.main()
