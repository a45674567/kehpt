"""Create a local OML 0.5 handover from one trusted, portable edit."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil

import sys
from tempfile import TemporaryDirectory
import oml

sys.path.insert(0, str(oml.BASE))
MIME = {'.mp4':'video/mp4', '.mov':'video/quicktime', '.wav':'audio/wav',
        '.mp3':'audio/mpeg', '.flac':'audio/flac', '.png':'image/png',
        '.jpg':'image/jpeg', '.jpeg':'image/jpeg'}
EDITS = {'.otio':'application/json', '.mlt':'application/xml', '.blend':'application/x-blender'}
PORTABLE = oml.PATH


def valid(key):
    if not isinstance(key, str) or not PORTABLE.fullmatch('data/'+key):
        return False
    try:
        oml.check_path('data/'+key)
        return True
    except oml.Invalid:
        return False


def unique(items):
    result={}
    for key,value in items:
        oml.require(key not in result,'REPORT','duplicate member')
        result[key]=value
    return result


def inspect(edit, raw, report):
    ext = edit.suffix.lower()
    if ext == '.blend':
        oml.require(report is not None, 'REPORT', 'supply a trusted Blender scan')
        with oml.opened(report.parent, report.name) as f:
            evidence = f.read(oml.LIMIT+1)
        oml.require(len(evidence) <= oml.LIMIT, 'LIMIT','report')
        result = json.loads(evidence.decode("utf-8"),object_pairs_hook=unique)
        oml.require(isinstance(result,dict) and set(result) == {'refs','issues','sha256'} and
                    result['sha256'] == hashlib.sha256(raw).hexdigest() and
                    all(isinstance(result[k], list) and all(isinstance(v,str) for v in result[k])
                        for k in ('refs','issues')), 'REPORT','invalid or for another edit')
        result['issues'] = [f'Blender scanner reported gap {i+1}' for i in range(len(result['issues']))]
        method = 'Blender 4.3 VSE movie and sound strips'
    else:
        oml.require(report is None, 'REPORT','Blender only')
        if ext == '.otio':
            from adapters.otio import scan
            method = 'OTIO JSON external references'
        elif ext == '.mlt':
            from adapters.mlt import scan
            method = 'MLT XML avformat producers'
        else:
            raise oml.Invalid('FORMAT: expected .otio, .mlt or .blend')
        result = scan(raw)
    return result, method


def build(edit, folder, paired, report):
    oml.require(valid(edit.name), 'PATH','use a portable edit filename')
    with oml.opened(edit.parent, edit.name) as f:
        raw = f.read(oml.LIMIT+1)
    oml.require(len(raw) <= oml.LIMIT, 'LIMIT','edit above 16 MiB')
    result, method = inspect(edit, raw, report)
    if paired:
        method += ' plus required same-stem uppercase XML for video'
    refs = list(dict.fromkeys(result['refs']))
    issues = list(dict.fromkeys(result['issues']))
    active = set(refs)
    candidates = [x for x in dict.fromkeys(result.get('alternatives',[])) if x not in active]
    alternatives,skipped=[],[]
    oml.require(len(candidates)+len(refs)<=4000,'LIMIT','too many targets')
    oml.require(len(refs) <= 4000, 'LIMIT', 'too many references')
    (folder/edit.name).write_bytes(raw)
    files, assets, links = {}, [], []
    def stage(name, mime, role):
        if name in files:
            return files[name]
        try:
            with oml.opened(edit.parent, name) as src:
                dst = folder/name
                dst.parent.mkdir(parents=True, exist_ok=True)
                digest=hashlib.sha256()
                count=0
                with dst.open('xb') as out:
                    for chunk in iter(lambda:src.read(1024*1024),b''):
                        digest.update(chunk)
                        count+=len(chunk)
                        out.write(chunk)
        except (FileNotFoundError, NotADirectoryError):
            return None
        rec = dict(key='f'+str(len(files)),source=name,path='data/'+name,
                   mime=mime,role=role,external=True,sha256=digest.hexdigest(),size=str(count))
        files[name] = rec
        return rec
    for i, ref in enumerate(refs, 1):
        if not valid(ref):
            issues.append(f'Reference {i} is not a supported relative path')
            continue
        ext = Path(ref).suffix.lower()
        if ext not in MIME:
            issues.append(f'Reference {i} has unsupported media type')
            continue
        record = stage(ref, MIME[ext], 'original')
        if not record:
            issues.append(f'Reference {i} is unavailable')
            continue
        group = [record]
        if paired and MIME[ext].startswith('video/'):
            xml = Path(ref).with_suffix('.XML').as_posix()
            first = xml not in files
            companion = stage(xml, 'application/xml', 'sidecar')
            if companion:
                record['requires'] = [companion['key']]
                if first:
                    group.append(companion)
            else:
                issues.append(f'Required XML for reference {i} is unavailable')
                record['unresolved'] = ['Required XML sidecar missing']
        links.append(record['key'])
        assets.append(dict(key=record['key'], name=ref, files=group))
    for i,ref in enumerate(candidates,1):
        ext=Path(ref).suffix.lower()
        if not valid(ref) or ext not in MIME or ref in files:
            skipped.append(i)
            continue
        rec=stage(ref,MIME[ext],'original')
        if not rec:
            skipped.append(i)
            continue
        assets.append(dict(key=rec['key'],name=ref,files=[rec]))
        alternatives.append(rec['key'])
    if not links and not issues:
        issues.append('No supported external media identified')
    coverage = 'partial' if issues and links else 'unknown' if issues else 'complete'
    cut = dict(key='edit', source=edit.name, path='data/'+edit.name, mime=EDITS[edit.suffix.lower()],
               role='edit', external=False, discovery='scan', method=method, coverage=coverage)
    cut.update(sha256=hashlib.sha256(raw).hexdigest(),size=str(len(raw)))
    if alternatives:
        cut['alternative']=alternatives
    if links:
        cut['requires'] = links
    if issues:
        cut['unresolved'] = list(dict.fromkeys(issues))
    assets.append(dict(key='edit', name=edit.name, files=[cut]))
    return assets, cut, skipped


def export(args):
    target=args.output.absolute()
    oml.require(target.parent.is_dir() and not os.path.lexists(target),'OUTPUT','need a fresh directory')
    oml.require(not target.resolve().is_relative_to(args.edit.parent.resolve()),'OUTPUT','inside edit folder')
    with TemporaryDirectory(dir=target.parent) as tmp:
        dest=Path(tmp)/'result'
        folder=dest/'complete/data'
        folder.mkdir(parents=True)
        assets,cut,skipped=build(args.edit,folder,args.paired_xml,args.blender_report)
        small=dest/'offline/data'
        small.mkdir(parents=True)
        shutil.copyfile(folder/args.edit.name,small/args.edit.name)
        ids={f['key']:oml.fresh() for a in assets for f in a['files']}
        base=[]
        for a in assets:
            owner=oml.fresh()
            base.append(dict(kind='asset',id=owner,name=a['name']))
            for f in a['files']:
                rec=dict(kind='file',id=ids[f['key']],asset=owner,name=f['source'])
                for k in ('path','mime','size','sha256','role','unresolved','method','coverage','discovery'):
                    if k in f:
                        rec[k]=f[k]
                for k in ('requires','alternative'):
                    if k in f:
                        rec[k]=[ids[x] for x in f[k]]
                base.append(rec)
        project=dict(kind='project',id=oml.fresh(),name=args.name or args.edit.name,
                     description='Recovery list for a saved edit',license=args.terms,
                     recovery='Check all selected bytes. Map shelf to the authorised complete media directory.')
        prev=None
        for which in ('complete','offline'):
            root=dest/which
            p=dict(project,revision=oml.fresh(),published=oml.now())
            if prev:
                p['parent']=[prev]
            rows=[p]+base
            for f in base:
                if f['kind']!='file':
                    continue
                local=which=='complete' or f['role']=='edit'
                rows.append(dict(kind='copy',id=oml.fresh(),file=f['id'],
                                 store='package' if local else 'shelf',
                                 key=f['path'] if local else f['path'][5:]))
            stores={'package':root,'shelf':folder}
            checks=oml.process(oml.validate(rows),None,stores)
            oml.require(not checks['notChecked'],'UNCHECKED',which)
            for item in checks['verified']:
                rows.append(dict(kind='event',id=oml.fresh(),copy=item['copy'],at=item['checkedAt'],
                                 outcome='verified',agent='Open Media List scanner 0.5'))
            p['published']=oml.now()
            manifest=root/'Project.ml'
            manifest.write_bytes(oml.encode(rows))
            graph=oml.load(manifest)
            if prev:
                oml.relink(first,graph)
            first=graph
            prev=p['revision']
        plan=oml.inventory(graph,cut['path'])
        oml.require(not os.path.lexists(target),'OUTPUT','destination appeared')
        dest.rename(target)
    return dict(output=str(target),coverage=cut['coverage'],method=cut['method'],
                unlistedAlternativeIndices=skipped,verifiedFiles=len(checks['verified']),
                editor='untested',offlinePlan=plan)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('edit',type=Path)
    p.add_argument('output',type=Path)
    p.add_argument('--paired-xml',action='store_true',help='require a same-stem .XML companion for each video')
    p.add_argument('--blender-report',type=Path)
    p.add_argument('--name')
    p.add_argument('--terms',default='Rights unspecified. Obtain permission from the rights holder.')
    result = export(p.parse_args())
    print(json.dumps(result,indent=2))
    return 0 if result['coverage']=='complete' else 2


if __name__=='__main__':
    try:
        sys.exit(main())
    except (ValueError,OSError,RecursionError) as err:
        print(json.dumps({'error':str(err)}),file=sys.stderr)
        sys.exit(1)
