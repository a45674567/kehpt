"""Test local Git and Mercurial history plus domain-specific comparison on synthetic lists."""
import argparse
from hashlib import sha256,sha512
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from uuid import uuid5,NAMESPACE_URL
from review import oml

HERE=Path(__file__).resolve().parent
EX=HERE.parent/'examples'
CUT='data/cut.otio'
BASE=EX/'Two-Cards.ml'


def ensure(ok,reason):
    if not ok:
        raise ValueError(reason)


def uid(s):
    return uuid5(NAMESPACE_URL,'https://example.invalid/oml/v05/'+s).urn


def child(name):
    g=oml.load(BASE)
    p=next(x for x in g.values() if x['kind']=='project')
    p.update(parent=[p['revision']],revision=uid(name))
    files={x['path']:x for x in g.values() if x['kind']=='file'}
    img=files['data/B/C0001.MP4']
    audio=files['data/sound/tone.wav']
    if name=='label':
        g[img['asset']]['name']='B roll'
    elif name=='credit':
        g[audio['asset']]['name']='Location sound'
    elif name.startswith('cut-'):
        old=files[CUT]
        cp,=[x for x in g.values() if x.get('file')==old['id']]
        del g[old['id']],g[cp['id']]
        for eid in [k for k,e in g.items() if e.get("copy")==cp["id"]]:
            del g[eid]  # Leave old observations with the old snapshot.
        raw=(EX/'complete'/CUT).read_bytes()
        if name=='cut-left':
            raw=raw.replace(b'B/C0001.MP4',b'A/C0001.MP4')
            old['requires']=[files['data/A/C0001.MP4']['id'],audio['id']]
        else:
            raw=raw.replace(b'"Cut B"',b'"Client cut B"')
        old.update(id=uid(name+'file'),size=str(len(raw)),sha256=sha256(raw).hexdigest(),
                   sha512=sha512(raw).hexdigest())
        cp.update(id=uid(name+'copy'),file=old['id'],key=name+'.otio')
        g[old['id']]=old
        g[cp['id']]=cp
    elif name=='cycle1':
        img.setdefault('requires',[]).append(audio['id'])
    elif name=='cycle2':
        audio.setdefault('requires',[]).append(img['id'])
    else:
        raise ValueError(name)
    oml.relink(oml.load(BASE),g)
    return oml.encode(g.values())


def main(tmp,dest):
    env=dict(PATH=os.environ['PATH'],HOME=str(tmp),LC_ALL='C',GIT_CONFIG_NOSYSTEM='1',
             GIT_CONFIG_GLOBAL=os.devnull,HGPLAIN='1',HGRCPATH=os.devnull,
             HGUSER='Local Test <demo@example.invalid>',GIT_CEILING_DIRECTORIES=str(tmp))
    def run(wd,*args):
        return subprocess.run(args,cwd=wd,env=env,timeout=30,capture_output=True,check=True).stdout
    versions=dict(git=run(tmp,'git','--version').decode().strip(),
                  hg=run(tmp,'hg','--version').decode().splitlines()[0])
    results={}
    dest.mkdir()
    for case,names in [('separate-fields',('label','credit')),('two-cuts',('cut-left','cut-right')),
                       ('combined-cycle',('cycle1','cycle2'))]:
        folder=dest/case
        folder.mkdir()
        docs={'base':BASE.read_bytes(),'left':child(names[0]),'right':child(names[1])}
        for k,v in docs.items():
            (folder/(k+'.ml')).write_bytes(v)
        checks={}
        for system in ['git','hg']:
            wd=tmp/(case+system)
            wd.mkdir()
            def tool(*args):
                return run(wd,system,*args)
            tool('init','-q')
            if system=='git':
                tool('config','user.name','Local Test')
                tool('config','user.email','demo@example.invalid')
            def commit(k):
                (wd/'Project.ml').write_bytes(docs[k])
                tool('add','Project.ml') if k=='base' else None
                if system=='git':
                    tool('commit','-qam',k)
                    return tool('rev-parse','HEAD').strip().decode()
                tool('commit','-qm',k)
                return tool('log','-r','.','-T','{node}').decode()
            base=commit('base')
            left=commit('left')
            if system=='git':
                tool('checkout','-q','--detach',base)
            else:
                tool('update','-qr',base)
            right=commit('right')
            def get(rev):
                return tool('show',rev+':Project.ml') if system=='git' else tool('cat','-r',rev,'Project.ml')
            ensure(all(get(rev)==docs[k] for k,rev in [('base',base),('left',left),('right',right)]),system)
            checks[system]='all three snapshots exact'
        merge=subprocess.run(['git','merge-file','-p','left.ml','base.ml','right.ml'],
                             cwd=folder,env=env,capture_output=True,timeout=15)
        ensure(0<=merge.returncode<=127,'merge-file failed')
        proc=subprocess.run([sys.executable,'-B','-S',HERE/'review.py','base.ml','left.ml','right.ml',
                             '--select',CUT],cwd=folder,env=dict(PATH=str(tmp/'empty'),HOME=str(tmp)),
                            capture_output=True,timeout=15)
        ensure(proc.returncode==(0 if case=='separate-fields' else 2),proc.stderr or proc.stdout)
        diff=json.loads(proc.stdout)
        reasons={f['reason'] for f in diff['reviewFlags']}
        if case=='two-cuts':
            ensure('competing-path' in reasons and 'competing-edit-asset' in reasons,reasons)
        if case=='combined-cycle':
            ensure('combined-graph:CYCLE' in reasons,reasons)
        ensure(all((folder/(k+'.ml')).read_bytes()==v for k,v in docs.items()),'mutation')
        results[case]=dict(history=checks,gitMergeFileExit=merge.returncode,review=diff)
    (dest/'results.json').write_text(json.dumps(dict(versions=versions,cases=results),indent=2)+'\n')
    print(json.dumps({k:[r['gitMergeFileExit'],r['review']['reviewFlags']] for k,r in results.items()}))


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('new_folder',type=Path)
    with TemporaryDirectory() as t:
        main(Path(t).resolve(),parser.parse_args().new_folder.absolute())
