"""End-to-end exercise of the launcher with a local DataLad dataset and fresh clones."""
from pathlib import Path
from tempfile import TemporaryDirectory
import json
import os
import shutil
import subprocess

KIT = Path(__file__).resolve().parents[1]
LIST = KIT/'examples/Two-Cards.ml'
DATA = KIT/'examples/complete/data'
EXPECTED = ['data/B/C0001.MP4','data/B/C0001.XML','data/cut.otio','data/sound/tone.wav']


def need(condition, message):
    if not condition:
        raise RuntimeError(message)


def run(base):
    home=base/'home'
    home.mkdir()
    (home/'.gitconfig').write_text('[user]\n name = Trial\n email = trial@example.invalid\n')
    env=dict(PATH=os.environ['PATH'],HOME=str(home),LANG='C.UTF-8',TMPDIR=str(base),
        GIT_ALLOW_PROTOCOL='file',GIT_TERMINAL_PROMPT='0',GIT_CONFIG_NOSYSTEM='1',
        GIT_CEILING_DIRECTORIES=str(base.parent),DATALAD_CHECK_FOR_UPDATES='false',
        PYTHONDONTWRITEBYTECODE='1')

    def cmd(*args, folder=base, code=0, data=''):
        p=subprocess.run(args,cwd=folder,capture_output=True,env=env,text=True,input=data,timeout=180)
        need(p.returncode==code,p.stderr[-1200:]+p.stdout[-1000:])
        return p.stdout.strip()

    def oml(*args, **options):
        return cmd('sh',KIT/'oml',*args,**options)

    src=base/'source one'
    repo=base/'receiver'
    result={}
    for name,args in [('datalad',['--version']),('annex',['version','--raw'])]:
        before=cmd(*(['git','annex'] if name=='annex' else ['datalad']),*args)
        need(oml(name,*args)==before,'Native version differs')
        result[name]=before
    cmd('git','init','-q')
    cmd('git','commit','-qm','Isolate exercise','--allow-empty')
    external=['dataset',LIST,'--alias','media','--data']
    altered=base/'altered'
    shutil.copytree(DATA,altered)
    (altered/'cut.otio').write_text('invalid')
    oml(*external,altered,'--out',src,code=1)
    need(not src.exists(),'Published a corrupted dataset')
    saved=json.loads(oml(*external,DATA,'--out',src))
    need(saved['verified']==9 and saved['bytes']==168780, 'Unexpected dataset')
    need((src/'Project.ml').read_bytes()==LIST.read_bytes(),'Changed list')
    oml(*external,DATA,'--out',src,code=1)
    oml('datalad','clone',src,repo)
    pin=saved['commit']
    need(cmd('git','rev-parse','HEAD',folder=repo)==pin,'Wrong clone')
    for target in (src,repo):
        for k,v in [('name','Trial'),('email','trial@example.invalid')]:
            cmd('git','config','--local','user.'+k,v,folder=target)
    def cache():
        return sorted(oml('annex','find','--in=here',folder=repo).splitlines())
    need(not cache(),'Warm clone')
    args=['Project.ml','--select','data/cut.otio','--alias','media','--commit',pin,'--repo','.']
    # One invalid request must leave the session usable.
    recover=['recover',*args,'--audit','--paired-xml','--from','origin','--out']
    requests=[['annex','version'],['plan',*args],recover+['../direct','--direct'],
              recover+['../cache'],recover+['../cache'],recover+['../warm']]
    responses=[json.loads(row) for row in oml('session',folder=repo,
        data=''.join(json.dumps(r)+'\n' for r in requests)).splitlines()]
    need([r['ok'] for r in responses]==[False,True,True,True,False,True],responses)
    need([responses[i]['requestedKeys'] for i in (2,3,5)]==[4,4,0],responses)
    need(cache()==EXPECTED,'Wrong cached set')
    for name in ('direct','cache','warm'):
        for file in EXPECTED:
            need((base/name/file).read_bytes()==(DATA.parent/file).read_bytes(),'Bad output')
    result.update(saved=saved['verified'],corruptImportBlocked=True,overwriteBlocked=True,
        directWithoutCache=True,sessionResults=[r['ok'] for r in responses],
        objectsRequested=[responses[i]['requestedKeys'] for i in (2,3,5)],cachedPaths=cache())
    return result


if __name__=='__main__':
    with TemporaryDirectory() as tmp:
        print(json.dumps(run(Path(tmp).resolve()),indent=2))
