"""Optional sparse-file stress check for the local reader. Not a storage benchmark."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'tools'))
import oml


def check(ok, message):
    if not ok:
        raise ValueError(message)


def exercise(tmp, n):
    source = tmp/'stream.bin'
    head, tail = b'OML start', b'OML end'
    with source.open('xb') as f:
        f.write(head)
        f.seek(n-len(tail))
        f.write(tail)
    check(source.stat().st_size == n, 'unexpected file length')
    allocated = 512 * source.stat().st_blocks
    check(allocated < n//100, 'not a sparse file')
    # Independent expected bytes. Do not obtain the expected digest from the file.
    digest = hashlib.sha256(head)
    zeroes = bytes(4*1024*1024)
    q,r = divmod(n-len(head)-len(tail),len(zeroes))
    for _ in range(q):
        digest.update(zeroes)
    digest.update(zeroes[:r])
    digest.update(tail)
    ids = [oml.fresh() for _ in range(5)]
    rows = [
        dict(kind='project',id=ids[0],revision=ids[1],name='Sparse stream',published=oml.now(),
             recovery='Local scratch only',description='Synthetic boundary test',license='Fixture'),
        dict(kind='asset',id=ids[2],name='Stream'),
        dict(kind='file',id=ids[3],asset=ids[2],role='document',path='data/stream.bin',
             name='stream.bin',mime='application/octet-stream',size=str(n),sha256=digest.hexdigest()),
        dict(kind='copy',id=ids[4],file=ids[3],store='scratch',key='stream.bin')]
    doc = tmp/'stream.ml'
    doc.write_bytes(oml.encode(rows))
    graph = oml.load(doc)
    check(oml.inventory(graph)['totalBytes']==str(n), 'wrong total')
    verified = oml.process(graph,None,{'scratch':tmp})
    check(len(verified['verified'])==1, 'first pass failed')
    with source.open('r+b') as f:
        f.seek(n-1)
        f.write(b'X')
    try:
        oml.process(graph,None,{'scratch':tmp})
    except oml.Invalid as error:
        check(str(error).startswith('MISMATCH:'),str(error))
    else:
        raise ValueError('undetected final byte change')
    return dict(sparse=True,logicalBytes=str(n),allocatedBytesBeforeChange=allocated,
                expectedSHA256=digest.hexdigest(),verified=True,lastByteMismatchDetected=True,
                scope='two logical reads only, no copy, network, media decode or physical throughput trial')


if __name__=='__main__':
    cli=argparse.ArgumentParser(description=__doc__)
    cli.add_argument('--50gb',dest='full',action='store_true',help='Use a sparse 50,000,000,000-byte stream (decimal GB)')
    args=cli.parse_args()
    with TemporaryDirectory() as folder:
        print(json.dumps(exercise(Path(folder),50_000_000_000 if args.full else 8_000_000),indent=2))
