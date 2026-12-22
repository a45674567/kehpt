"""Self-contained exercise using only synthetic, temporary local repositories."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import recover
from recover import oml

EXAMPLES = HERE.parent / 'examples'
CUT = 'data/cut.otio'
CLIP = 'data/B/C0001.MP4'
XML = 'data/B/C0001.XML'
WAV = 'data/sound/tone.wav'
EXPECTED = sorted([CUT, CLIP, XML, WAV])


def command(cwd, *args, ok=True):
    env = {k: v for k, v in os.environ.items() if not k.startswith(('GIT_', 'GITANNEX_'))}
    env.update(GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM='1', GIT_ALLOW_PROTOCOL='file',
               GIT_TERMINAL_PROMPT='0', LC_ALL='C')
    p = subprocess.run(args, cwd=cwd, capture_output=True, text=True, env=env, timeout=120)
    if ok and p.returncode:
        raise AssertionError(p.stderr + p.stdout)
    return p.stdout.strip() if ok else p


def git(cwd, *args):
    return command(cwd, 'git', *args)


def initialize(repo):
    git(repo, 'config', '--local', 'user.name', 'Annex trial')
    git(repo, 'config', '--local', 'user.email', 'trial@example.invalid')
    git(repo, 'annex', 'init', repo.name)


@unittest.skipUnless(shutil.which('git-annex') and sys.platform.startswith('linux'),
                     'Requires git-annex on Linux')
class Exchange(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        cls.base = Path(temp.name).resolve()
        cls.archive = cls.base / 'archive'
        cls.archive.mkdir()
        git(cls.archive, 'init', '-q')
        initialize(cls.archive)
        shutil.copytree(EXAMPLES / 'complete/data', cls.archive / 'data')
        git(cls.archive, 'annex', 'add', '--backend=SHA256E', '--', 'data')
        shutil.copyfile(EXAMPLES / 'Two-Cards.ml', cls.archive / 'Project.ml')
        (cls.archive / '.gitattributes').write_text('Project.ml -text -filter\n')
        git(cls.archive, 'add', '--', '.gitattributes', 'Project.ml')
        git(cls.archive, 'commit', '-qm', 'Synthetic two-card archive')
        cls.pin = git(cls.archive, 'rev-parse', 'HEAD')

    def setUp(self):
        temp = TemporaryDirectory(dir=self.base)
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name)
        self.repo = self.work / 'receiver'
        git(self.work, 'clone', '-q', '--no-local', str(self.archive), str(self.repo))
        initialize(self.repo)
        self.file = self.repo / 'Project.ml'
        self.out = self.work / 'output'
        self.assertEqual(self.cached(), [])

    def cached(self):
        return sorted(git(self.repo, 'annex', 'find', '--in=here').splitlines())

    def call(self, *options, action='recover', source=None, target=None,
             pin=None, expect=True, selection=CUT):
        args = [sys.executable, '-B', str(HERE / 'recover.py'), action, str(source or self.file),
                '--repo', str(self.repo), '--alias', 'media', '--commit', pin or self.pin,
                '--select', selection, *options]
        if action == 'recover':
            args.extend(['--out', str(target or self.out)])
        result = command(self.work, *args, ok=False)
        self.assertEqual(result.returncode, 0 if expect else 1, result.stdout + result.stderr)
        response = json.loads(result.stdout if expect else result.stderr)
        self.assertEqual(response['published'], expect and action == 'recover')
        if not expect:
            self.assertFalse(self.out.exists())
        return response

    def test_cold_clone(self):
        report = self.call('--hints', action='plan')
        self.assertEqual([r['path'] for r in report['files']], EXPECTED)
        self.assertFalse(any(r['cachedAtPlan'] for r in report['files']))
        self.assertEqual({r['hints']['omlrole'] for r in report['files']}, {'edit', 'sidecar', 'original'})
        self.assertEqual(self.cached(), [])
        self.call(expect=False)
        self.assertEqual(self.cached(), [])
        result = self.call('--from', 'origin', '--audit', '--paired-xml')
        self.assertTrue(result['audit']['ok'])
        self.assertEqual(self.cached(), EXPECTED)
        self.assertEqual([r['destination'] for r in result['files']], ['verified'] * 4)
        self.assertEqual(sorted(p.relative_to(self.out).as_posix() for p in self.out.rglob('*')
                                if p.is_file()), EXPECTED)
        for path in EXPECTED:
            self.assertFalse((self.out/path).is_symlink())
            self.assertEqual((self.out/path).read_bytes(), (EXAMPLES/'complete'/path).read_bytes())
        offline = oml.process(oml.load(self.file), CUT, {'media': self.out/'data'})
        self.assertEqual(len(offline['verified']), 4)
        cached = self.call(target=self.work / 'again')
        self.assertTrue(all(r['cachedAtPlan'] for r in cached['files']))
        self.assertEqual(cached['originalCopy'], 'unconfirmed')
        self.assertEqual(cached['totalBytes'], '114265')

    def child(self, change):
        graph = oml.load(self.file)
        f = {r['path']: r for r in graph.values() if r['kind'] == 'file'}
        project = next(r for r in graph.values() if r['kind'] == 'project')
        project.update(revision=oml.fresh(), parent=[project['revision']], published=oml.now())
        if change == 'missing audio edge':
            f[CUT]['requires'].remove(f[WAV]['id'])
        elif change == 'missing sidecar edge':
            del f[CLIP]['requires']
        elif change == 'version':
            for record in graph.values():
                if record.get('file') == f[WAV]['id'] and record['store'] == 'media':
                    record['version'] = 'other'
        elif change == 'incomplete':
            f[CUT].update(coverage='partial', unresolved=['Unknown media'])
        elif change == 'wrong hash':
            f[WAV]['sha256'] = '0' * 64
        elif change == 'secondary hash':
            f[XML]['sha512'] = '0' * 128
        else:
            self.fail(change)
        path = self.work / 'child.ml'
        path.write_bytes(oml.encode(graph.values()))
        return path

    def test_preflight_failure_never_fetches(self):
        for change in ('version', 'incomplete', 'wrong hash'):
            with self.subTest(change=change):
                report = self.call('--from', 'origin', source=self.child(change), expect=False)
                self.assertEqual(report['preflight'], 'blocked')
                self.assertEqual(self.cached(), [])
        self.call('--from', 'origin', pin='HEAD', expect=False)
        self.call('--from', 'origin', pin='0' * 40, expect=False)
        self.call('--from', 'origin', selection='../cut.otio', expect=False)
        self.call('--from', 'origin', '--audit', selection='data/cut.mlt', expect=False)
        self.call('--from', 'origin', '--paired-xml', expect=False)
        self.call('--from', '../origin', expect=False)
        self.assertEqual(self.cached(), [])

    def test_prior_header_and_rejected_remote_syntax(self):
        body = self.file.read_bytes()[:-70].replace(oml.MAGIC, oml.MAGIC_03, 1)
        old = self.work / 'prior.ml'
        old.write_bytes(body + b'seal\t' + hashlib.sha256(body).hexdigest().encode() + b'\n')
        self.assertEqual(self.call(action='plan', source=old)['preflight'], 'passed')
        git(self.repo, 'remote', 'add', 'relative', '../archive')
        response = self.call('--from', 'relative', expect=False)
        self.assertIn('absolute local', response['error'])
        self.assertEqual(self.cached(), [])

    def test_index_change(self):
        # Change only the disposable receiving index. The commit stays pinned.
        a = git(self.repo, 'rev-parse', 'HEAD:data/A/C0001.MP4')
        git(self.repo, 'update-index', '--cacheinfo', '120000,' + a + ',' + CLIP)
        report = self.call('--from', 'origin', expect=False)
        self.assertIn('Index', report['error'])
        self.assertEqual(self.cached(), [])

    def test_no_overwrite_or_output_in_repository(self):
        occupied = self.work / 'previous'
        occupied.mkdir()
        self.call('--from', 'origin', target=occupied, expect=False)
        self.call('--from', 'origin', target=self.repo/'result', expect=False)
        self.call('--from', 'origin', target=self.archive/'result', expect=False)
        self.assertEqual(list(occupied.iterdir()), [])
        self.assertEqual(self.cached(), [])

    def test_omission_fails_audit(self):
        report = self.call('--from', 'origin', '--audit',
                           source=self.child('missing audio edge'), expect=False)
        self.assertIn(WAV, report['audit']['missing'])
        self.assertIn(WAV, report['audit']['undeclared'])
        self.assertNotIn(WAV, self.cached())

    def test_paired_xml_policy_is_opt_in(self):
        source = self.child('missing sidecar edge')
        report = self.call('--from', 'origin', '--audit', '--paired-xml', source=source, expect=False)
        self.assertIn(XML, report['audit']['missing'])
        self.assertTrue(self.call('--audit', source=source)['audit']['ok'])
        self.assertNotIn(XML, self.cached())

    def test_secondary_digest_mismatch_preserves_results(self):
        report = self.call('--from', 'origin', source=self.child('secondary hash'), expect=False)
        status = {row['path']:row['source'] for row in report['files']}
        self.assertEqual(status[CLIP], 'verified')
        self.assertEqual(status[XML], 'mismatch')
        self.assertEqual(status[WAV], 'unchecked')

    def test_explicit_unavailable_remote_blocks(self):
        # Another initialized cold clone has all pointers but no media bytes.
        empty = self.work / 'empty'
        git(self.work, 'clone', '-q', '--no-local', str(self.archive), str(empty))
        initialize(empty)
        git(self.repo, 'remote', 'add', 'cold', str(empty))
        report = self.call('--from', 'cold', expect=False)
        self.assertEqual(report['files'][0]['transfer'], 'failed')
        self.assertEqual(self.cached(), [])



    def test_direct_mixed_cache_and_offline(self):
        self.call('--direct', expect=False)
        self.call('--from','origin','--direct',action='plan',expect=False)
        self.call('--from','origin','--jobs','0',expect=False)
        self.assertEqual(self.cached(), [])
        git(self.repo,'annex','get','--from=origin','--',WAV)
        report=self.call('--from','origin','--direct','--audit','--paired-xml')
        self.assertEqual(self.cached(), [WAV])
        self.assertEqual(report['requestedKeys'],3)
        self.assertTrue(report['audit']['ok'])
        for row in report['files']:
            path=row['path']
            self.assertEqual(row['transfer'],'not requested' if path==WAV else 'direct read')
            self.assertEqual((self.out/path).read_bytes(), (EXAMPLES/'complete'/path).read_bytes())

    def test_direct_failed_digest_and_missing_audio(self):
        report=self.call('--from','origin','--direct',source=self.child('secondary hash'),expect=False)
        self.assertEqual(report['files'][1]['source'],'mismatch')
        report=self.call('--from','origin','--direct','--audit',
                         source=self.child('missing audio edge'),expect=False)
        self.assertIn(WAV,report['audit']['missing'])
        self.assertEqual(self.cached(),[])

    def test_unlocked_pointer_compatibility(self):
        git(self.repo,'annex','unlock','--',WAV)
        git(self.repo,'commit','-qm','Unlock a single file')
        pin=git(self.repo,'rev-parse','HEAD')
        report=self.call('--from','origin','--audit','--paired-xml',pin=pin)
        self.assertEqual(report['pointerMode'],'annex lookup')
        self.assertEqual(self.cached(),EXPECTED)

    def test_batch_once_then_warm(self):
        from unittest.mock import patch
        args = recover.parser().parse_args(['recover',str(self.file),'--repo',str(self.repo),
            '--select',CUT,'--alias','media','--commit',self.pin,'--from','origin',
            '--audit','--paired-xml','--out',str(self.out)])
        for index in range(2):
            report={}
            with patch.object(recover,'git',wraps=recover.git) as run:
                recover.execute(args,report)
                calls=[c for c in run.call_args_list if c.args[1]=='annex']
            self.assertTrue(report['published'] and report['audit']['ok'])
            self.assertEqual(len(calls),1-index)
            if calls:
                self.assertEqual(calls[0].args[2:4], ('get','--batch-keys'))
                self.assertEqual(len(set(calls[0].kwargs['lines'])),4)
            args.out=self.work/'again'

    def test_malformed_locked_pointer_before_fetch(self):
        blob=command(self.repo,'git','hash-object','-w','--','.gitattributes')
        git(self.repo,'update-index','--cacheinfo','120000,'+blob+','+CLIP)
        git(self.repo,'commit','-qm','Bad pointer')
        result=self.call('--from','origin',pin=git(self.repo,'rev-parse','HEAD'),expect=False)
        self.assertEqual(result['preflight'],'blocked')
        self.assertEqual(self.cached(),[])


if __name__ == '__main__':
    unittest.main()
