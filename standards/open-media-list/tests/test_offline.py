"""Exercise a minimal standalone distribution with no site packages or tools on PATH."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

ROOT=Path(__file__).resolve().parents[1]
CUT='data/cut.otio'
REQUIRED=['data/B/C0001.MP4','data/B/C0001.XML',CUT,'data/sound/tone.wav']


def plain_cli(root,*args,code=0):
    # Python resolves the tools/ imports relative to the script, without site-packages.
    env=dict(PATH=str(root/'empty'),HOME=str(root),PYTHONUTF8='1',LC_ALL='C')
    p=subprocess.run([sys.executable,'-B','-S',root/'tools/oml.py',*args],cwd=root,
                     env=env,text=True,capture_output=True,timeout=20)
    if p.returncode!=code:
        raise RuntimeError(p.stderr or p.stdout)
    return json.loads(p.stderr if code==1 else p.stdout)


def install_plain(root):
    for d in ('empty','tools','adapters'):
        (root/d).mkdir()
    for f in ('tools/oml.py','tools/audit.py','adapters/otio.py'):
        shutil.copyfile(ROOT/f,root/f)


class Standalone(unittest.TestCase):
    def test_no_git_no_site_packages(self):
        with TemporaryDirectory() as folder:
            root=Path(folder)
            install_plain(root)
            shutil.copyfile(ROOT/'examples/Two-Cards.ml',root/'Project.ml')
            self.assertEqual(plain_cli(root,'validate','Project.ml')['formatVersion'],'0.5')
            args=['Project.ml','--select',CUT]
            plan=plain_cli(root,'plan',*args)
            self.assertEqual(plan['externalBytes'],'114265')
            self.assertEqual([f['localPath'] for f in plan['files']],REQUIRED)
            self.assertEqual(plain_cli(root,'verify',*args,code=2)['notChecked'],REQUIRED)
            shutil.copytree(ROOT/'examples/complete/data',root/'media')
            args+=['--store','media=media','--out','restored','--audit','--paired-xml']
            answer=plain_cli(root,'recover',*args)
            self.assertTrue(answer['audit']['ok'])
            self.assertEqual(answer['editor'],'untested')
            found=sorted(str(p.relative_to(root/'restored')) for p in (root/'restored').rglob('*') if p.is_file())
            self.assertEqual(found,REQUIRED)
            for p in found:
                self.assertEqual((root/'restored'/p).read_bytes(),(ROOT/'examples/complete'/p).read_bytes())
            self.assertFalse((root/'.git').exists())

    def test_still_reader_only(self):
        with TemporaryDirectory() as folder:
            root=Path(folder)
            (root/'tools').mkdir()
            shutil.copyfile(ROOT/'tools/oml.py',root/'tools/oml.py')
            shutil.copytree(ROOT/'examples/still',root/'still')
            result=plain_cli(root,'recover','still/Project.ml','--out','image')
            self.assertEqual(result['selected'],['data/bars.png'])
            self.assertEqual((root/'image/data/bars.png').read_bytes(),(root/'still/data/bars.png').read_bytes())


if __name__=='__main__':
    unittest.main()
