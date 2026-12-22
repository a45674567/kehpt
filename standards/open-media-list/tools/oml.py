"""Open Media List 0.5. Native manifest parser, planner and POSIX recovery."""
import argparse
import errno
from collections import defaultdict
from contextlib import contextmanager
from datetime import datetime, timezone
from graphlib import TopologicalSorter, CycleError
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import sys
from tempfile import TemporaryDirectory
from uuid import uuid4

BASE = Path(__file__).resolve().parents[1]
LIMIT = 16 * 1024 * 1024
MAGIC = b'Open Media List 0.5\n'
MAGIC_04 = b'Open Media List 0.4\n'
MAGIC_03 = b'Open Media List 0.3\n'
UUID = re.compile(r'urn:uuid:[0-9a-f]{8}-[0-9a-f]{4}-[1-8][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}')
ALIAS = re.compile('[a-z][a-z0-9-]{0,62}')
EXT = re.compile(r'x-[a-z0-9-]+(?:[.][a-z0-9-]+){2,}')
PATH = re.compile(r'[A-Za-z0-9_~-][A-Za-z0-9_~.-]*(?:/[A-Za-z0-9_~-][A-Za-z0-9_~.-]*)*')
FIELDS = {
    'project': 'name description license published revision parent* recovery',
    'asset': 'name',
    'file': ('asset name path mime size sha256 sha512? role sourcePath? requires* alternative* '
             'derivedFrom* coverage? discovery? method? unresolved*'),
    'copy': 'file store key version? domain?',
    'event': 'copy at outcome agent',
}
REPEAT = {k[:-1] for row in FIELDS.values() for k in row.split() if k.endswith('*')}


class Invalid(ValueError):
    pass


def require(ok, code, detail):
    if not ok:
        raise Invalid(f'{code}: {detail}')


def fresh():
    return uuid4().urn


def check_path(path):
    require(len(path)<=1024 and PATH.fullmatch(path),'PATH',path)
    for part in path.split('/'):
        require(len(part)<=200 and not part.endswith('.') and not re.fullmatch(
            'CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9]',part.split('.')[0],re.I),'PATH',path)


def timestamp(value):
    require(re.fullmatch(r'[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z',value),'TIME',value)
    datetime.strptime(value,'%Y-%m-%dT%H:%M:%SZ')


def parse(data):
    require(len(data)<=LIMIT,'LIMIT','sample reader limit 16 MiB')
    require(data.startswith((MAGIC, MAGIC_04, MAGIC_03)),'HEADER','expected Open Media List 0.5, 0.4 or 0.3')
    tail=data[-70:]
    require(re.fullmatch(rb'seal\t[0-9a-f]{64}\n',tail) and data[-71:-70]==b'\n','FRAME','invalid footer')
    require(hashlib.sha256(data[:-70]).hexdigest().encode()==tail[5:-1],'SEAL','manifest changed')
    lines=data[len(MAGIC):-70].decode('utf-8').split('\n')
    records=[]
    record=None
    for i,line in enumerate(lines[:-1],2):
        if line=='end':
            require(record is not None,'END',i)
            records.append(record)
            record=None
            continue
        require(line.count('\t')==1,'LINE',i)
        k,v=line.split('\t')
        if record is None:
            require(k in FIELDS,'KIND',i)
            record={'kind':k,'id':v}
        elif k in REPEAT:
            record.setdefault(k,[]).append(v)
        else:
            require(k not in record,'DUPLICATE',i)
            record[k]=v
    require(record is None,'END','unclosed record')
    return records


def encode(records):
    records=list(records)
    validate(records)
    lines=[]
    for r in records:
        lines.append(r['kind']+'\t'+r['id'])
        for k,v in r.items():
            if k not in ('kind','id'):
                lines.extend(k+'\t'+item for item in (v if k in REPEAT else [v]))
        lines.append('end')
    body=MAGIC+('\n'.join(lines)+'\n').encode()
    require(len(body)+70<=LIMIT,'LIMIT','sample writer limit 16 MiB')
    return body+b'seal\t'+hashlib.sha256(body).hexdigest().encode()+b'\n'


