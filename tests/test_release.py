"""Offline tests for .github/scripts/release.py and registry.py."""
import contextlib
import hashlib
import io
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / 'scripts'))
import registry
import release

TAG, SHA, OTHER = 'v1.2.3', 'a' * 40, 'b' * 40
MARKER = f'<!-- rust-release:{SHA} -->'

def signed(contents):
    files = {n: hashlib.sha256(d).hexdigest() for n, d in contents.items()}
    data = ''.join(f'{files[n]}  {n}\n' for n in sorted(files)).encode()
    digest = hashlib.sha256(data).hexdigest()
    return files, digest, dict(files, SHA256SUMS=digest)

def write_dist(root, contents):
    for name, data in contents.items():
        (root / name).write_bytes(data)
    return signed(contents)

def release_json(assets, *, draft=False, id=7, body=MARKER):
    items = [{'id': 100 + i, 'name': n, 'digest': 'sha256:' + d} for i, (n, d) in enumerate(sorted(assets.items()))]
    return {'id': id, 'tag_name': TAG, 'body': body, 'draft': draft, 'assets': items}

ENV = mock.patch.dict(os.environ, {'GITHUB_REPOSITORY': 'owner/repo'}, clear=True)

def setUpModule(): ENV.start()

def tearDownModule(): ENV.stop()

class ReleaseTests(unittest.TestCase):
    def setUp(self):
        self.dist = Path(self.enterContext(tempfile.TemporaryDirectory()))

    def test_gate_requires_matching_sha_and_green_ci(self):
        green = {'workflow_runs': [{'conclusion': 'success', 'head_sha': SHA}]}
        red = {'workflow_runs': [{'conclusion': 'failure', 'head_sha': SHA}]}
        cases = [({'sha': SHA}, green, None), ({'sha': OTHER}, green, 'Tag no longer'),
                 ({'sha': SHA}, red, 'No green push CI')]
        for commit, runs, error in cases:
            api = lambda path, *a, **k: commit if path.startswith('commits/') else runs
            ctx = self.assertRaisesRegex(ValueError, error) if error else contextlib.nullcontext()
            with self.subTest(error=error), mock.patch.object(release, 'api', side_effect=api), ctx:
                release.gate(TAG, SHA, 'main')

    def test_verify_assets_matches_and_rejects_bad_checksums(self):
        names = {'linux.tar.gz', 'windows.zip'}
        _, digest, good = signed({'linux.tar.gz': b'l', 'windows.zip': b'w'})
        self.assertEqual(release.verify_assets(release_json(good), names), digest)
        bad_asset = {n: ('0' * 64 if n == 'linux.tar.gz' else good[n]) for n in good}
        cases = [(dict(good, SHA256SUMS='0' * 64), 'checksums do not match'),
                 (bad_asset, 'checksums do not match'), ({n: good[n] for n in names}, 'Unexpected or missing')]
        for assets, error in cases:
            with self.subTest(assets=assets), self.assertRaisesRegex(ValueError, error):
                release.verify_assets(release_json(assets), names)

    def test_public_releases_are_read_only(self):
        files, digest, assets = signed({'app.tar.gz': b'data'})
        public = release_json(assets)
        def api(path, method='GET', payload=None, pages=False):
            self.assertEqual(method, 'GET')
            return [[public]] if path.startswith('releases?') else {'sha': SHA}
        out = io.StringIO()
        with mock.patch.object(release, 'api', side_effect=api), \
             mock.patch.object(release.subprocess, 'run') as run, contextlib.redirect_stdout(out):
            self.assertEqual(release.prepare(TAG, SHA, MARKER, {'version': '1.2.3'}, set(files), self.dist), digest)
            release.finalize(TAG, SHA, MARKER, set(files), digest)
        run.assert_not_called()
        self.assertIn('Already finalized', out.getvalue())
        foreign = release_json({}, body='<!-- rust-release:' + OTHER + ' -->')
        with mock.patch.object(release, 'api', return_value=[[foreign]]), \
             self.assertRaisesRegex(ValueError, 'another commit or workflow'):
            release.find(TAG, MARKER)

    def test_prepare_resumes_draft_and_replaces_only_changed_files(self):
        files, digest, assets = write_dist(self.dist, {'linux.tar.gz': b'linux', 'win.zip': b'win'})
        stale = release_json({'linux.tar.gz': files['linux.tar.gz'], 'win.zip': '0' * 64}, draft=True, id=42)
        stale_id = next(a['id'] for a in stale['assets'] if a['name'] == 'win.zip')
        uploads, deletes = [], []
        def api(path, method='GET', payload=None, pages=False):
            self.assertNotEqual(method, 'POST')
            if path == 'releases?per_page=100': return [[stale]]
            self.assertEqual(path, 'releases/42')
            return release_json(assets, draft=True, id=42) if len(uploads) == 2 else stale
        def run(cmd, **kwargs):
            self.assertTrue(kwargs['check'])
            if 'DELETE' in cmd: deletes.append(cmd[-1])
            else: uploads.append(Path(cmd[4]).name)
        with mock.patch.object(release, 'api', side_effect=api), \
             mock.patch.object(release.subprocess, 'run', side_effect=run):
            self.assertEqual(release.prepare(TAG, SHA, MARKER, {'version': '1.2.3'}, set(files), self.dist), digest)
        self.assertEqual(deletes, [f'repos/owner/repo/releases/assets/{stale_id}'])
        self.assertEqual(set(uploads), {'win.zip', 'SHA256SUMS'})

    def test_finalize_publishes_draft_and_refuses_changed_state(self):
        files, digest, assets = signed({'app.tar.gz': b'data'})
        draft = release_json(assets, draft=True, id=42)
        patched = []
        def api(path, method='GET', payload=None, pages=False):
            if path.startswith('releases?'): return [[draft]]
            if path.startswith('commits/'): return {'sha': SHA}
            patched.append(payload)
            return dict(draft, draft=False)
        with mock.patch.object(release, 'api', side_effect=api):
            release.finalize(TAG, SHA, MARKER, set(files), digest)
        self.assertEqual(patched, [{'draft': False}])
        for expected, commit, message in [('f' * 64, SHA, 'Assets changed'), (digest, OTHER, 'Tag moved')]:
            def api(path, method='GET', payload=None, pages=False):
                if path.startswith('releases?'): return [[draft]]
                if path.startswith('commits/'): return {'sha': commit}
                self.fail('unexpected mutation')
            with self.subTest(message=message), mock.patch.object(release, 'api', side_effect=api), \
                 self.assertRaisesRegex(ValueError, message):
                release.finalize(TAG, SHA, MARKER, set(files), expected)

