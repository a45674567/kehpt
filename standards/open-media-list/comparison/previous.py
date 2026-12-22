"""Recover one declared Open Media List selection from a trusted local git-annex."""
import argparse
import ctypes
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
import oml


class Blocked(ValueError):
    pass


def need(condition, reason):
    if not condition:
        raise Blocked(reason)


def git(repo, *args, absent=False):
    # Use the caller's explicit repository. Never inherit a redirected Git directory
    # or index. Trusted, local repository configuration remains in effect.
    env = {k: v for k, v in os.environ.items() if not k.startswith(('GIT_', 'GITANNEX_'))}
    env.update(GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM='1',
               GIT_NO_REPLACE_OBJECTS='1', GIT_TERMINAL_PROMPT='0',
               GIT_ALLOW_PROTOCOL='file', GIT_NO_LAZY_FETCH='1', LC_ALL='C')
    cmd = ['git', '-c', 'core.hooksPath=/dev/null', '-c', 'core.fsmonitor=false', *args]
    proc = subprocess.run(cmd, cwd=repo, env=env, stdin=subprocess.DEVNULL,
                          capture_output=True, timeout=120)
    if absent and proc.returncode == 1 and not proc.stdout:
        return None
    need(proc.returncode == 0, 'Git operation failed: ' + ' '.join(args[:2]))
    return proc.stdout.decode('utf-8').removesuffix('\n')


def trusted_root(path):
    need(stat.S_ISDIR(path.lstat().st_mode) and
         stat.S_ISDIR((path / '.git').lstat().st_mode) and
         stat.S_ISDIR((path / '.git/annex').lstat().st_mode),
         'Expected a regular, initialized, non-bare annex worktree')
    need(Path(git(path, 'rev-parse', '--show-toplevel')).resolve() == path.resolve(),
         'Expected repository root')


def source_root(repo, remote):
    need(re.fullmatch('[A-Za-z0-9][A-Za-z0-9_-]{0,62}', remote), 'Unsupported remote name')
    raw = git(repo, 'config', '--get-all', f'remote.{remote}.url')
    effective = git(repo, 'remote', 'get-url', '--all', remote)
    need(raw == effective and raw.startswith('/') and '\n' not in raw and '\r' not in raw,
         'Only one explicit absolute local Git remote path is supported')
    need(git(repo, 'config', '--get-all', f'remote.{remote}.annexurl', absent=True) is None,
         'Custom annex URLs are unsupported')
    root = Path(raw)
    trusted_root(root)
    return root


def pointer(repo, commit, path, f):
    key = git(repo, 'annex', 'lookupkey', '--ref', commit + ':' + path, absent=True)
    need(key, 'No annex key at pinned path')
    need(key == git(repo, 'annex', 'lookupkey', '--', path, absent=True), 'Index disagrees with pin')
    need(re.fullmatch(r'SHA256E-s[0-9]+--[0-9a-f]{64}(?:\.[A-Za-z0-9_.-]+)?', key),
         'Unsupported annex key')
    need(key.split('.', 1)[0] == 'SHA256E-s' + f['size'] + '--' + f['sha256'],
         'Pinned key differs from declared bytes')
    return key


def location(repo, key):
    raw = git(repo, 'annex', 'contentlocation', key, absent=True)
    if raw is None:
        return None
    parts = raw.split('/')
    need(len(parts) == 7 and parts[:3] == ['.git', 'annex', 'objects'] and
         all(re.fullmatch('[A-Za-z0-9]+', x) for x in parts[3:5]) and
         parts[-2:] == [key, key], 'Unsupported annex object location')
    return raw


def no_replace():
    # Linux RENAME_NOREPLACE also protects a destination that appears during staging.
    libc = ctypes.CDLL(None, use_errno=True)
    need(sys.platform.startswith('linux') and hasattr(libc, 'renameat2'),
         'This adapter needs Linux renameat2')
    call = libc.renameat2
    call.argtypes = [ctypes.c_int, ctypes.c_char_p, ctypes.c_int, ctypes.c_char_p, ctypes.c_uint]
    call.restype = ctypes.c_int

    def publish(source, target):
        if call(-100, os.fsencode(source), -100, os.fsencode(target), 1):
            error = ctypes.get_errno()
            raise OSError(error, os.strerror(error))
    return publish


