"""Rebuild the committed corpus. Does not import either implementation."""
from hashlib import sha256, sha512
from pathlib import Path
import json

HERE = Path(__file__).resolve().parent
HEADER = 'Open Media List 0.5\n'
CUT = 'data/cut.txt'
ROOT = 'urn:uuid:00000000-0000-4000-8000-'
def uid(n):
    return ROOT + f'{n:012d}'


def record(kind, n, **fields):
    lines = [kind + '\t' + uid(n)]
    for k, v in fields.items():
        lines.extend(k + '\t' + str(item) for item in (v if isinstance(v, list) else [v]))
    return '\n'.join(lines) + '\nend\n'


def seal(body):
    return body + b'seal\t' + sha256(body).hexdigest().encode() + b'\n'


def generate():
    entries = []
    project = record('project', 1, name='Two cards', description='Small exchange examples',
                     license='Synthetic conformance fixtures', published='2024-02-29T13:04:05Z',
                     revision=uid(2), parent=uid(3), recovery='Authorise the shelf separately.',
                     **{'x-org.example.note': '  cafe\u0301 東京  '})
    parts = [project] + [record('asset', n, name=title)
                         for n,title in [(4,'A'),(5,'B'),(6,'Cut')]]
    # Non-media test doubles. A and B have the same basename and size.
    roles = [
        (10,4,'A/C001.bin', b'AA', 'original', {}),
        (11,5,'B/C001.bin', b'BB', 'original', {'requires':uid(12)}),
        (12,5,'B/C001.xml', b'<x/>', 'sidecar', {}),
        (13,5,'proxy.bin', b'P', 'proxy', {'derivedFrom':uid(11)}),
        (14,6,'cut.txt', b'CUT', 'edit', dict(coverage='complete', discovery='manual',
                                             requires=[uid(11),uid(12)], alternative=uid(10)))]
    for n, asset, path, raw, role, links in roles:
        target = HERE / 'shelf' / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(raw)
        parts.append(record('file',n,asset=uid(asset),name=path.split('/')[-1],
                            path='data/'+path,mime='application/octet-stream',size=len(raw),
                            sha256=sha256(raw).hexdigest(),sha512=sha512(raw).hexdigest(),
                            role=role,**links))
        parts.append(record('copy', n+10, file=uid(n), store='shelf', key=path))
    parts.append(record('event',30,copy=uid(21),at='2024-02-28T13:04:05Z',
                        outcome='verified',agent='Prior inventory'))
    body = HEADER + ''.join(parts)

    def put(name, raw, reason, plan=None, select=None):
        folder = 'valid' if plan else 'invalid'
        file = f'{folder}/{name}.ml'
        (HERE / folder).mkdir(exist_ok=True)
        (HERE / file).write_bytes(raw)
        entry = dict(id=name, file=file, valid=bool(plan), select=select, reason=reason)
        if plan:
            entry['plan'] = plan
        entries.append(entry)

    def good(name, text, reason, select=CUT, ids=(11,12,14), total=9, external=None,
             coverage=None, gaps=()):
        plan = dict(projectId=uid(1), revision=uid(2), totalBytes=str(total),
                    externalBytes=str(total if external is None else external),
                    selected=[uid(i) for i in ids], declaredCoverageComplete=not (coverage or gaps),
                    unresolved=list(gaps), incompleteEdits=[dict(path=CUT,coverage=coverage)] if coverage else [])
        put(name, seal(text.encode()), reason, plan, select)

    good('cut',body,'B, its sidecar once, and the edit. Exclude A and proxy.')
    good('legacy',body.replace('0.5\n','0.3\n',1),'The 0.3 header remains readable.')
    good('previous',body.replace('0.5\n','0.4\n',1),'The 0.4 header remains readable.')
    good('reordered',HEADER+''.join(reversed(parts)),'Forward references and significant Unicode.')
    good('whole',body,'All files when no selection is supplied.',None,range(10,15),12)
    good('preview',body.replace('role\tproxy','role\tpreview'),'Lineage does not imply retrieval.',
         'data/proxy.bin',[13],1)
    good('inactive-used',body.replace('role\toriginal\nrequires','role\toriginal\nrequires\t'+uid(10)+'\nrequires'),
         'An alternative independently required by B becomes active.',ids=[10,11,12,14],total=11)
    good('unknown',body.replace('coverage\tcomplete','coverage\tunknown'),
         'Valid uncertain edit with no named gap.',coverage='unknown')
    good('partial',body.replace('coverage\tcomplete','coverage\tpartial\nunresolved\tSound'),
         'Valid partial edit.',coverage='partial',gaps=['Sound'])
    good('nested-gap',body.replace('role\tsidecar','role\tsidecar\nunresolved\tNotes'),
         'A missing dependency on a sidecar propagates.',gaps=['Notes'])
    good('shared-label',body.replace('role\toriginal\nrequires','role\toriginal\nunresolved\tNotes\nrequires')
         .replace('role\tsidecar','role\tsidecar\nunresolved\tNotes'),
         'Each record keeps its label. The summary deduplicates exact values.',gaps=['Notes'])
    good('versioned',body.replace('key\tB/C001.bin','key\tB/C001.bin\nversion\tv1'),
         'Valid list. Local mappings cannot supply immutable versions.')
    good('embedded',body.replace('store\tshelf\nkey\tcut.txt','store\tpackage\nkey\tdata/cut.txt'),
         'Count embedded bytes from declared copies even before checking availability.',external=6)
    good('huge',body.replace('size\t3\n','size\t18446744073709551615\n'),
         'The sum can exceed uint64.',total=18446744073709551621)
    good('mixed',body.replace('discovery\tmanual','discovery\tmixed\nmethod\tReviewed scan'),
         'Mixed discovery names its method.')
    good('both-events',body+record('event',31,copy=uid(21),at='2024-02-28T13:04:05Z',
         outcome='missing',agent='Another inventory'),'Contradictory historical evidence is retained.')
    raw = seal(body.encode())
    put('old-json',b'{"@graph":[]}\n','Legacy JSON is not a native list.')
    put('bad-seal',raw.replace(b'Two cards',b'Two stars'),'Content changed after sealing.')
    put('tail',raw+b'!','Trailing bytes after the seal.')
    put('truncated',raw[:-1],'Missing final LF.')
    put('invalid-utf8',seal(body.encode().replace(b'Two cards',b'\xff')),'Malformed Unicode.')
    put('bom',seal(b'\xef\xbb\xbf'+body.encode()),'Leading byte order mark.')
    put('crlf',seal(body.replace('\n','\r\n').encode()),'CRLF line separators.')
    def bad(name, old, new, explanation):
        if old not in body:
            raise ValueError(name)
        put(name,seal(body.replace(old,new,1).encode()),explanation)
    for name, old, new in [
        ('unsupported-version',HEADER,'Open Media List 9.9\n'),
        ('blank-line',HEADER,HEADER+'\n'), ('unknown-kind','project\t','Project\t'),
        ('unclosed-record','end\nasset','asset'), ('extra-tab','Two cards','Two\tcards'),
        ('blank-value','Two cards',' \ufeff\u2003'),('control','Two cards','Bad\x7f'),
        ('duplicate-field','Two cards','Two cards\nname\tAgain'),
        ('duplicate-list','requires\t'+uid(11),'requires\t'+uid(11)+'\nrequires\t'+uid(11)),
        ('unknown-field','Two cards','Two cards\nextra\ta'),
        ('short-extension','x-org.example.note','x-org.note'),
        ('duplicate-id','asset\t'+uid(4),'asset\t'+uid(1)),
        ('revision-collision',uid(2),uid(1)), ('parent-collision',uid(3),uid(2)),
        ('uuid-variant',uid(1),uid(1).replace('8000','7000')),
        ('uuid-version',uid(1),uid(1).replace('4000','0000')),
        ('missing-project',project,''), ('empty-asset',project,project+record('asset',91,name='Unused')),
        ('missing-license','license\tSynthetic conformance fixtures\n',''),
        ('wrong-owner','asset\t'+uid(4)+'\nname\tC001','asset\t'+uid(1)+'\nname\tC001'),
        ('missing-copy',parts[5],''), ('bad-mime','application/octet-stream','Application/Data'),
        ('leading-zero','size\t2','size\t02'),('overflow','size\t2','size\t18446744073709551616'),
        ('digest-case','sha256\t'+sha256(b'AA').hexdigest(),'sha256\t'+'A'*64),
        ('short-digest','sha512\t'+sha512(b'AA').hexdigest(),'sha512\t0'),
        ('folded-prefix','path\tdata/proxy.bin','path\tdata/b'),
        ('bad-role','role\toriginal','role\tunknown'),
        ('self-link','requires\t'+uid(12),'requires\t'+uid(11)),
        ('dangling','requires\t'+uid(12),'requires\t'+uid(31)),
        ('mixed-cycle','requires\t'+uid(12),'requires\t'+uid(13)),
        ('alternative-required','alternative\t'+uid(10),'alternative\t'+uid(11)),
        ('role-lineage','role\tproxy','role\toriginal'),
        ('missing-lineage','derivedFrom\t'+uid(11)+'\n',''),
        ('foreign-proxy','derivedFrom\t'+uid(11),'derivedFrom\t'+uid(10)),
        ('nonedit-coverage','role\tsidecar','role\tsidecar\ncoverage\tunknown'),
        ('false-complete','coverage\tcomplete','coverage\tcomplete\nunresolved\tGap'),
        ('unlabelled-partial','coverage\tcomplete','coverage\tpartial'),
        ('scan-without-method','discovery\tmanual','discovery\tscan'),
        ('manual-with-method','discovery\tmanual','discovery\tmanual\nmethod\tGuess'),
        ('bad-alias','store\tshelf','store\tShelf'),('bad-domain','store\tshelf','store\tshelf\ndomain\t@'),
        ('bad-version','store\tshelf','store\tshelf\nversion\tbad/v1'),
        ('binding','store\tshelf','store\tpackage'),
        ('package-version','store\tshelf\nkey\tA/C001.bin','store\tpackage\nkey\tdata/A/C001.bin\nversion\tv1'),
        ('conflicting-hashes','key\tA/C001.bin','key\tB/C001.bin'),
        ('bad-date','2024-02-29','2023-02-29'), ('year-zero','2024-02-28','0000-02-28'),
        ('late-event','2024-02-28','2024-03-01'),('bad-outcome','outcome\tverified','outcome\tok'),
        ('wrong-event-target','copy\t'+uid(21)+'\nat','copy\t'+uid(11)+'\nat'),
        ('traversal-key','key\tB/C001.bin','key\t../C001.bin')]:
        bad(name,old,new,name.replace('-',' ').capitalize()+'.')
    for name,path in [('traversal','data/../A'),('absolute','/data/a'),('prefix','data/B/C001.bin/file'),
                      ('case-collision','data/b/c001.BIN'),('reserved','data/CoM1.mov'),
                      ('dot','data/A.'), ('empty-segment','data//A'),('long-segment','data/'+'a'*201),
                      ('long-path','data/'+('a'*199+'/')*5+'b'*20),('encoding','data/%2E')]:
        bad(name,'data/A/C001.bin',path,'Invalid destination. '+name.replace('-',' ')+'.')
    (HERE/'cases.json').write_text(json.dumps(dict(suite='oml-0.5',cases=entries),indent=2)+'\n')
    print(len(entries),'cases')


if __name__ == '__main__':
    generate()