def validate(records):
    graph={}
    groups={k:{} for k in FIELDS}
    for r in records:
        kind,key=r.get('kind',''),r.get('id','')
        require(kind in FIELDS and UUID.fullmatch(key) and key not in graph,'IDENTITY',key)
        graph[key]=groups[kind][key]=r
        names=FIELDS[kind].split()
        allowed={n.rstrip('?*') for n in names}|{'id','kind'}
        require(all(n in r for n in names if not n.endswith(('?','*'))),'REQUIRED',key)
        for field,value in r.items():
            require(field in allowed or EXT.fullmatch(field),'FIELD',field)
            vals=value if field in REPEAT else [value]
            require(isinstance(vals,list) and vals,'TYPE',field)
            for v in vals:
                require(isinstance(v,str) and re.search(r'[^\s\ufeff]',v) and
                        not re.search(r'[\x00-\x1f\x7f\ud800-\udfff]',v),'TEXT',field)
            require(len(vals)==len(set(vals)),'DUPLICATE',field)
    projects,assets,files,copies,events=groups.values()
    require(len(projects)==1 and assets,'ROOT','one project and one or more assets')
    project=next(iter(projects.values()))
    timestamp(project['published'])
    revs=[project['revision'],*project.get('parent',[])]
    require(len(revs)==len(set(revs)) and all(UUID.fullmatch(x) and x not in graph for x in revs),'REVISION','identity conflict')
    require({f['asset'] for f in files.values()}==assets.keys(),'MEMBERSHIP','asset')
    require({c['file'] for c in copies.values()}==files.keys(),'MEMBERSHIP','file')
    destinations=set()
    edges={}
    for key,f in files.items():
        p=f['path']
        check_path(p)
        require(p.startswith('data/') and p.lower() not in destinations,'DESTINATION',p)
        destinations.add(p.lower())
        require(re.fullmatch('[a-z0-9][a-z0-9!#$&^_.+-]*/[a-z0-9][a-z0-9!#$&^_.+-]*',f['mime']),'MIME',key)
        require(re.fullmatch('0|[1-9][0-9]{0,19}',f['size']) and int(f['size'])<2**64,'SIZE',key)
        for name,n in [('sha256',64),('sha512',128)]:
            if name in f:
                require(len(f[name])==n and re.fullmatch('[0-9a-f]+',f[name]),'HASH',key)
        role=f['role']
        require(role in ('original','proxy','preview','derivative','edit','sidecar','document'),'ROLE',key)
        src,deps,alt=(f.get(k,[]) for k in ('derivedFrom','requires','alternative'))
        require(all(x in files and x!=key for x in deps+src+alt),'REFERENCE',key)
        require(not alt or (role=='edit' and not set(alt).intersection(deps)),'ALTERNATIVE',key)
        require(bool(src)==(role in ('proxy','preview','derivative')),'SOURCE',key)
        if role in ('proxy','preview'):
            require(len(src)==1 and files[src[0]]['asset']==f['asset'] and
                    files[src[0]]['role'] in ('original','derivative'),'SOURCE',key)
        edges[key]=src+deps
        if role=='edit':
            cov,how=f.get('coverage'),f.get('discovery')
            require(cov in ('complete','partial','unknown') and
                    (cov!='complete' or (deps and 'unresolved' not in f)) and
                    (cov!='partial' or 'unresolved' in f),'COVERAGE',key)
            require(how in ('scan','mixed','manual','unspecified') and
                    ('method' in f)==(how in ('scan','mixed')),'DISCOVERY',key)
        else:
            require(not {'coverage','discovery','method'}.intersection(f),'EDIT',key)
    for p in destinations:
        parts=p.split('/')
        require(not any('/'.join(parts[:i]) in destinations for i in range(1,len(parts))),'COLLISION',p)
    try:
        list(TopologicalSorter(edges).static_order())
    except CycleError as e:
        raise Invalid('CYCLE: dependency or lineage') from e
    slots=defaultdict(dict)
    embedded=set()
    for key,c in copies.items():
        store,name=c['store'],c['key']
        check_path(name)
        require(ALIAS.fullmatch(store) and ALIAS.fullmatch(c.get('domain','local')),'ALIAS',key)
        require(re.fullmatch('[a-zA-Z0-9._~+-]{1,256}',c.get('version','0')),'VERSION',key)
        f=files[c['file']]
        if store=='package':
            require(name==f['path'] and 'version' not in c and c['file'] not in embedded,'BINDING',key)
            embedded.add(c['file'])
        sig=slots[store,name,c.get('version')]
        for k in ('size','sha256','sha512'):
            if k in f:
                require(sig.setdefault(k,f[k])==f[k],'LOCATOR',key)
    for key,e in events.items():
        timestamp(e['at'])
        require(e['copy'] in copies and e['at']<=project['published'] and
                e['outcome'] in ('verified','mismatch','missing','unreachable'),'EVENT',key)
    return graph


