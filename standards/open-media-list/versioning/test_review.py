"""Small synthetic branch checks for the offline reviewer."""
import unittest
from pathlib import Path
import sys

sys.path.insert(0,str(Path(__file__).resolve().parent))
from review import oml,project,review

EX=Path(__file__).resolve().parent/'evidence'/'separate-fields'


class Review(unittest.TestCase):
    def setUp(self):
        self.base,self.left,self.right=(oml.load(EX/(n+'.ml')) for n in ('base','left','right'))
        self.key=next(k for k,v in self.base.items() if v.get('path')=='data/cut.otio')

    def diff(self):
        return review(*(oml.validate(g.values()) for g in (self.base,self.left,self.right)))

    def test_disjoint(self):
        self.assertEqual(self.diff()['reviewFlags'],[])

    def test_wrong_parent(self):
        project(self.left)['parent']=[oml.fresh()]
        with self.assertRaisesRegex(oml.Invalid,'PARENT'):
            self.diff()

    def test_conflicting_bytes(self):
        self.left[self.key]['sha256']='0'*64
        with self.assertRaisesRegex(oml.Invalid,'REUSE'):
            self.diff()

    def test_same_field(self):
        self.left[self.key]['name']='A'
        self.right[self.key]['name']='B'
        self.assertEqual(self.diff()['reviewFlags'][0]['reason'],'same-record:name')

    def test_delete_vs_edit(self):
        self.left[self.key]['name']='A'
        obsolete={self.key,self.right[self.key]['asset']}
        obsolete.update(k for k,r in self.right.items() if r.get('file')==self.key)
        obsolete.update(k for k,r in self.right.items() if r.get('copy') in obsolete)
        self.right={k:r for k,r in self.right.items() if k not in obsolete}
        self.assertEqual(self.diff()['reviewFlags'][0]['reason'],'delete-versus-change')

    def test_conflicts_and_cycles(self):
        for d,reason in [('two-cuts','competing-path'),('combined-cycle','combined-graph:CYCLE')]:
            result=review(*(oml.load(EX.parent/d/(n+'.ml')) for n in ('base','left','right')))
            self.assertIn(reason,[row['reason'] for row in result['reviewFlags']])
            self.assertFalse(result['writes'])


if __name__=='__main__':
    unittest.main()
