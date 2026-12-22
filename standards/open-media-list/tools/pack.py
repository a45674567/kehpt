"""Build, detach or fully embed a native Open Media List 0.5 snapshot."""
import argparse
from copy import deepcopy
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import sys
from tempfile import TemporaryDirectory
import oml


def map_names(names):
    """Preserve portable paths. Store exact source text for any remapped name."""
    paths={}
    used=set()
    prefixes=set()
    for name in sorted(names):
        target='data/'+name
        try:
            oml.check_path(target)
            parts=target.lower().split('/')
            # Reserve one prefix for all renamed items.
            oml.require(parts[1]!='_mapped' and target.lower() not in used and target.lower() not in prefixes and
                        all('/'.join(parts[:n]) not in used for n in range(1,len(parts))),
                        'COLLISION',name)
        except oml.Invalid:
            suffix=Path(name).suffix
            suffix=suffix if re.fullmatch('[.][a-zA-Z0-9]{1,12}',suffix) else ''
            target='data/_mapped/'+hashlib.sha256(name.encode()).hexdigest()+suffix
        oml.require(target.lower() not in used,'DUPLICATE',name)
        used.add(target.lower())
        parts=target.lower().split('/')
        prefixes.update('/'.join(parts[:n]) for n in range(1,len(parts)))
        paths[name]=target
    return paths


def local_records(stage,source,terms):
    names=[]
    def fail(e):
        raise e
    for root,dirs,files in os.walk(source,onerror=fail):
        for d in dirs:
            oml.require(stat.S_ISDIR((Path(root)/d).lstat().st_mode),'TYPE','linked directory')
        for file in files:
            name=(Path(root)/file).relative_to(source).as_posix()
            oml.require(not re.search(r'[\x00-\x1f\x7f\ud800-\udfff]',name),'TEXT','unsafe filename')
            names.append(name)
    oml.require(names,'EMPTY','no media')
    project=dict(kind='project',id=oml.fresh(),name='Local inventory',license=terms,
                 description='Flat inventory. Edit dependencies have not been assessed.',
                 published=oml.now(),revision=oml.fresh(),recovery='Verify package media under data/.')
    rows=[project]
    for name,path in map_names(names).items():
        asset,fid,cid=oml.fresh(),oml.fresh(),oml.fresh()
        digest=hashlib.sha256()
        n=0
        dest=stage/path
        dest.parent.mkdir(parents=True,exist_ok=True)
        with oml.opened(source,name) as src,dest.open('xb') as out:
            for block in iter(lambda:src.read(1048576),b''):
                digest.update(block)
                out.write(block)
                n+=len(block)
        rec=dict(kind='file',id=fid,asset=asset,name=name,path=path,size=str(n),
                 sha256=digest.hexdigest(),role='document',mime='application/octet-stream')
        if 'data/'+name!=path:
            rec['sourcePath']=name
        rows.extend([dict(kind='asset',id=asset,name=name),rec,
                     dict(kind='copy',id=cid,file=fid,store='package',key=path)])
    return rows


def derive(old,mode):
    remove={k for k,c in old.items() if c.get('store')=='package'}
    remove.update(k for k,c in old.items() if c.get('copy') in remove)
    rows=[deepcopy(r) for k,r in old.items() if k not in remove]
    p=next(r for r in rows if r['kind']=='project')
    p.update(parent=[p['revision']],revision=oml.fresh(),published=oml.now())
    if mode=='detach':
        oml.require(all(r.get('store')!='media' for r in rows),'STORE','media alias already in use')
        p['recovery']='Map media to the original authorised data directory. Verify before use.'
    else:
        p['recovery']='All files are embedded under data/. Verify the copies before use.'
    for f in list(rows):
        if f['kind']=='file':
            rows.append(dict(kind='copy',id=oml.fresh(),file=f['id'],
                             store='media' if mode=='detach' else 'package',
                             key=f['path'][5:] if mode=='detach' else f['path']))
    return rows


def run(args,report):
    target=args.output.absolute()
    source=args.source
    mode=args.mode
    stores={'package':source if mode=='inventory' else source.parent}
    for val in args.store:
        alias,sep,folder=val.partition('=')
        oml.require(mode=='embed' and sep and folder and alias not in stores and
                    oml.ALIAS.fullmatch(alias),'STORE',alias)
        stores[alias]=Path(folder)
    oml.require(target.parent.is_dir() and not os.path.lexists(target),'OUTPUT','new destination required')
    if mode=='inventory':
        oml.require(stat.S_ISDIR(source.lstat().st_mode),'SOURCE','real directory required')
    for k,r in stores.items():
        if mode=='inventory' or k!='package':
            oml.require(not target.resolve().is_relative_to(r.resolve()),'OUTPUT','inside source store')
        else:
            oml.require(not target.resolve().is_relative_to((r/'data').resolve()),'OUTPUT','inside media')
    with TemporaryDirectory(dir=target.parent) as temp:
        stage=Path(temp)/'project'
        stage.mkdir(mode=0o700)
        if mode=='inventory':
            rows=local_records(stage,source,args.terms)
        else:
            old=oml.load(source)
            if mode=='detach':
                oml.require(all(f['embedded'] for f in oml.inventory(old)['files']),'SOURCE','need embedded data')
            else:
                oml.process(old,None,stores,stage,report)
            rows=derive(old,mode)
        g=oml.validate(rows)
        if mode!='inventory':
            oml.relink(old,g)
        roots={'media':source.parent/'data'} if mode=='detach' else {'package':stage}
        checks=oml.process(g,None,roots)
        oml.require(not checks['notChecked'],'INCOMPLETE','unmapped media')
        for check in checks['verified']:
            rows.append(dict(kind='event',id=oml.fresh(),copy=check['copy'],at=check['checkedAt'],
                             outcome='verified',agent='Open Media List 0.5 pack'))
        p=next(r for r in rows if r['kind']=='project')
        p['published']=oml.now()
        (stage/'Project.ml').write_bytes(oml.encode(rows))
        oml.load(stage/'Project.ml')
        oml.require(not os.path.lexists(target),'OUTPUT','destination appeared')
        stage.rename(target)
        report.update(output=str(target/'Project.ml'),storedChecks=checks['verified'],
                      mappedNames=sum('sourcePath' in r for r in rows),editor='untested')


if __name__=='__main__':
    cli=argparse.ArgumentParser(description=__doc__)
    cli.add_argument('mode',choices=['inventory','detach','embed'])
    cli.add_argument('source',type=Path)
    cli.add_argument('output',type=Path)
    cli.add_argument('--store',action='append',default=[])
    cli.add_argument('--terms',default='Rights unspecified. Obtain permission from the rights holder.')
    log={}
    try:
        run(cli.parse_args(),log)
        print(json.dumps(log,indent=2))
    except (ValueError,OSError) as e:
        print(json.dumps({**log,'error':str(e)}),file=sys.stderr)
        sys.exit(1)
