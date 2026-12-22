"""Prepare and seal only our own draft. Published assets are read-only."""

import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
from urllib.parse import urlencode

from archive import filename
from project import checksum, emit, require


def api(path, method='GET', payload=None, pages=False):
    cmd = ['gh', 'api', 'repos/' + os.environ['GITHUB_REPOSITORY'] + '/' + path, '-X', method]
    if pages:
        cmd += ['--paginate', '--slurp']
    if payload is not None:
        cmd += ['--input', '-']
    raw = subprocess.check_output(cmd, input=json.dumps(payload).encode() if payload is not None else None)
    return json.loads(raw)


def gate(tag, sha, branch):
    require(api('commits/refs/tags/' + tag)['sha'] == sha, 'Tag no longer resolves to the triggering commit')
    query = urlencode(dict(event='push', head_sha=sha, branch=branch, per_page=1))
    runs = api('actions/workflows/ci.yml/runs?' + query)['workflow_runs']
    require(runs and runs[0]['conclusion'] == 'success' and runs[0]['head_sha'] == sha,
            'No green push CI on the default branch for this SHA; retry the same tag once CI passes')


def notes(text, version):
    for section in re.split(r'(?m)^##\s+', text)[1:]:
        if re.match(r'\[?v?' + re.escape(version) + r'\]?(?:\s|$)', section):
            return section.partition('\n')[2].strip()
    return ''


def manifest(files):
    return ''.join(f'{files[name]}  {name}\n' for name in sorted(files)).encode()


def assets(release):
    return {item['name']: item.get('digest') for item in release['assets']}


def verify_assets(release, names):
    remote = assets(release)
    require(set(remote) == names | {'SHA256SUMS'}, 'Unexpected or missing release assets')
    require(all(re.fullmatch('sha256:[0-9a-f]{64}', value or '') for value in remote.values()),
            'GitHub did not report all asset digests')
    sums = manifest({name: remote[name][7:] for name in names})
    digest = hashlib.sha256(sums).hexdigest()
    require(remote['SHA256SUMS'] == 'sha256:' + digest, 'Release checksums do not match assets')
    return digest


def find(tag, marker):
    matches = [r for page in api('releases?per_page=100', pages=True) for r in page if r['tag_name'] == tag]
    require(len(matches) <= 1, 'Multiple releases found for this tag')
    if not matches:
        return None
    release = matches[0]
    require(marker in (release['body'] or ''), 'Release belongs to another commit or workflow')
    return release


def prepare(tag, sha, marker, project, names, dist):
    release = find(tag, marker)
    if release and not release['draft']:
        return verify_assets(release, names)
    files = {path.name: checksum(path) for path in dist.iterdir() if path.is_file()}
    require(set(files) == names, 'Unexpected or missing build output')
    sums = manifest(files)
    (dist / 'SHA256SUMS').write_bytes(sums)
    files['SHA256SUMS'] = hashlib.sha256(sums).hexdigest()
    if not release:
        changelog = Path('project/CHANGELOG.md')
        body = notes(changelog.read_text(encoding='utf-8'), project['version']) if changelog.exists() else ''
        if not body:
            body = api('releases/generate-notes', 'POST', dict(tag_name=tag, target_commitish=sha))['body']
        release = api('releases', 'POST', dict(tag_name=tag, target_commitish=sha, name=tag,
                      draft=True, prerelease='-' in tag, body=body + '\n\n' + marker))
    require(release['draft'], 'Not a draft')
    current = assets(release)
    require(current.keys() <= files.keys(), 'Unexpected draft assets; inspect manually')
    for name, digest in files.items():
        if current.get(name) == 'sha256:' + digest:
            continue
        # Native executables may not be byte-reproducible across hosted runners.
        # Only replace an asset by ID on the validated draft, never by tag.
        if name in current:
            item = next(a for a in release['assets'] if a['name'] == name)
            require(api(f"releases/{release['id']}")['draft'], 'Draft was published during upload')
            subprocess.run(['gh', 'api', '-X', 'DELETE',
                            f"repos/{os.environ['GITHUB_REPOSITORY']}/releases/assets/{item['id']}"], check=True)
        subprocess.run(['gh', 'release', 'upload', tag, str(dist / name),
                        '--repo', os.environ['GITHUB_REPOSITORY']], check=True)
    fresh = api(f"releases/{release['id']}")
    require(verify_assets(fresh, names) == files['SHA256SUMS'], 'Upload digest mismatch')
    return files['SHA256SUMS']


def finalize(tag, sha, marker, names, digest):
    release = find(tag, marker)
    require(release and verify_assets(release, names) == digest, 'Assets changed after preparation')
    require(api('commits/refs/tags/' + tag)['sha'] == sha, 'Tag moved after preparation')
    if release['draft']:
        result = api(f"releases/{release['id']}", 'PATCH', {'draft': False})
        require(not result['draft'], 'Could not publish release')
    else:
        print('Already finalized; verified existing release')


def main():
    tag, sha = os.environ['GITHUB_REF_NAME'], os.environ['GITHUB_SHA']
    if sys.argv[1] == 'gate':
        gate(tag, sha, os.environ['DEFAULT_BRANCH'])
        return
    project = json.loads(os.environ['PROJECT'])
    marker = f'<!-- rust-release:{sha} -->'
    names = {filename(project, host['target']) for host in project['matrix']['include']}
    if sys.argv[1] == 'prepare':
        emit('digest', prepare(tag, sha, marker, project, names, Path('dist')))
    elif sys.argv[1] == 'finalize':
        finalize(tag, sha, marker, names, os.environ['EXPECTED'])
    else:
        raise SystemExit('Unknown release operation')


if __name__ == '__main__':
    main()
