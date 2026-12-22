"""Plan before authenticating. Never fall back to a bootstrap token on an OIDC error."""

import json
import os
import subprocess
import sys
import time
from urllib.error import HTTPError
from urllib.request import Request, urlopen

from project import emit, require


def lookup(path):
    url = f'https://crates.io/api/v1/crates/{path}'
    agent = 'rust-release (https://github.com/' + os.environ['GITHUB_REPOSITORY'] + ')'
    try:
        with urlopen(Request(url, headers={'User-Agent': agent}), timeout=30) as response:
            return json.load(response)
    except HTTPError as error:
        if error.code == 404:
            return None
        raise


def exists(name, version, digest):
    result = lookup(f'{name}/{version}')
    if result is None:
        return False
    item = result['version']
    require(item['checksum'] == digest and not item['yanked'],
            f'{name} {version} already exists with different bytes or is yanked; refusing to continue')
    print(f'Confirmed {name} {version}: {digest}')
    return True


def pending(project, digests):
    jobs = {}
    for name in project['packages']:
        if not exists(name, project['version'], digests[name]):
            jobs[name] = 'trusted' if lookup(name) is not None else 'bootstrap'
    return jobs


def publish(project, digests, jobs):
    # Cargo retains credentials for registry index access. Do not pass either
    # credential to packages that are not being published with it.
    tokens = {mode: os.environ.pop(key, '') for mode, key in
              [('trusted', 'TRUSTED_TOKEN'), ('bootstrap', 'BOOTSTRAP_TOKEN')]}
    for mode in set(jobs.values()):
        require(tokens[mode], f'Missing {mode} credential; check the crates-io environment and Trusted Publishing')
    version = project['version']
    for name in project['packages']:
        if name not in jobs or exists(name, version, digests[name]):
            continue
        # Verification ran in a separate read-only job at the same commit.
        cmd = ['cargo', 'publish', '--registry', 'crates-io', '--locked', '--no-verify', '-p', name]
        subprocess.run(cmd, check=True, env=dict(os.environ, CARGO_REGISTRY_TOKEN=tokens[jobs[name]]))
        for delay in (2, 4, 8, 16, 32):
            time.sleep(delay)
            if exists(name, version, digests[name]):
                break
        else:
            raise RuntimeError(f'{name} not visible yet; retry this tag, do not move it')


if __name__ == '__main__':
    project = json.loads(os.environ['PROJECT'])
    digests = json.loads(os.environ['DIGESTS'])
    if sys.argv[1] == 'plan':
        jobs = pending(project, digests)
        emit('jobs', jobs)
        emit('trusted', 'trusted' in jobs.values())
        emit('bootstrap', 'bootstrap' in jobs.values())
    elif sys.argv[1] == 'publish':
        publish(project, digests, json.loads(os.environ['PENDING']))
    else:
        raise SystemExit('Expected plan or publish')