def relink(old,new):
    """Check continuity for two snapshots of the same project."""
    a,b=(next(r for r in g.values() if r['kind']=='project') for g in (old,new))
    require(a['id']==b['id'] and a['revision'] in b.get('parent',[]),'PARENT',b['revision'])
    for key in old.keys() & new.keys():
        x,y=old[key],new[key]
        require(x['kind']==y['kind'],'IDENTITY',key)
        fields={'file':['size','sha256','role'],'copy':['file','store','key','version'],
                'event':['copy','at','outcome','agent']}.get(x['kind'],[])
        if 'sha512' in x and 'sha512' in y:
            fields=fields+['sha512']
        require(all(x.get(k)==y.get(k) for k in fields),'REUSE',key)
        require(all(y.get(k)==v for k,v in x.items() if k.startswith('x-')),'EXTENSION',key)


@contextmanager
def opened(root, name):
    """Open a validated relative path beneath a trusted directory. Never follow links."""
    parts = name.split("/")
    require(all(s not in ("", ".", "..") and "\\" not in s for s in parts), "PATH", name)
    flags = os.O_RDONLY | os.O_NOFOLLOW
    fd = os.open(root, flags | os.O_DIRECTORY)
    try:
        for s in parts[:-1]:
            sub = os.open(s, flags | os.O_DIRECTORY, dir_fd=fd)
            os.close(fd)
            fd = sub
        with os.fdopen(os.open(parts[-1], flags | os.O_NONBLOCK, dir_fd=fd), "rb") as stream:
            require(stat.S_ISREG(os.fstat(stream.fileno()).st_mode) and os.fstat(stream.fileno()).st_nlink == 1, "TYPE", name)
            yield stream
    finally:
        os.close(fd)



def load_versioned(path):
    path=Path(path)
    with opened(path.parent,path.name) as f:
        raw=f.read(LIMIT+1)
    return validate(parse(raw)), raw.split(b'\n',1)[0].split()[-1].decode('ascii')


def load(path):
    return load_versioned(path)[0]


def by_file(g):
    copies=defaultdict(list)
    for c in g.values():
        if c['kind']=='copy':
            copies[c['file']].append(c['id'])
    return copies


def select(g,path=None):
    files={k:f for k,f in g.items() if f['kind']=='file'}
    todo=[k for k,f in files.items() if path is None or f['path']==path]
    require(todo,'SELECTION',path)
    chosen=set()
    while todo:
        k=todo.pop()
        if k not in chosen:
            chosen.add(k)
            todo.extend(files[k].get('requires',[]))
    chosen=sorted((files[k] for k in chosen),key=lambda f:f['path'])
    pending=[]
    for f in chosen:
        pending.extend(f.get('unresolved',[]))
        if f.get('coverage','complete')!='complete':
            pending.append(f["path"]+" coverage "+f["coverage"])
    return chosen,pending


def inventory(g,path=None):
    project=next(r for r in g.values() if r['kind']=='project')
    files,pending=select(g,path)
    copies=by_file(g)
    stores={f['id']:sorted(g[c]['store'] for c in copies[f['id']]) for f in files}
    return dict(projectId=project['id'],revision=project['revision'],
        edits=[dict(path=f['path'],coverage=f['coverage'],discovery=f['discovery'],
                    method=f.get('method'),alternatives=f.get('alternative',[]))
               for f in files if f['role']=='edit'],
        declaredCoverageComplete=not pending,
        incompleteEdits=[dict(path=f["path"],coverage=f["coverage"]) for f in files
                         if f.get("coverage","complete")!="complete"],
        unresolved=sorted({v for f in files for v in f.get("unresolved",[])}),
        selected=sorted(f['id'] for f in files),
        totalBytes=str(sum(int(f['size']) for f in files)),
        externalBytes=str(sum(int(f['size']) for f in files if 'package' not in stores[f['id']])),
        files=[dict(localPath=f['path'],identifier=f['id'],role=f['role'],
                    embedded='package' in stores[f['id']],stores=stores[f['id']]) for f in files])


