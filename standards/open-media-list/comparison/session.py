"""Time the local pipe API against precomputed native batch keys, including larger audio."""
import hashlib
import json
import os
from pathlib import Path
import random
import shutil
import statistics
import subprocess
import sys
from tempfile import TemporaryDirectory
import time
import wave

import speed as s
from recover import oml

MODES=('keys','session','direct')
ROOT=s.KIT
LAUNCH=['sh',str(ROOT/'oml')]


def measure(home):
    s.ENV=dict(PATH=os.environ['PATH'],HOME=str(home),LANG='C.UTF-8',GIT_ALLOW_PROTOCOL='file',
               TMPDIR=str(home),GIT_TERMINAL_PROMPT='0',GIT_CONFIG_NOSYSTEM='1',
               GIT_CEILING_DIRECTORIES=str(home.parent),PYTHONDONTWRITEBYTECODE='1',
               DATALAD_CHECK_FOR_UPDATES='false')
    (home/'.gitconfig').write_text('[user]\n name = Trial\n email = trial@example.invalid\n')
    s.git(home,'init','-q')
    s.git(home,'commit','-qm','Isolate local measurements','--allow-empty')
    data=home/'media'
    shutil.copytree(s.MEDIA/'data',data)
    manifest=home/'Two-Cards.ml'
    shutil.copyfile(ROOT/'examples/Two-Cards.ml',manifest)
    rows=[]
    start=time.perf_counter()
    worker=subprocess.Popen(LAUNCH+['session'],cwd=home,env=s.ENV,stdin=subprocess.PIPE,
                            stdout=subprocess.PIPE,text=True)

    def request(args):
        worker.stdin.write(json.dumps(args)+'\n')
        worker.stdin.flush()
        return json.loads(worker.stdout.readline())

    try:
        s.need(not request([])['ok'],'bad request accepted')
        startup=s.elapsed(start)
        for size in ('original','32MiB'):
            if size=='32MiB':
                audio=data/'sound/tone.wav'
                with wave.open(str(audio),'wb') as f:
                    f.setparams((1,2,48000,0,'NONE','not compressed'))
                    rng=random.Random(43)
                    for _ in range(32):
                        f.writeframesraw(rng.randbytes(1024*1024))
                graph=oml.load(manifest)
                # Generate a separate synthetic project with fresh identities.
                ids={key:oml.fresh() for key in graph}
                for r in graph.values():
                    if r['kind']=='event':
                        continue
                    if r['kind']=='project':
                        r.update(revision=oml.fresh(),published=oml.now())
                        r.pop('parent',None)
                    for k in ('id','file','asset'):
                        if k in r: r[k]=ids[r[k]]
                    for k in ('requires','alternative','derivedFrom'):
                        if k in r: r[k]=[ids[i] for i in r[k]]
                    if r.get('path')==s.WAV:
                        raw=audio.read_bytes()
                        r.update(size=str(len(raw)),sha256=s.digest(raw),sha512=hashlib.sha512(raw).hexdigest())
                manifest.write_bytes(oml.encode(r for r in graph.values() if r['kind']!='event'))
            origin=home/size
            setup=s.run(home,*LAUNCH,'dataset',manifest,'--alias','media','--data',data,'--out',origin)
            pin=json.loads(setup.stdout)['commit']
            expected={p:s.digest((data.parent/'media'/p[5:]).read_bytes()) for p in s.truth('correct')}
            inventory=s.cached(origin)
            keys=''.join(inventory[p]['key']+'\n' for p in sorted(expected)).encode()
            byte_count=sum(int(inventory[p]['bytesize']) for p in expected)
            for cycle in range(6):
                for pos in range(len(MODES)):
                    mode=MODES[(pos+cycle)%len(MODES)]
                    with TemporaryDirectory(dir=home) as d:
                        folder=Path(d)
                        repo=folder/'clone'
                        s.git(folder,'clone','-q','--no-local',str(origin),str(repo))
                        s.identity(repo)
                        s.git(repo,'annex','init','trial')
                        s.need(not s.cached(repo) and s.git(repo,'rev-parse','HEAD')==pin,'Warm or wrong checkout')
                        out=folder/'output'
                        args=['recover',str(repo/'Project.ml'),'--select',s.CUT,'--alias','media',
                              '--commit',pin,'--repo',str(repo),'--from','origin','--audit','--paired-xml',
                              '--out',str(out)]
                        if mode=='direct': args.append('--direct')
                        get_ms=None
                        start=time.perf_counter()
                        if mode=='keys':
                            subprocess.run(['git','annex','get','--from=origin','--batch-keys','-J4','--quiet'],
                                           input=keys,cwd=repo,env=s.ENV,check=True,capture_output=True,timeout=120)
                            get_ms=s.elapsed(start)
                            stage=folder/'stage'
                            for name in sorted(expected):
                                path=stage/name
                                path.parent.mkdir(parents=True,exist_ok=True)
                                h=hashlib.sha256()
                                with (repo/name).open('rb') as src, path.open('xb') as dst:
                                    for block in iter(lambda:src.read(1024*1024),b''):
                                        h.update(block)
                                        dst.write(block)
                                s.need(h.hexdigest()==expected[name],'Source mismatch')
                                h=hashlib.sha256()
                                with path.open('rb') as src:
                                    for block in iter(lambda:src.read(1024*1024),b''): h.update(block)
                                s.need(h.hexdigest()==expected[name],'Destination mismatch')
                            stage.rename(out)
                        else:
                            response=request(args)
                            s.need(response['ok'] and response['audit']['ok'] and response['published'],response)
                        duration=s.elapsed(start)
                        actual={p.relative_to(out).as_posix():s.digest(p.read_bytes())
                                for p in out.rglob('*') if p.is_file()}
                        cached=s.cached(repo)
                        s.need(actual==expected and set(cached)==(set() if mode=='direct' else set(expected)),
                               'Wrong results')
                        rows.append(dict(mode=mode,size=size,bytes=byte_count,cycle=cycle+1,getOnlyMs=get_ms,
                                         deliveryMs=duration,cached=len(cached),verified=len(actual)))
                        print(size,mode,duration,file=sys.stderr,flush=True)
    finally:
        worker.stdin.close()
        worker.wait(timeout=30)
    return dict(startupAndProbeMs=startup,python=sys.version.split()[0],git=s.git(home,'--version'),
                annex=s.git(home,'annex','version','--raw'),trials=rows)


if __name__=='__main__':
    with TemporaryDirectory() as work:
        result=measure(Path(work).resolve())
    print(json.dumps(result,indent=2))
