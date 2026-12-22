"""End-to-end Linux handover on a synthetic dataset. No external repository input."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
from test_offline import ROOT,CUT,REQUIRED,install_plain,plain_cli


def check(condition,message):
    if not condition:
        raise RuntimeError(message)


def exercise(base):
    home=base/'home'
    home.mkdir()
    (home/'.gitconfig').write_text('[user]\n name = Demo\n email = demo@example.invalid\n')
    env=dict(PATH=os.environ['PATH'],HOME=str(home),LANG='C.UTF-8',TMPDIR=str(base),
             GIT_ALLOW_PROTOCOL='file',GIT_CONFIG_NOSYSTEM='1',GIT_CEILING_DIRECTORIES=str(base.parent),
             GIT_TERMINAL_PROMPT='0',DATALAD_CHECK_FOR_UPDATES='false',PYTHONDONTWRITEBYTECODE='1')
    def run(cwd,*args):
        p=subprocess.run(args,cwd=cwd,env=env,capture_output=True,timeout=150,text=True)
        check(not p.returncode,p.stderr or p.stdout)
        return p.stdout.strip()
    origin,clone,plain=base/'origin',base/'clone',base/'plain'
    plain.mkdir()
    run(base,'git','init','-q')
    run(base,'git','commit','-qm','Isolate temporary trial','--allow-empty')
    run(base,'datalad','create',origin)
    shutil.copyfile(ROOT/'examples/Two-Cards.ml',origin/'Project.ml')
    shutil.copytree(ROOT/'examples/complete/data',origin/'data')
    with (origin/'.gitattributes').open('a') as out:
        out.write('\n* annex.backend=SHA256E\n/Project.ml -text -filter annex.largefiles=nothing\n')
    run(origin,'datalad','save','-m','Save portable list and media')
    pin=run(origin,'git','rev-parse','HEAD')
    run(base,'datalad','clone',origin,clone)
    for dataset in (clone,origin):
        run(dataset,"git","config","--local","user.name","Demo")
        run(dataset,"git","config","--local","user.email","demo@example.invalid")
    check(not run(clone,'git','annex','find','--in=here'),'unexpected local objects')
    check((clone/'Project.ml').read_bytes()==(ROOT/'examples/Two-Cards.ml').read_bytes(),'list changed')
    options=[clone/'Project.ml','--repo',clone,'--commit',pin,'--alias','media','--select',CUT]
    def adapter(action,*more):
        return json.loads(run(base,sys.executable,'-B','-S',ROOT/'annex/recover.py',action,*options,*more))
    plan=adapter('plan','--hints')
    check(not run(clone,'git','annex','find','--in=here'),'preflight fetched media')
    check(plan['totalBytes']=='114265','unexpected plan')
    receipt=adapter('recover','--from','origin','--audit','--paired-xml','--out',plain/'transfer')
    check(receipt['published'] and receipt['audit']['ok'],'audit failed')
    check(sorted(run(clone,'git','annex','find','--in=here').splitlines())==REQUIRED,'wrong payload')
    install_plain(plain)
    shutil.copyfile(clone/'Project.ml',plain/'Project.ml')
    # Make both original paths unavailable before invoking the portable tools.
    clone.rename(base/'disconnected')
    origin.rename(base/'offline')
    args=['Project.ml','--select',CUT,'--store','media=transfer/data']
    verified=plain_cli(plain,'verify',*args)
    check([x['path'] for x in verified['verified']]==REQUIRED,'plain reader failed')
    recovered=plain_cli(plain,'recover',*args,'--audit','--paired-xml','--out','delivered')
    check(recovered['audit']['ok'],'plain audit failed')
    for path in REQUIRED:
        check((plain/'delivered'/path).read_bytes()==(ROOT/'examples/complete'/path).read_bytes(),path)
    return dict(source='local DataLad dataset',formatVersion=verified['formatVersion'],initialPayloads=0,
                planFetched=0,annexPaths=REQUIRED,bytes=plan['totalBytes'],annexAudit=receipt['audit']['ok'],
                gitOnRecipientPath=False,sitePackages=False,portableChecks=len(verified['verified']),
                portableAudit=recovered['audit']['ok'],allPayloadBytesMatched=True,editor='untested')


if __name__=='__main__':
    with TemporaryDirectory() as tmp:
        print(json.dumps(exercise(Path(tmp).resolve()),indent=2))