def check_bytes(stream, f, sink=None):
    h = hashlib.sha256()
    extra = hashlib.sha512() if "sha512" in f else None
    n = 0
    for block in iter(lambda: stream.read(1024*1024), b""):
        n += len(block)
        require(n <= int(f["size"]), "MISMATCH", f["path"])
        h.update(block)
        if extra:
            extra.update(block)
        if sink is not None:
            sink.write(block)
    require(str(n)==f["size"] and h.hexdigest()==f["sha256"] and
            (not extra or extra.hexdigest()==f["sha512"]), "MISMATCH", f["path"])


def now():
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


@contextmanager
def output_step(receipt, path, phase):
    """A write error is not evidence against the source."""
    try:
        yield
    except (ValueError, OSError) as err:
        receipt["outputFailure"] = dict(path=path, phase=phase)
        raise Invalid(f"OUTPUT: {phase} {path} ({err})") from err


class StagedWriter:
    def __init__(self, stream, receipt, path):
        self.stream, self.receipt, self.path = stream, receipt, path

    def write(self, block):
        with output_step(self.receipt, self.path, "write"):
            n = self.stream.write(block)
            require(n == len(block), "OUTPUT", "short write")
            return n


def process(g, path, stores, output=None, receipt=None):
    files, pending = select(g, path)
    result = {} if receipt is None else receipt
    result.update(verified=[], notChecked=[], unresolved=pending, editor="untested",
                  copies=[], staged=[], selected=[f["path"] for f in files])
    choices = []
    copies = by_file(g)
    for f in files:
        candidates = []
        for cid in copies[f["id"]]:
            c = g[cid]
            alias = c["store"]
            row = dict(path=f["path"], copy=cid, store=alias, outcome="unchecked")
            result["copies"].append(row)
            if alias in stores and "version" not in c:
                candidates.append((alias != "package",alias,c["key"],cid,row))
            else:
                row["reason"] = "unsupported-version" if "version" in c else "unmapped"
        if candidates:
            choices.append((f,min(candidates)))
        else:
            result["notChecked"].append(f["path"])
    if output:
        require(not pending and not result["notChecked"], "INCOMPLETE",pending+result["notChecked"])
    for f, (_, alias, key, cid, row) in choices:
        path = f["path"]
        sink = None
        if output:
            final = output / path
            with output_step(result,path,"create"):
                final.parent.mkdir(parents=True,exist_ok=True)
                sink = final.open("xb")
        try:
            with opened(stores[alias],key) as source:
                check_bytes(source,f,StagedWriter(sink,result,path) if sink else None)
        except Invalid as err:
            if result.get("outputFailure"):
                raise
            row["outcome"] = "mismatch" if str(err).startswith("MISMATCH:") else "unreachable"
            raise Invalid(f"{err} (copy {cid})") from err
        except OSError as err:
            if sink and err.errno in (errno.ENOSPC, errno.EDQUOT, errno.EFBIG):
                result["outputFailure"] = dict(path=path, phase="write")
                raise OSError(f"OUTPUT: write {path} ({err})") from err
            row["outcome"] = "missing" if isinstance(err, FileNotFoundError) else "unreachable"
            raise OSError(f"{row['outcome'].upper()}: {cid} ({err})") from err
        else:
            row.update(outcome="verified", checkedAt=now())
            result["verified"].append(dict(path=path,copy=cid,store=alias,checkedAt=row["checkedAt"]))
        finally:
            row.setdefault("checkedAt", now())
            if sink:
                with output_step(result,path,"close"):
                    sink.close()
        if output:
            with output_step(result,path,"readback"), opened(output,path) as saved:
                check_bytes(saved,f)
            result["staged"].append(dict(path=path,checkedAt=now()))
    return result


