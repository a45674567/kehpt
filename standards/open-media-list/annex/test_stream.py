"""Exercise the two-digest data path against fixed truth for uneven final chunks."""
import hashlib
import io
import unittest
from pathlib import Path
import sys
sys.path.insert(0, str(Path(__file__).resolve().parent))
import recover


class Digest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data=b'abcdefg'*(700000)+b'last'
        cls.record=dict(path='data/file',size=str(len(cls.data)),
                        sha256=hashlib.sha256(cls.data).hexdigest(),
                        sha512=hashlib.sha512(cls.data).hexdigest())

    def test_stage_and_reread(self):
        out=io.BytesIO()
        recover.check_stream(io.BytesIO(self.data),self.record,out)
        self.assertEqual(out.getvalue(),self.data)
        out.seek(0)
        recover.check_stream(out,self.record)

    def test_either_bad_hash(self):
        for name in ('sha256','sha512'):
            with self.subTest(digest=name), self.assertRaisesRegex(ValueError,'MISMATCH'):
                recover.check_stream(io.BytesIO(self.data),dict(self.record,**{name:'0'*len(self.record[name])}))

    def test_bad_length_or_changed_end(self):
        for value in (self.data[:-1],self.data+b'!',self.data[:-1]+b'?'):
            with self.assertRaisesRegex(ValueError,'MISMATCH'):
                recover.check_stream(io.BytesIO(value),self.record)

    def test_short_write(self):
        class Short:
            def write(self,b):
                return len(b)-1
        with self.assertRaises(OSError):
            recover.check_stream(io.BytesIO(self.data),self.record,Short())


if __name__=='__main__':
    unittest.main()
