"""Compare two direct child lists by record identity. Read-only. Requires no VCS."""
import argparse
from collections import defaultdict
import json
from pathlib import Path
import sys

sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'tools'))
import oml


def project(graph):
    return next(r for r in graph.values() if r['kind']=='project')


def normal(record):
    # Repetition order has no meaning. Exclude revision bookkeeping only.
    return {k:sorted(v) if isinstance(v,list) else v for k,v in record.items()
            if record['kind']!='project' or k not in ('revision','parent','published')}


def changes(before,after):
    changed={}
    for key in sorted(before.keys() | after.keys()):
        if key not in before:
            changed[key]=['added']
        elif key not in after:
            changed[key]=['removed']
        else:
            x,y=normal(before[key]),normal(after[key])
            fields=sorted(k for k in x.keys()|y.keys() if x.get(k)!=y.get(k))
            if fields:
                changed[key]=fields
    return changed


def review(base,left,right,selection=None):
    p=project(base)
    for child in (left,right):
        oml.relink(base,child)
        oml.require(project(child)['parent']==[p['revision']],'PARENT','expected one immediate base')
    l,r=project(left)['revision'],project(right)['revision']
    oml.require(l!=r,'REVISION','two distinct branch revisions required')
    dl,dr=changes(base,left),changes(base,right)
    flags=[]
    def flag(reason,ids):
        flags.append(dict(reason=reason,ids=sorted(ids)))
    for key in sorted(dl.keys() & dr.keys()):
        if key not in left and key not in right:
            continue
        if key not in left or key not in right:
            flag('delete-versus-change',[key])
        elif normal(left[key])!=normal(right[key]):
            conflict=sorted(set(dl[key])&set(dr[key]))
            # Even disjoint edits of one record may encode coupled decisions.
            flag('same-record:'+(','.join(conflict) if conflict else 'different-fields'),[key])
    # Two distinct file IDs may be competing replacements, invisible to an ID-only diff.
    def touched(graph,delta):
        a=defaultdict(set)
        for k in delta:
            f=graph.get(k,{})
            if f.get('kind')=='file':
                a[('path',f['path'].lower())].add(k)
                if f['role']=='edit':
                    a[('edit-asset',f['asset'])].add(k)
        return a
    a,b=touched(left,dl),touched(right,dr)
    for scope in sorted(a.keys() & b.keys()):
        if a[scope]!=b[scope]:
            flag('competing-'+scope[0],a[scope]|b[scope])
    # Check disjoint deltas together in memory. A cross-branch cycle can otherwise
    # survive a per-record comparison. This is never saved as a revision.
    if not flags:
        combined=dict(base)
        for child,delta in ((left,dl),(right,dr)):
            for k in delta:
                if k in child:
                    combined[k]=child[k]
                else:
                    combined.pop(k,None)
        candidate=project(combined).copy()
        candidate.update(published=max(project(g)['published'] for g in (base,left,right)),
                         revision=oml.fresh(),parent=[l,r])
        combined[candidate['id']]=candidate
        try:
            oml.validate(combined.values())
        except ValueError as exc:
            flag('combined-graph:'+str(exc).split(':')[0],[])
    def plan(g):
        if selection and not any(f.get('path')==selection for f in g.values()):
            return {'selectionMissing':True}
        v=oml.inventory(g,selection)
        return {k:v[k] for k in ('selected','totalBytes','externalBytes','declaredCoverageComplete',
                                  'unresolved','incompleteEdits')}
    return dict(project=p['id'],base=p['revision'],left=l,right=r,
                leftChanges=dl,rightChanges=dr,reviewFlags=flags,
                plans={label:plan(g) for label,g in [('base',base),('left',left),('right',right)]},
                selection=selection,media='unchecked',writes=False,
                disposition='manual conflict review' if flags else 'no structural conflict detected')


def main():
    cli=argparse.ArgumentParser(description=__doc__)
    cli.add_argument('base')
    cli.add_argument('left')
    cli.add_argument('right')
    cli.add_argument('--select')
    args=cli.parse_args()
    try:
        result=review(oml.load(args.base),oml.load(args.left),oml.load(args.right),args.select)
        print(json.dumps(result,indent=2))
        return 2 if result['reviewFlags'] else 0
    except (OSError,ValueError) as exc:
        print(json.dumps(dict(error=str(exc))),file=sys.stderr)
        return 1


if __name__=='__main__':
    sys.exit(main())
