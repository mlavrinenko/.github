"""Derive release and build inputs from a locked Cargo project."""

import argparse
import graphlib
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess

HOSTS = {
    'x86_64-unknown-linux-gnu': 'ubuntu-24.04',
    'aarch64-unknown-linux-gnu': 'ubuntu-24.04-arm',
    'aarch64-apple-darwin': 'macos-26',
    'x86_64-apple-darwin': 'macos-26-intel',
    'x86_64-pc-windows-msvc': 'windows-2025',
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def emit(key, value):
    if not isinstance(value, str):
        value = json.dumps(value, separators=(',', ':'))
    require('\n' not in value and '\r' not in value, 'Invalid output')
    with open(os.environ['GITHUB_OUTPUT'], 'a', encoding='utf-8') as output:
        print(f'{key}={value}', file=output)


def checksum(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def plan(metadata, profile, selection='', targets='', tag=None):
    members = {p['name']: p for p in metadata['packages'] if p['id'] in metadata['workspace_members']}
    if profile == 'binary' and not selection:
        names = list(members)
    elif profile in ('workspace', 'binary'):
        names = selection.split()
        require(names and len(set(names)) == len(names), 'Select distinct workspace packages explicitly')
    else:
        require(profile in ('cli', 'library') and not selection and len(members) == 1,
                'Use the workspace profile and select packages for a multi-package workspace')
        names = list(members)
    require(set(names) <= members.keys(), 'Unknown package in selection')
    packages = [members[name] for name in names]
    for p in packages:
        if tag is not None and profile != 'binary':
            require(p['publish'] is None or 'crates-io' in p['publish'], f"Not publishable: {p['name']}")
        require(re.fullmatch('[A-Za-z0-9_-]+', p['name']), 'Unsupported package name')
        require(p['rust_version'], f"Set rust-version for {p['name']}")
    bins = [(p['name'], t['name']) for p in packages for t in p['targets'] if 'bin' in t['kind']]
    require(profile not in ('cli', 'binary') or len(bins) == 1, f'{profile} profile requires one binary')
    require(profile != 'library' or not bins, 'Use the cli profile to ship a binary')
    require(len(bins) <= 1, 'Use a custom build for multiple binaries')
    package, binary = bins[0] if bins else ('', '')
    require(not binary or re.fullmatch('[A-Za-z0-9_-]+', binary), 'Unsupported binary name')
    if profile == 'binary':
        version = members[package]['version']
    else:
        versions = {p['version'] for p in packages}
        require(len(versions) == 1, 'Selected packages must use the same release version')
        version = versions.pop()
    require('+' not in version, 'Use versions without build metadata')
    if tag is not None:
        require(tag == f'v{version}', f'Expected tag v{version}, got {tag}')
    dependencies = {
        p['name']: [d['name'] for d in p['dependencies'] if d.get('path')
                    and d['kind'] != 'dev' and d['name'] in names]
        for p in packages
    }
    ordered = list(graphlib.TopologicalSorter(dependencies).static_order())
    hosts = targets.split() or (list(HOSTS) if binary else list(HOSTS)[:1])
    require(set(hosts) <= HOSTS.keys() and len(hosts) == len(set(hosts)), 'Unknown or duplicate target')
    msrv = max((p['rust_version'] for p in packages), key=lambda v: tuple(map(int, v.split('.'))))
    return dict(profile=profile, version=version, packages=ordered, binary=binary, package=package, msrv=msrv,
                matrix={'include': [dict(os=HOSTS[t], target=t) for t in hosts]})


def package_args(project):
    return [arg for name in project['packages'] for arg in ('-p', name)]


def native_targets(selection):
    args = selection.split()
    selector = (r'--(?:lib|bins|tests|examples|benches|all-targets|'
                r'(?:bin|test|example|bench)=[A-Za-z0-9_-]+)')
    for arg in args:
        require(re.fullmatch(selector, arg),
                f'Expected a Cargo test target selector, got {arg}')
    return args


def verify(project, target_dir):
    if project['profile'] == 'binary':
        return {}
    subprocess.run(['cargo', 'package', '--locked', *package_args(project)], check=True)
    return {name: checksum(target_dir / 'package' / f"{name}-{project['version']}.crate")
            for name in project['packages']}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('mode', choices=['plan', 'verify', 'msrv', 'test'])
    args = parser.parse_args()
    if args.mode == 'plan':
        data = json.loads(subprocess.check_output(['cargo', 'metadata', '--locked', '--no-deps', '--format-version=1']))
        tag = os.environ.get('RELEASE_TAG') or None
        project = plan(data, os.environ['PROFILE'], os.environ['PACKAGES'], os.environ['TARGETS'], tag)
        emit('project', project)
    else:
        project = json.loads(os.environ['PROJECT'])
        if args.mode == 'verify':
            emit('digests', verify(project, Path(os.environ['CARGO_TARGET_DIR'])))
        else:
            if args.mode == 'msrv':
                command = ['check', '--all-targets']
            else:
                command = ['test', *native_targets(os.environ.get('TEST_TARGETS', ''))]
            subprocess.run(['cargo', *command, '--locked', *package_args(project)], check=True)


if __name__ == '__main__':
    main()
