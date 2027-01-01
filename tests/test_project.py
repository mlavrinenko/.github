"""Offline stdlib tests for the shared release scripts."""

import copy
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent / 'scripts'
FIXTURES = HERE / 'fixtures'
sys.path.insert(0, str(SCRIPTS))

import archive
import project


def offline_env(**values):
    return dict(os.environ, CARGO_NET_OFFLINE='true',
                **{key: str(value) for key, value in values.items()})


def scratch():
    parent = '/var/tmp' if os.access('/var/tmp', os.W_OK) else None
    return tempfile.TemporaryDirectory(dir=parent)


def cargo_metadata(name):
    return json.loads(subprocess.check_output(
        ['cargo', 'metadata', '--locked', '--no-deps', '--offline', '--format-version=1'],
        cwd=FIXTURES / name, env=offline_env(), text=True))


def host_target():
    output = subprocess.check_output(['rustc', '-vV'], text=True)
    return next(line.split(': ', 1)[1] for line in output.splitlines()
                if line.startswith('host: '))


@unittest.skipUnless(shutil.which('cargo') and shutil.which('rustc'), 'requires cargo')
class ScriptTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.meta = {name: cargo_metadata(name) for name in ('cli', 'library', 'workspace')}

    def test_profiles(self):
        cli = project.plan(self.meta['cli'], 'cli', tag='v0.1.0')
        self.assertEqual((cli['version'], cli['packages'], cli['package'], cli['binary'],
                          cli['msrv']),
                         ('0.1.0', ['fixture-cli'], 'fixture-cli', 'fixture-cli', '1.85'))
        self.assertTrue(cli['matrix']['include'])
        lib = project.plan(self.meta['library'], 'library')
        self.assertEqual((lib['packages'], lib['package'], lib['binary']),
                         (['fixture-lib'], '', ''))

    def test_workspace_order_and_selection(self):
        ws = self.meta['workspace']
        both = project.plan(ws, 'workspace', 'fixture-app fixture-core', tag='v0.1.0')
        self.assertEqual(both['packages'], ['fixture-core', 'fixture-app'])
        self.assertEqual((both['package'], both['binary']), ('fixture-app', 'fixture-app'))
        core = project.plan(ws, 'workspace', 'fixture-core')
        self.assertEqual((core['packages'], core['package'], core['binary']),
                         (['fixture-core'], '', ''))

    def test_invalid_selection_tag_and_profiles(self):
        ws = self.meta['workspace']
        for selection in ('', 'fixture-core fixture-core', 'fixture-core missing'):
            with self.subTest(selection=selection), self.assertRaises(ValueError):
                project.plan(ws, 'workspace', selection)
        with self.assertRaises(ValueError):
            project.plan(self.meta['cli'], 'cli', tag='v9.9.9')
        for name, profile in [('library', 'cli'), ('cli', 'library'), ('workspace', 'cli')]:
            with self.subTest(profile=profile), self.assertRaises(ValueError):
                project.plan(self.meta[name], profile)

    def test_binary_uses_executable_version_without_packaging(self):
        ws = copy.deepcopy(self.meta['workspace'])
        app, core = sorted(ws['packages'], key=lambda p: p['name'])
        app['publish'] = core['publish'] = []
        core.update(version='0.8.0', rust_version='1.92')
        plan = project.plan(ws, 'binary', tag='v0.1.0')
        self.assertEqual((plan['version'], plan['msrv'], plan['binary']), ('0.1.0', '1.92', 'fixture-app'))
        self.assertEqual(plan['packages'], ['fixture-core', 'fixture-app'])
        with mock.patch.object(subprocess, 'run') as run:
            self.assertEqual(project.verify(plan, None), {})
            run.assert_not_called()
        with self.assertRaisesRegex(ValueError, 'Expected tag v0.1.0'):
            project.plan(ws, 'binary', tag='v0.8.0')
        with self.assertRaisesRegex(ValueError, 'Not publishable'):
            project.plan(ws, 'workspace', 'fixture-app', tag='v0.1.0')
        with self.assertRaisesRegex(ValueError, 'same release version'):
            project.plan(ws, 'workspace', 'fixture-app fixture-core')

    def test_binary_requires_exactly_one_selected_executable(self):
        ws = copy.deepcopy(self.meta['workspace'])
        with self.assertRaisesRegex(ValueError, 'requires one binary'):
            project.plan(ws, 'binary', 'fixture-core')
        core = next(p for p in ws['packages'] if p['name'] == 'fixture-core')
        core['targets'].append({'name': 'tool', 'kind': ['bin']})
        with self.assertRaisesRegex(ValueError, 'requires one binary'):
            project.plan(ws, 'binary')
        self.assertEqual(project.plan(ws, 'binary', 'fixture-app')['binary'], 'fixture-app')

    def test_native_target_selection(self):
        self.assertEqual(project.native_targets(''), [])
        self.assertEqual(project.native_targets('--lib --bins --test=smoke'),
                         ['--lib', '--bins', '--test=smoke'])
        for arg in ('--config=cfg', '--', '--test=', '--test=../other', '-p', '--workspace'):
            with self.subTest(arg=arg), self.assertRaises(ValueError):
                project.native_targets(arg)

    def test_package_real_fixture_offline(self):
        with scratch() as tmp:
            work = Path(tmp) / 'work'
            target = Path(tmp) / 'target'
            output = Path(tmp) / 'github-output'
            shutil.copytree(FIXTURES / 'workspace', work)
            plan = project.plan(self.meta['workspace'], 'workspace',
                                'fixture-app fixture-core')
            env = offline_env(PROJECT=json.dumps(plan), CARGO_TARGET_DIR=target,
                              GITHUB_OUTPUT=output)
            result = subprocess.run(
                [sys.executable, '-B', str(SCRIPTS / 'project.py'), 'verify'],
                cwd=work, env=env, capture_output=True, text=True, timeout=180)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            digests = json.loads(output.read_text().strip().split('=', 1)[1])
            self.assertEqual(list(digests), ['fixture-core', 'fixture-app'])
            for name, digest in digests.items():
                crate = target / 'package' / f'{name}-0.1.0.crate'
                self.assertTrue(crate.is_file())
                self.assertEqual(digest, hashlib.sha256(crate.read_bytes()).hexdigest())

    def test_native_archive_smoke(self):
        target = host_target()
        if target not in project.HOSTS:
            self.skipTest(f'unsupported host {target}')
        with scratch() as tmp:
            work = Path(tmp) / 'work'
            shutil.copytree(FIXTURES / 'cli', work)
            plan = project.plan(self.meta['cli'], 'cli', targets=target)
            env = offline_env(PROJECT=json.dumps(plan), TARGET=target,
                              CARGO_TARGET_DIR=Path(tmp) / 'target',
                              ASSETS='examples\nREADME.md\nLICENSE\nCHANGELOG.md\ntests\n',
                              SMOKE='--check')
            result = subprocess.run(
                [sys.executable, '-B', str(SCRIPTS / 'archive.py')],
                cwd=work, env=env, capture_output=True, text=True, timeout=180)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertIn('fixture-cli 0.1.0', result.stdout)
            self.assertIn('ok: examples/sample.txt', result.stdout)
            archives = list((Path(tmp) / 'dist').iterdir())
            self.assertEqual(len(archives), 1)
            self.assertTrue(archives[0].name.startswith('fixture-cli-v0.1.0-'))

    def test_asset_path_safety(self):
        with scratch() as tmp:
            root = Path(tmp) / 'root'
            outside = Path(tmp) / 'outside'
            root.mkdir()
            outside.mkdir()
            (root / 'README.md').write_text('hello')
            (root / 'examples').mkdir()
            (root / '.git').mkdir()
            (root / 'inside').symlink_to('README.md')
            (root / 'outside').symlink_to(outside)
            self.assertEqual(list(archive.assets(root, '\n README.md \nexamples\n')),
                             [Path('README.md'), Path('examples')])
            for entry in ['../escape', str(outside), 'missing', 'inside', 'outside',
                          '.git', '.']:
                with self.subTest(entry=entry), self.assertRaises(ValueError):
                    list(archive.assets(root, entry))
