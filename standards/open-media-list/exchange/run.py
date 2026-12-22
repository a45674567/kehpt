"""Compare standalone readers as black boxes. No resolver, parser or database is shared."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
KIT = HERE.parent
FIELDS = ('projectId','revision','selected','totalBytes','externalBytes',
          'unresolved','declaredCoverageComplete','incompleteEdits')


def require(ok,detail):
    if not ok:
        raise ValueError(detail)


def hashfile(path):
    return sha256(path.read_bytes()).hexdigest()


def contents(path):
    """Order-insensitive byte comparison only. No field decoding or graph traversal."""
    rows=path.read_bytes().split(b'\n')
    require(rows[0] in (b'Open Media List 0.3',b'Open Media List 0.4',b'Open Media List 0.5'),path)
    require(rows[-1]==b'' and rows[-2]==b'seal\t'+sha256(b'\n'.join(rows[:-2])+b'\n').hexdigest().encode(),path)
    records=[]
    pending=[]
    for line in rows[1:-2]:
        if line==b'end':
            records.append((pending[0],sorted(pending[1:])))
            pending=[]
        else:
            pending.append(line)
    require(not pending,path)
    return sorted(records)


def ordered(obj):
    d=dict(obj)
    for field in ('selected','unresolved','incompleteEdits'):
        if field in d:
            d[field]=sorted(d[field],key=lambda x: x['path'] if isinstance(x,dict) else x)
    return d


def exercise(cpp,rust,out):
    native={'cpp':cpp,'rust':rust}
    node=shutil.which('node')
    require(node,'Node required for four-way check')
    readers={'cpp':[cpp,'plan'],'rust':[rust,'plan'],'node':[node,KIT/'node/read.mjs'],
             'python':[sys.executable,'-B','-S',KIT/'tools/oml.py','plan']}
    out.mkdir()
    env={'PATH':str(out/'missing-bin'),'HOME':str(out.absolute()),'LC_ALL':'C','PYTHONUTF8':'1'}
    def cli(*cmd,code=0):
        p=subprocess.run(cmd,cwd=out,env=env,capture_output=True,timeout=20)
        require(p.returncode==code, (cmd,code,p.returncode,p.stderr[:500]))
        return p.stdout
    def plan(reader,path,select,goal=None,valid=True):
        code=1 if not valid else 2 if goal and not goal['declaredCoverageComplete'] else 0
        raw=cli(*readers[reader],path,*((['--select',select] if reader=='python' else [select]) if select else []),code=code)
        if not valid:
            return
        obj=json.loads(raw)
        value=ordered({k:obj[k] for k in FIELDS})
        if goal:
            require(all(value[k]==v for k,v in ordered(goal).items()),(reader,path.name,value,goal))
        return value
    rawdir=out/'outputs'
    rawdir.mkdir()
    results=[]
    def exchange(folder,src,selection,expected,writer,receiver):
        target=folder/(writer+'.ml')
        cli(native[writer],'rewrite',src,target)
        require(target.read_bytes().startswith(b'Open Media List 0.5\n'),target)
        require(contents(src)==contents(target),('records',src,target))
        parsed=plan(receiver,target,selection,expected)
        back=folder/(writer+'-via-'+receiver+'.ml')
        cli(native[receiver],'rewrite',target,back)
        require(contents(src)==contents(back) and back.read_bytes().startswith(b'Open Media List 0.5\n'),back)
        plan(writer,back,selection,expected)
        return dict(sender=writer,receiver=receiver,receivedPlan=parsed,
                    outputSHA256=hashfile(target),returnSHA256=hashfile(back),recordBytesPreserved=True)
    for label,store,name in [('public',KIT/'conformance','cases.json'),('holdout',HERE/'holdout','holdout.json')]:
        for c in json.loads((store/name).read_text())['cases']:
            source=store/c['file']
            original=hashfile(source)
            select=c.get('select')
            verdict={}
            for reader in readers:
                verdict[reader]=plan(reader,source,select,c.get('plan'),c['valid'])
            require(all(v==verdict['cpp'] for v in verdict.values()),(c['id'],verdict))
            row=dict(group=label,id=c['id'],input=source.relative_to(KIT).as_posix(),sha256=original,
                     valid=c['valid'],select=select,agreed=list(verdict))
            if c['valid']:
                folder=rawdir/(label+'-'+c['id'])
                folder.mkdir()
                src=folder/'input.ml'
                shutil.copyfile(source,src)
                row['routes']=[exchange(folder,src,select,verdict['cpp'],a,b) for a,b in
                               [('cpp','rust'),('rust','cpp')]]
                require(hashfile(src)==original,'source changed')
            else:
                for exe in native.values():
                    cli(exe,'rewrite',source,rawdir/'bad.ml',code=1)
                    require(not (rawdir/'bad.ml').exists(),'invalid input published')
            require(original==hashfile(source),'fixture changed')
            results.append(row)
    # Independent first-generation lists for two real payload types.
    fresh=[]
    for filename in ('complete/data/sound/tone.wav','still/data/bars.png'):
        payload=KIT/'examples'/filename
        for a,b in [('cpp','rust'),('rust','cpp')]:
            folder=rawdir/(a+'-created-'+payload.stem)
            folder.mkdir()
            src=folder/'new.ml'
            cli(native[a],'create',payload,src)
            st=hashfile(src)
            cli(native[a],'create',payload,src,code=1)
            require(st==hashfile(src),'overwrote list')
            foreign=plan(b,src,None)
            require(foreign['totalBytes']==str(payload.stat().st_size)==foreign['externalBytes']
                    and len(foreign['selected'])==1,'unexpected size or selection')
            returned=folder/'return.ml'
            cli(native[b],'rewrite',src,returned)
            require(contents(src)==contents(returned),'authoring round trip')
            for reader in readers:
                plan(reader,returned,None,foreign)
            with TemporaryDirectory(dir=out) as tmp:
                dest=Path(tmp)/'new'
                result=json.loads(cli(sys.executable,'-B','-S',KIT/'tools/oml.py','recover',returned,
                                      '--store','shelf='+str(payload.parent),'--out',dest))
                require(len(result['staged'])==1 and hashfile(dest/'data'/payload.name)==hashfile(payload),'payload')
            fresh.append(dict(author=a,reader=b,source=filename,sha256=hashfile(payload),receivedPlan=foreign,
                              inputSHA256=st,returnSHA256=hashfile(returned),recovered=True))
    report=dict(system=platform.system(),architecture=platform.machine(),python=platform.python_version(),
                node=cli(node,'--version').decode().strip(),gitOnPath=False,
                binarySHA256={k:hashfile(p) for k,p in native.items()},fixtures=len(results),
                accepted=sum(x['valid'] for x in results),routes=sum(len(x.get('routes',[])) for x in results),
                newLists=fresh,cases=results)
    (out/'results.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf8')
    print(json.dumps({k:report[k] for k in ('fixtures','accepted','routes')},indent=2))


if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('cpp',type=Path)
    p.add_argument('rust',type=Path)
    p.add_argument('new_directory',type=Path)
    a=p.parse_args()
    exercise(a.cpp.resolve(),a.rust.resolve(),a.new_directory.absolute())