class RegistryTests(unittest.TestCase):
    def test_registry_rejects_mismatches_yanks_and_outages(self):
        for digest, yanked in [('0' * 64, False), (SHA, True)]:
            record = {'version': {'checksum': digest, 'yanked': yanked}}
            with mock.patch.object(registry, 'lookup', return_value=record), self.assertRaises(ValueError):
                registry.exists('pkg', '1.2.3', SHA)
        with mock.patch.object(registry, 'urlopen', side_effect=TimeoutError), self.assertRaises(TimeoutError):
            registry.lookup('pkg/1.2.3')

    def test_changelog_selects_only_exact_version(self):
        text = '## Unreleased\nNext\n## [1.2.30]\nOther\n## [1.2.3] - 2026-01-01\nNotes\n## 1.2.2\nOld'
        self.assertEqual(release.notes(text, '1.2.3'), 'Notes')
        self.assertEqual(release.notes(text, '1.2.1'), '')

    def test_pending_selects_oidc_or_bootstrap_and_skips_published(self):
        digests = {n: hashlib.sha256(n.encode()).hexdigest() for n in ('old', 'new', 'done')}
        responses = {'old/1.2.3': None, 'new/1.2.3': None, 'old': {'crate': {}}, 'new': None,
                     'done/1.2.3': {'version': {'checksum': digests['done'], 'yanked': False}}}
        with mock.patch.object(registry, 'lookup', side_effect=responses.get), contextlib.redirect_stdout(io.StringIO()):
            jobs = registry.pending({'version': '1.2.3', 'packages': ['old', 'new', 'done']}, digests)
        self.assertEqual(jobs, {'old': 'trusted', 'new': 'bootstrap'})

    def test_publish_uses_mode_specific_tokens_and_clears_env(self):
        digests = {n: n * 64 for n in ('a', 'b')}
        published, calls = set(), []
        def exists(name, version, digest):
            self.assertEqual((version, digest), ('1.2.3', digests[name]))
            return name in published
        def run(cmd, **kwargs):
            self.assertTrue(kwargs['check'])
            calls.append(kwargs['env'])
            published.add(cmd[-1])
        with mock.patch.dict(os.environ, {'TRUSTED_TOKEN': 't', 'BOOTSTRAP_TOKEN': 'b'}), \
             mock.patch.object(registry, 'exists', side_effect=exists), \
             mock.patch.object(registry.subprocess, 'run', side_effect=run), mock.patch.object(registry.time, 'sleep'):
            registry.publish({'version': '1.2.3', 'packages': ['a', 'b']}, digests, {'a': 'trusted', 'b': 'bootstrap'})
            self.assertFalse({'TRUSTED_TOKEN', 'BOOTSTRAP_TOKEN'} & set(os.environ))
        self.assertEqual([e['CARGO_REGISTRY_TOKEN'] for e in calls], ['t', 'b'])
        self.assertTrue(all('TRUSTED_TOKEN' not in e and 'BOOTSTRAP_TOKEN' not in e for e in calls))

    def test_publish_missing_credential_does_not_fall_back(self):
        digests = {'a': 'a' * 64, 'b': 'b' * 64}
        cases = [({'a': 'trusted'}, {'BOOTSTRAP_TOKEN': 'b'}, 'Missing trusted credential'),
                 ({'a': 'trusted', 'b': 'bootstrap'}, {'TRUSTED_TOKEN': 't'}, 'Missing bootstrap credential'),
                 ({'a': 'trusted'}, {'TRUSTED_TOKEN': '', 'BOOTSTRAP_TOKEN': 'b'}, 'Missing trusted credential')]
        for jobs, env, message in cases:
            with mock.patch.dict(os.environ, env), mock.patch.object(registry, 'exists') as exists, \
                 mock.patch.object(registry.subprocess, 'run') as run, mock.patch.object(registry.time, 'sleep'), \
                 self.subTest(jobs=jobs), self.assertRaisesRegex(ValueError, message):
                registry.publish({'version': '1.2.3', 'packages': list(jobs)}, digests, jobs)
            run.assert_not_called()
            exists.assert_not_called()

if __name__ == '__main__':
    unittest.main()