def preflight(args, receipt):
    need(re.fullmatch('(?:[0-9a-f]{40}|[0-9a-f]{64})', args.commit), 'Full commit ID required')
    need(oml.ALIAS.fullmatch(args.alias) and args.alias != 'package', 'Expected external alias')
    need(args.audit or not args.paired_xml, '--paired-xml requires --audit')
    need(args.action == 'recover' or not args.audit, '--audit requires recover')
    need(args.action == 'plan' or not args.hints, '--hints requires plan')
    need((args.action == 'recover') == (args.out is not None), 'Only recover requires --out')
    graph = oml.load(args.manifest)
    selection, pending = oml.select(graph, args.select)
    need(len(selection) <= 5000, 'Selection exceeds adapter limit')
    project = next(r for r in graph.values() if r['kind'] == 'project')
    root = next(f for f in selection if f['path'] == args.select)
    receipt.update(project=project['id'], revision=project['revision'], commit=args.commit,
                   alias=args.alias, selection=args.select, unresolvedCount=len(pending),
                   sourceScope='local git-annex object', originalCopy='unconfirmed',
                   totalBytes=str(sum(int(f['size']) for f in selection)),
                   files=[dict(path=f['path'], file=f['id'], pointer='unchecked', transfer='not requested',
                               source='unchecked', destination='unchecked') for f in selection])
    need(not pending, 'Incomplete declared coverage')
    if args.audit:
        need(root['role'] == 'edit' and args.select.lower().endswith('.otio'),
             'Audit needs an OTIO edit')
    copies = oml.by_file(graph)
    for row, f in zip(receipt['files'], selection):
        aliases = [graph[c] for c in copies[f['id']] if graph[c]['store'] == args.alias]
        need(len(aliases) == 1, 'Expected exactly one matching copy per file')
        copy = aliases[0]
        row['copy'] = copy['id']
        need('version' not in copy, 'Versioned locators are unsupported')
        need('data/' + copy['key'] == f['path'], 'Alias must map directly to repository data/')
    trusted_root(args.repo)
    need(git(args.repo, 'rev-parse', '--verify', 'HEAD') == args.commit, 'HEAD differs from pin')
    roots = [args.repo, args.manifest.parent / 'data']
    if args.remote:
        roots.append(source_root(args.repo, args.remote))
        receipt['authorizedRemote'] = args.remote
    if args.out:
        need(args.out.parent.is_dir() and not os.path.lexists(args.out), 'New output required')
        need(all(not args.out.resolve().is_relative_to(r.resolve()) for r in roots),
             'Output must be outside the source trees')
    for row, f in zip(receipt['files'], selection):
        row['pointer'] = 'blocked'
        key = pointer(args.repo, args.commit, row['path'], f)
        row.update(pointer='matched', annexKey=key, cachedAtPlan=location(args.repo, key) is not None)
        if args.hints:
            row['hints'] = {'omlrole': f['role']}
            if root['role'] == 'edit':
                row['hints']['omlcut'] = root['id']
    receipt['preflight'] = 'passed'
    return selection


def stage_file(args, stage, row, f):
    key = row['annexKey']
    obj = location(args.repo, key)
    if not obj:
        row['source'] = 'absent locally'
        need(args.remote, 'Content unavailable locally and no authorized --from')
        row['transfer'] = 'failed'
        row['source'] = 'retrieval unconfirmed'
        git(args.repo, 'annex', 'get', '--from=' + args.remote, '--key=' + key)
        # A named remote may skip an unavailable object and return success.
        obj = location(args.repo, key)
        need(obj, 'Content unavailable after retrieval')
        row['transfer'] = 'cached'
    dest = stage / row['path']
    dest.parent.mkdir(parents=True, exist_ok=True)
    row['destination'] = 'not verified'
    with dest.open('xb') as out:
        row['source'] = 'unchecked'
        try:
            with oml.opened(args.repo, obj) as src:
                oml.check_bytes(src, f, out)
        except OSError as exc:
            # A failed destination write cannot prove a source mismatch.
            row['source'] = 'unreadable' if exc.filename else 'unchecked'
            raise
        except oml.Invalid as exc:
            row['source'] = 'mismatch' if str(exc).startswith('MISMATCH:') else 'unreadable'
            raise
        else:
            row['source'] = 'verified'
        finally:
            row['sourceCheckedAt'] = oml.now()
    row['destination'] = 'failed'
    with oml.opened(stage, row['path']) as saved:
        oml.check_bytes(saved, f)
    row.update(destination='verified', destinationCheckedAt=oml.now())


def execute(args, receipt):
    receipt.update(preflight='blocked', published=False, audit='not run', editor='untested')
    selection = preflight(args, receipt)
    if args.action == 'plan':
        return
    publish = no_replace()
    if args.audit:
        from audit import audit
    with TemporaryDirectory(dir=args.out.parent) as temp:
        stage = Path(temp) / 'result'
        stage.mkdir(mode=0o700)
        for row, f in zip(receipt['files'], selection):
            stage_file(args, stage, row, f)
        if args.audit:
            receipt['audit'] = audit(stage, args.select, paired_xml=args.paired_xml,
                                     declared=[f['path'] for f in selection])
            need(receipt['audit']['ok'], 'Independent edit check failed')
        need(git(args.repo, 'rev-parse', '--verify', 'HEAD') == args.commit, 'HEAD moved')
        publish(stage, args.out)
        receipt['published'] = True


def main():
    cli = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    cli.add_argument('action', choices=('plan', 'recover'))
    cli.add_argument('manifest', type=Path)
    cli.add_argument('--repo', required=True, type=Path, help='Trusted receiving annex worktree root')
    cli.add_argument('--alias', required=True, help='External alias mapped to repository data/')
    cli.add_argument('--commit', required=True, help='Trusted full HEAD object ID')
    cli.add_argument('--select', required=True, help='Exact data/ path to a declared file')
    cli.add_argument('--from', dest='remote', help='Authorize get from this named local Git remote')
    cli.add_argument('--out', type=Path, help='New output directory for recover')
    cli.add_argument('--audit', action='store_true', help='Require independent staged edit check')
    cli.add_argument('--paired-xml', action='store_true', help='Also check the XML companion policy')
    cli.add_argument('--hints', action='store_true', help='Plan only. Emit optional metadata suggestions')
    args = cli.parse_args()
    result = {}
    try:
        execute(args, result)
        print(json.dumps(result, indent=2))
        return 0
    except (ValueError, OSError, subprocess.TimeoutExpired, ImportError) as exc:
        print(json.dumps({**result, 'error': str(exc)}, indent=2), file=sys.stderr)
        return 1


if __name__ == '__main__':
    sys.exit(main())
