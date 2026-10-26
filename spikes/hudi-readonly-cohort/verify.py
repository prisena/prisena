#!/usr/bin/env python3
"""Reproduce an isolated dependency probe. Never edits application inputs."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import tarfile
import time

HERE = Path(__file__).resolve().parent
REV = 'cc5365b59a4fc84051718fbb40abe2dd444ce0ba'
ARCHIVE_SHA256 = '59f28c314c9557bdcd992cc1444d9f116d8464f07c33aa66fc086d8dfeaca084'
URL = f'https://codeload.github.com/apache/hudi-rs/tar.gz/{REV}'

def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def inventory(root):
    entries = []
    for path in sorted(root.rglob('*')):
        entry = {'path': str(path.relative_to(root)), 'kind': '', 'mode': oct(stat.S_IMODE(path.lstat().st_mode))}
        if path.is_symlink():
            entry.update(kind='symlink', target=path.readlink().as_posix())
        elif path.is_file():
            entry.update(kind='file', bytes=path.stat().st_size, sha256=digest(path))
        elif path.is_dir():
            entry.update(kind='directory')
        else:
            raise RuntimeError(f'special member: {path}')
        entries.append(entry)
    return entries

def record(out, label, command, cwd, environment=None):
    result_dir = out / 'results'
    result_dir.mkdir(exist_ok=True)
    base = label
    ordinal = 1
    while (result_dir / f'{label}.json').exists():
        ordinal += 1
        label = f'{base}-{ordinal:02d}'
    log = result_dir / f'{label}.log'
    start = time.time()
    with log.open('w') as output:
        result = subprocess.run(command, cwd=cwd, env=environment, stdout=output, stderr=subprocess.STDOUT, check=False)
    facts = {'command': command, 'cwd': str(cwd), 'exit_code': result.returncode,
             'elapsed_seconds': time.time() - start, 'log_sha256': digest(log),
             'source_revision': REV, 'patch_sha256': digest(HERE / 'hudi-cc5365-df551-optional-lance.patch'),
             'script_sha256': digest(Path(__file__).resolve()),
             'harness_test_sha256': digest(out / 'harness/tests/cohort.rs') if (out / 'harness/tests/cohort.rs').exists() else None}
    (result_dir / f'{label}.json').write_text(json.dumps(facts, indent=2) + '\n')
    print(json.dumps(facts, indent=2), flush=True)
    if result.returncode:
        print(log.read_text()[-6000:], flush=True)
        raise SystemExit(result.returncode)
    return log

def prepare(args):
    out = args.output.resolve()
    if out.exists():
        raise SystemExit('prepare requires a new output directory')
    archive = args.archive.resolve() if args.archive else out.parent / f'hudi-rs-{REV}.tar.gz'
    if not archive.exists():
        environment = dict(os.environ)
        for name in ['HTTPS_PROXY', 'HTTP_PROXY', 'ALL_PROXY', 'https_proxy', 'http_proxy', 'all_proxy']:
            environment.pop(name, None)
        subprocess.run(['curl', '--fail', '--location', '--retry', '2', '--connect-timeout', '15', '--max-time', '120', URL, '--output', str(archive)], env=environment, check=True)
    if digest(archive) != ARCHIVE_SHA256:
        raise SystemExit('official archive SHA-256 mismatch')
    out.mkdir()
    with tarfile.open(archive) as source:
        for member in source.getmembers():
            path = Path(member.name)
            if path.is_absolute() or '..' in path.parts or path.parts[0] != f'hudi-rs-{REV}':
                raise SystemExit(f'unexpected archive path: {member.name}')
        source.extractall(out, filter='data')
    original = out / f'hudi-rs-{REV}'
    expected = json.loads((HERE / 'UPSTREAM_INVENTORY.json').read_text())
    if inventory(original) != expected:
        raise SystemExit('complete upstream path/mode/hash inventory mismatch')
    original.rename(out / 'original')
    shutil.copytree(out / 'original', out / 'upstream', symlinks=True)
    record(out, 'patch-check', ['git', 'apply', '--check', str(HERE / 'hudi-cc5365-df551-optional-lance.patch')], out / 'upstream')
    record(out, 'patch-apply', ['git', 'apply', str(HERE / 'hudi-cc5365-df551-optional-lance.patch')], out / 'upstream')
    app_root = args.app_root.resolve()
    avro_source = app_root / 'third_party/arrow-avro'
    avro_expected = json.loads((HERE / 'CHECKED_AVRO_INVENTORY.json').read_text())
    if inventory(avro_source) != avro_expected:
        raise SystemExit('checked Arrow-Avro source changed; requalify the probe')
    shutil.copytree(avro_source, out / 'checked-arrow-avro', symlinks=True)
    shutil.copytree(HERE / 'harness', out / 'harness')
    manifest = (HERE / 'harness/Cargo.toml.in').read_text().replace('@CHECKED_AVRO@', '../checked-arrow-avro')
    (out / 'harness/Cargo.toml').write_text(manifest)
    if (HERE / 'Cargo.lock').exists():
        shutil.copyfile(HERE / 'Cargo.lock', out / 'harness/Cargo.lock')
    binding = {'source_revision': REV, 'archive_url': URL, 'archive_sha256': digest(archive),
               'archive_bytes': archive.stat().st_size, 'patch_sha256': digest(HERE / 'hudi-cc5365-df551-optional-lance.patch'),
               'original_inventory_sha256': digest(HERE / 'UPSTREAM_INVENTORY.json'),
               'checked_avro_inventory_sha256': digest(HERE / 'CHECKED_AVRO_INVENTORY.json'),
               'application_manifest_sha256': digest(app_root / 'Cargo.toml'),
               'application_lock_sha256': digest(app_root / 'Cargo.lock'),
               'patched_inventory': inventory(out / 'upstream')}
    (out / 'source-binding.json').write_text(json.dumps(binding, indent=2) + '\n')
    print(f'prepared {out}; no Cargo compilation or native acceptance performed', flush=True)

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action', choices=['prepare', 'lock', 'metadata', 'check', 'test', 'fmt', 'clippy'])
    parser.add_argument('output', type=Path)
    parser.add_argument('--archive', type=Path)
    parser.add_argument('--app-root', type=Path, default=HERE.parents[1])
    parser.add_argument('--target-dir', type=Path, help='dedicated Cargo target directory')
    parser.add_argument('--online', action='store_true', help='allow Cargo registry access; default is offline')
    args = parser.parse_args()
    if args.action == 'prepare':
        prepare(args)
        return
    out = args.output.resolve()
    manifest = out / 'harness/Cargo.toml'
    binding = json.loads((out / 'source-binding.json').read_text())
    if binding['patch_sha256'] != digest(HERE / 'hudi-cc5365-df551-optional-lance.patch'):
        raise SystemExit('probe patch differs from prepared source')
    if inventory(out / 'upstream') != binding['patched_inventory']:
        raise SystemExit('prepared upstream source path/mode/hash inventory changed')
    if inventory(out / 'checked-arrow-avro') != json.loads((HERE / 'CHECKED_AVRO_INVENTORY.json').read_text()):
        raise SystemExit('prepared checked Arrow-Avro source changed')
    environment = dict(os.environ, CARGO_TARGET_DIR=str(args.target_dir.resolve() if args.target_dir else out / 'target'), CARGO_BUILD_JOBS='2')
    cargo = ['cargo', '+1.98.1']
    network = [] if args.online else ['--offline']
    if args.action == 'lock':
        record(out, 'lock', cargo + ['generate-lockfile', '--manifest-path', str(manifest)] + network, out, environment)
    elif args.action == 'metadata':
        log = record(out, 'metadata', cargo + ['metadata', '--locked', '--format-version', '1', '--manifest-path', str(manifest)] + network, out, environment)
        graph = json.loads(next(line for line in log.read_text().splitlines() if line.startswith('{"packages":')))
        nodes = {node['id'] for node in graph['resolve']['nodes']}
        active = [package for package in graph['packages'] if package['id'] in nodes]
        families = {p['name']: p['version'] for p in active if p['name'].startswith(('datafusion', 'arrow', 'parquet', 'object_store', 'hudi'))}
        assert all(p['version'] == '55.1.0' for p in active if p['name'].startswith('datafusion'))
        assert all(p['version'] == '59.3.0' for p in active if p['name'].startswith('arrow') or p['name'] == 'parquet')
        assert [p['version'] for p in active if p['name'] == 'object_store'] == ['0.13.2']
        assert not [p for p in active if p['name'].startswith(('lance-', 'rocksdb', 'librocksdb-sys', 'prost-build'))]
        summary = {'status': 'metadata-only', 'families': families, 'active_packages': len(active),
                   'lock_sha256': digest(out / 'harness/Cargo.lock'),
                   'platform_filter': None,
                   'features': {p['name']: next(node['features'] for node in graph['resolve']['nodes'] if node['id'] == p['id'])
                                for p in active if p['name'] in ['hudi-core', 'hudi-datafusion', 'hudi-test', 'datafusion', 'arrow-avro', 'object_store', 'parquet']},
                   'excluded': ['Lance', 'Arrow 58', 'RocksDB', 'prost-build']}
        (out / 'results/cohort.json').write_text(json.dumps(summary, indent=2) + '\n')
        print(json.dumps(summary, indent=2), flush=True)
    elif args.action in ['check', 'test']:
        record(out, args.action, cargo + [args.action, '--locked', '--manifest-path', str(manifest)] + (['--tests'] if args.action == 'check' else []) + network, out, environment)
    elif args.action == 'clippy':
        record(out, 'clippy', cargo + ['clippy', '--all-targets', '--locked', '--manifest-path', str(manifest)] + network + ['--', '-D', 'warnings'], out, environment)
    elif args.action == 'fmt':
        record(out, 'fmt', cargo + ['fmt', '--manifest-path', str(manifest), '--', '--check'], out, environment)

if __name__ == '__main__':
    main()
