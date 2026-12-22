"""Build and smoke-test each native archive without interpreting caller shell code."""

import json
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import tarfile
import tempfile
import zipfile

from project import require


def filename(project, target):
    extension = 'zip' if 'windows' in target else 'tar.gz'
    return f"{project['binary']}-v{project['version']}-{target}.{extension}"


def assets(root, entries):
    for line in entries.splitlines():
        name = line.strip()
        if not name:
            continue
        relative = Path(name)
        require(not relative.anchor and '..' not in relative.parts and relative.parts,
                f'Expected a relative asset path: {name}')
        path = root / relative
        require(path.resolve() == root.resolve() / relative and path.exists(), f'Invalid asset: {name}')
        for file in [path, *path.rglob('*')]:
            require(not file.is_symlink() and '.git' not in file.parts, f'Unsafe asset: {file}')
        yield relative


def create(project, target, binary, entries, smoke, output):
    output.mkdir(parents=True, exist_ok=True)
    archive = output / filename(project, target)
    with tempfile.TemporaryDirectory() as tmp:
        stage = Path(tmp) / 'stage'
        stage.mkdir()
        shutil.copy2(binary, stage)
        for relative in assets(Path.cwd(), entries):
            dest = stage / relative
            require(not dest.exists(), f'Duplicate archive path: {relative}')
            dest.parent.mkdir(parents=True, exist_ok=True)
            if relative.is_dir():
                shutil.copytree(relative, dest)
            else:
                shutil.copy2(relative, dest)
        files = sorted(p.relative_to(stage) for p in stage.rglob('*') if p.is_file())
        extracted = Path(tmp) / 'smoke'
        if archive.suffix == '.zip':
            with zipfile.ZipFile(archive, 'w', compression=zipfile.ZIP_DEFLATED) as z:
                for name in files:
                    z.write(stage / name, name)
            with zipfile.ZipFile(archive) as z:
                z.extractall(extracted)
        else:
            with tarfile.open(archive, 'w:gz') as tar:
                for name in files:
                    tar.add(stage / name, name)
            with tarfile.open(archive) as tar:
                tar.extractall(extracted, filter='data')
        for name in files:
            require((extracted / name).stat().st_size == (stage / name).stat().st_size,
                    f'Archive is missing or truncated: {name}')
        exe = extracted / binary.name
        subprocess.run([exe, '--version'], cwd=extracted, check=True, timeout=30)
        if smoke.strip():
            subprocess.run([exe, *shlex.split(smoke)], cwd=extracted, check=True, timeout=30)
    return archive


def main():
    project = json.loads(os.environ['PROJECT'])
    target = os.environ['TARGET']
    host = subprocess.check_output(['rustc', '-vV'], text=True).splitlines()
    require(f'host: {target}' in host, f'Expected native runner for {target}')
    subprocess.run(['cargo', 'build', '--locked', '--release', '--target', target,
                    '-p', project['package'], '--bin', project['binary']], check=True)
    exe = project['binary'] + ('.exe' if 'windows' in target else '')
    binary = Path(os.environ['CARGO_TARGET_DIR']) / target / 'release' / exe
    create(project, target, binary, os.environ['ASSETS'], os.environ['SMOKE'], Path('../dist'))


if __name__ == '__main__':
    main()