def recover(g, selection, stores, output, *, audit_edit=False, paired_xml=False, receipt=None):
    """Stage and check a selected closure before publication under a trusted parent."""
    require(not paired_xml or audit_edit, "USAGE", "paired XML requires an audit")
    if audit_edit:
        require(selection and selection.lower().endswith(".otio") and
                any(f["kind"]=="file" and f["role"]=="edit" and f["path"]==selection
                    for f in g.values()), "AUDIT", "select a declared OTIO edit")
    receipt = {} if receipt is None else receipt
    target=Path(output).absolute()
    require(not os.path.lexists(target) and target.parent.is_dir(),"OUTPUT","need a new destination")
    require(all(not target.resolve().is_relative_to(r.resolve()) for r in [stores["package"]/"data",*[v for k,v in stores.items() if k!="package"]]),
            "OUTPUT","destination cannot be inside a media tree")
    with TemporaryDirectory(dir=target.parent) as tmp:
        stage=Path(tmp)/"stage"
        stage.mkdir(mode=0o700)
        result=process(g,selection,stores,stage,receipt)
        require(not result["notChecked"],"INCOMPLETE",result["notChecked"])
        if audit_edit:
            if __package__:
                from .audit import audit
            else:
                from audit import audit
            result["audit"]=audit(stage,selection,paired_xml=paired_xml,declared=result["selected"])
            require(result["audit"]["ok"],"AUDIT","selected handover failed independent check")
        with output_step(result,str(target),"publish"):
            require(not os.path.lexists(target),"OUTPUT","destination appeared")
            stage.rename(target)
    result["output"]=str(target)
    result["scope"]="verified selected bytes and scoped reference audit" if audit_edit else "verified selected bytes"
    return result


def main(receipt):
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("action", choices=["validate","plan","verify","recover"])
    p.add_argument("package",type=Path,metavar="FILE.ml")
    p.add_argument("--select",metavar="LOCAL_PATH")
    p.add_argument("--store",action="append",default=[],metavar="ALIAS=DIRECTORY")
    p.add_argument("--out",type=Path,help="New folder under a trusted existing parent")
    p.add_argument("--parent", type=Path, help="Also check continuity with this parent .ml")
    p.add_argument("--audit", action="store_true", help="Before release, inspect the selected OTIO edit for missing active targets")
    p.add_argument("--paired-xml", action="store_true", help="With --audit, also require same-stem uppercase XML for video")
    args=p.parse_args()
    require(not args.paired_xml or args.audit, "USAGE", "--paired-xml requires --audit")
    require(not args.audit or (args.action=="recover" and args.select and args.select.lower().endswith(".otio")),
            "USAGE","--audit requires recover --select data/...otio")
    require(hasattr(os,"O_NOFOLLOW") and os.open in os.supports_dir_fd,"PLATFORM","POSIX required")
    require((args.action=="recover")==bool(args.out), "USAGE","only recover requires --out")
    require(args.action!="validate" or not args.select,"USAGE","validate always checks the entire package")
    stores={"package":args.package.parent}
    for spec in args.store:
        alias,sep,folder=spec.partition("=")
        require(args.action in ("verify","recover") and sep and folder and alias not in stores and
                re.fullmatch("[a-z][a-z0-9-]{0,62}",alias),"STORE",alias)
        stores[alias]=Path(folder)
    g,version=load_versioned(args.package)
    receipt.update(formatVersion=version)
    if args.parent:
        relink(load(args.parent),g)
    if args.action=="validate":
        result={"structure":"pass","seal":"pass","bytes":"unchecked","editor":"untested"}
    elif args.action=="plan":
        result=inventory(g,args.select)
    elif args.action=="verify":
        result=process(g,args.select,stores,receipt=receipt)
    else:
        result=recover(g,args.select,stores,args.out,audit_edit=args.audit,
                       paired_xml=args.paired_xml,receipt=receipt)
    result["formatVersion"]=version
    print(json.dumps(result,indent=2))
    return 2 if result.get("notChecked") or result.get("unresolved") or result.get("incompleteEdits") else 0


if __name__=="__main__":
    receipt = {}
    try:
        sys.exit(main(receipt))
    except (ValueError, OSError, RecursionError) as e:
        print(json.dumps({**receipt,"error":str(e)}),file=sys.stderr)
        sys.exit(1)
