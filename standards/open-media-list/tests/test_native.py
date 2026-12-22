"""Standalone format and cross-language interoperability checks."""
from pathlib import Path
from tempfile import TemporaryDirectory
import hashlib
import json
import shutil
import subprocess
import sys
import unittest

ROOT=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT/'tools'))
import oml
E=ROOT/'examples'
COMPLETE=E/'complete/Project.ml'
DATA=COMPLETE.parent/'data'
CUT='data/cut.otio'
NODE=ROOT/'node/read.mjs'


def run(*args,code=0):
    r=subprocess.run(args,timeout=30,capture_output=True)
    if r.returncode!=code:
        raise AssertionError((r.returncode,r.stdout,r.stderr))
    return r.stdout or r.stderr


def cli(name,*args,code=0):
    return json.loads(run(sys.executable,'-B',ROOT/'tools'/(name+'.py'),*args,code=code))


def sealed(body):
    return body+b'seal\t'+hashlib.sha256(body).hexdigest().encode()+b'\n'


class Native(unittest.TestCase):
    def setUp(self):
        tmp=TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp=Path(tmp.name)
        self.output=self.tmp/'out'

    def reject(self,raw):
        file=self.tmp/'bad.ml'
        file.write_bytes(raw)
        with self.assertRaises(ValueError):
            oml.load(file)
        run('node',NODE,file,code=1)

    def compare(self,file,path=None,gap=False):
        args=[path] if path else []
        node=json.loads(run('node',NODE,file,*args,code=2 if gap else 0))
        py=oml.inventory(oml.load(file),path)
        for key in ('projectId','revision','totalBytes','externalBytes','unresolved',
                    'declaredCoverageComplete','incompleteEdits','selected'):
            self.assertEqual(node[key],py[key],key)
        return py

    def test_examples(self):
        for file in sorted(E.rglob('*.ml')):
            with self.subTest(file=file):
                self.compare(file,gap='partial' in str(file))
        plan=self.compare(E/'Two-Cards.ml',CUT)
        self.assertEqual((len(plan['files']),plan['totalBytes'],plan['externalBytes']),(4,'114265','114265'))

    def test_wrong_format_or_version(self):
        for data in [b'let hello = print_endline "Hello"\n',b'{}\n',b'',b'Open Media List 0.3\n',
                     sealed((E/'Single.ml').read_bytes()[:-70].replace(b'0.5\n',b'0.6\n',1))]:
            self.reject(data)

    def test_damaged_manifest(self):
        src=(E/'Single.ml').read_bytes()
        for data in [b'\xef\xbb\xbf'+src,src[:-1],src+b'\n',src.replace(b'\n',b'\r\n'),
                     src.replace(b'tone.wav',b'Tone.wav',1),sealed(src[:-70]+b'\n')]:
            self.reject(data)

    def test_resealed_invalid_fields(self):
        body=(E/'Single.ml').read_bytes()[:-70]
        for key,v in [(b'role\toriginal',b'role\toriginal\nrole\toriginal'),
                      (b'data/tone.wav',b'data/../x'),(b'data/tone.wav',b'data/AUX.wav'),
                      (b'role\toriginal',b'role\tproxy'),(b'role\toriginal',b'role\toriginal\nuppercase\tY'),
                      (b'role\toriginal',b'role\toriginal\nx-org.example.z\t\xff')]:
            self.assertIn(key,body)
            self.reject(sealed(body.replace(key,v)))

    def test_unicode_and_reordering(self):
        records=oml.parse((E/'Single.ml').read_bytes())
        records[0]['x-org.example.label']='  東京 • Fjord  '
        p=self.tmp/'no-extension'
        p.write_bytes(oml.encode(reversed(records)))
        self.compare(p)
        self.assertEqual(oml.load(p)[records[0]['id']]['x-org.example.label'],'  東京 • Fjord  ')

    def test_new_copy_on_new_version(self):
        old=oml.load(E/'Single.ml')
        new=oml.load(E/'Single.ml')
        project=next(r for r in new.values() if r['kind']=='project')
        project.update(parent=[project['revision']],revision=oml.fresh())
        c=next(r for r in new.values() if r['kind']=='copy')
        c.update(version='v2')
        with self.assertRaisesRegex(oml.Invalid,'REUSE'):
            oml.relink(old,oml.validate(new.values()))
        c.update(id=oml.fresh())
        g=oml.validate(new.values())
        oml.relink(old,g)
        self.assertEqual(oml.process(g,None,{'shelf':DATA/'sound'})['notChecked'],['data/tone.wav'])

    def test_detach_and_rebuild(self):
        cli('pack','detach',COMPLETE,self.output)
        p=self.output/'Project.ml'
        self.assertEqual(list(self.output.iterdir()),[p])
        detached=self.compare(p)
        self.assertEqual(detached['totalBytes'],detached['externalBytes'])
        out=self.tmp/'new'
        cli('pack','embed',p,out,'--store','media='+str(DATA))
        child=oml.load(out/'Project.ml')
        oml.relink(oml.load(p),child)
        self.assertEqual(self.compare(out/'Project.ml')['selected'],detached['selected'])
        for f in DATA.rglob('*'):
            if f.is_file():
                self.assertEqual((out/'data'/f.relative_to(DATA)).read_bytes(),f.read_bytes())

    def test_mapping(self):
        root=self.tmp/'original'
        root.mkdir()
        for name in ['C.MOV','c.mov','Été 東京.mov','CON.mov','_mapped']:
            (root/name).write_bytes(name.encode())
        cli('pack','inventory',root,self.output)
        g=oml.load(self.output/'Project.ml')
        files=[r for r in g.values() if r['kind']=='file']
        self.assertEqual(len(files),5)
        self.assertEqual(len({f['path'].lower() for f in files}),5)
        for f in files:
            name=f.get('sourcePath',f['path'][5:])
            self.assertEqual((self.output/f['path']).read_bytes(),name.encode())

    def test_missing_optional_alternative(self):
        work=self.tmp/'project'
        shutil.copytree(DATA,work)
        edit=work/'cut.otio'
        doc=json.loads(edit.read_bytes())
        clip=doc['tracks']['children'][0]['children'][0]
        refs=clip['media_references']
        refs['OTHER']={**next(iter(refs.values())),'target_url':'A/C0001.MP4'}
        edit.write_text(json.dumps(doc))
        cli('discover',edit,self.output,'--paired-xml')
        file=self.output/'offline/Project.ml'
        plan=self.compare(file,CUT)
        self.assertEqual(len(plan['edits'][0]['alternatives']),1)
        self.assertEqual(len(plan['files']),4)
        (self.output/'complete/data/A/C0001.MP4').unlink()
        result=cli('oml','recover',file,'--select',CUT,'--store','shelf='+str(self.output/'complete/data'),
                   '--out',self.tmp/'restored')
        self.assertEqual(len(result['verified']),4)
        self.assertFalse((self.tmp/'restored/data/A').exists())

    def test_ambiguous_choice(self):
        work=self.tmp/'source'
        shutil.copytree(DATA,work)
        edit=work/'cut.otio'
        doc=json.loads(edit.read_bytes())
        doc['tracks']['children'][0]['children'][0]['active_media_reference_key']='missing'
        edit.write_text(json.dumps(doc))
        cli('discover',edit,self.output,code=2)
        file=self.output/'complete/Project.ml'
        self.compare(file,CUT,gap=True)
        fail=cli('oml','recover',file,'--select',CUT,'--out',self.tmp/'blocked',code=1)
        self.assertIn('INCOMPLETE',fail['error'])
        self.assertFalse((self.tmp/'blocked').exists())

    def test_failure_receipt(self):
        shelf=self.tmp/'shelf'
        shutil.copytree(DATA,shelf)
        xml=shelf/'B/C0001.XML'
        raw=xml.read_bytes()
        xml.write_bytes(bytes([raw[0]^1])+raw[1:])
        r=cli('oml','recover',E/'otio-offline/Project.ml','--select',CUT,
              '--store','shelf='+str(shelf),'--out',self.output,code=1)
        self.assertEqual([c['outcome'] for c in r['copies']],['verified','mismatch','unchecked','unchecked'])
        self.assertFalse(self.output.exists())

    def test_independent_writer(self):
        file=self.tmp/'one.ml'
        run('node',ROOT/'node/create.mjs',DATA/'sound/tone.wav',file)
        self.compare(file)
        result=cli('oml','verify',file,'--store','shelf='+str(DATA/'sound'))
        self.assertEqual(len(result['verified']),1)


if __name__=='__main__':
    unittest.main()
