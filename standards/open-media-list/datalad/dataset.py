"""Create a new local DataLad dataset from one external .ml list and verified media."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'annex'))
from recover import git, need, no_replace, oml, pointers, trusted_root


def save(args):
    dest = args.out.absolute()
    need(dest.parent.is_dir() and not os.path.lexists(dest), 'New destination required')
    need(not dest.resolve().is_relative_to(args.data.resolve()), 'Destination inside media source')
    need(oml.ALIAS.fullmatch(args.alias) and args.alias != 'package', 'External alias required')
    graph = oml.load(args.manifest)
    files, gaps = oml.select(graph)
    need(files and len(files) <= 5000 and not gaps, 'Need a complete list with 1 to 5000 files')
    copies = oml.by_file(graph)
    for f in files:
        options = [graph[c] for c in copies[f['id']]]
        need(all(c['store'] != 'package' for c in options), 'Use a fully external list')
        match = [c for c in options if c['store'] == args.alias]
        need(len(match) == 1 and 'version' not in match[0] and
             'data/' + match[0]['key'] == f['path'], 'Expected direct unversioned data mapping')
    publish = no_replace()
    env = {k:v for k,v in os.environ.items() if not k.startswith(('GIT_', 'GITANNEX_', 'DATALAD_'))}
    env.update(GIT_ALLOW_PROTOCOL='file', GIT_TERMINAL_PROMPT='0',
               DATALAD_CHECK_FOR_UPDATES='false', DATALAD_LOG_LEVEL='warning')

    def dl(where, *task):
        subprocess.run(['datalad', *task], cwd=where, env=env, check=True, stdout=sys.stderr,
                       stdin=subprocess.DEVNULL)

    with TemporaryDirectory(dir=dest.parent) as tmp:
        repo = Path(tmp) / 'archive'
        # Bound DataLad's parent-dataset discovery to this disposable directory.
        git(tmp, 'init', '-q')
        dl(tmp, 'create', str(repo))
        trusted_root(repo)
        with (repo / '.gitattributes').open('a', encoding='ascii') as stream:
            stream.write('\n* annex.backend=SHA256E\n/Project.ml annex.largefiles=nothing -text -filter\n')
        with oml.opened(args.manifest.parent, args.manifest.name) as src:
            raw = src.read(oml.LIMIT+1)
        need(oml.validate(oml.parse(raw)) == graph, 'List changed during import')
        with (repo/'Project.ml').open('xb') as stream:
            stream.write(raw)
        oml.process(graph, None, {args.alias:args.data}, output=repo)
        dl(repo, 'save', '-m', 'Save verified media and standalone list')
        pin = git(repo,'rev-parse','--verify','HEAD')
        need(git(repo, 'show', 'HEAD:Project.ml') + '\n' == raw.decode('utf8'), 'List changed in Git')
        rows = [{} for _ in files]
        objects = pointers(repo,pin,files,rows)
        need(objects, 'Creator requires a locked local annex')
        for row, f in zip(rows,files):
            with oml.opened(repo,objects[row['annexKey']]) as src:
                oml.check_bytes(src, f)
        publish(repo, dest)
    return dict(dataset=str(dest), commit=pin, manifest='Project.ml', alias=args.alias,
                verified=len(files), bytes=sum(int(f['size']) for f in files))


if __name__ == '__main__':
    cli = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    cli.add_argument('manifest', type=Path)
    cli.add_argument('--data', type=Path, required=True, help='Trusted regular-file media directory')
    cli.add_argument('--alias', required=True)
    cli.add_argument('--out', type=Path, required=True, help='Fresh destination in a trusted parent')
    try:
        print(json.dumps(save(cli.parse_args()), indent=2))
    except (ValueError, OSError, subprocess.SubprocessError) as e:
        sys.exit(str(e))
