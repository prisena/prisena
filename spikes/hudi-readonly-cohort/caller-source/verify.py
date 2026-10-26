#!/usr/bin/env python3
"""Reproduce H1b caller-source routing outside Prisena's Cargo workspace."""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time
import tomllib

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
BASE = HERE.parent
spec = importlib.util.spec_from_file_location('hudi_h1', BASE / 'verify.py')
h1 = importlib.util.module_from_spec(spec)
spec.loader.exec_module(h1)
SUPPLEMENTAL = 'hudi-cc5365b5-caller-source-reader-seams.patch'
COMBINED = 'hudi-cc5365b5-cohort-and-reader-seams.patch'
PINS = {
    SUPPLEMENTAL: 'b76d29bc4d11c74b21fe6219f3bb4d7df03a8631a39399f2815b5fb1c0346d3a',
    COMBINED: '149dd179166b74e197d3a5a12360243f9861207aed6f818700d4c54d62650f2d',
    'source-binding.json': '1c9f1e0088aa65e56914e26c7882d2828052424d4596da8ffb9aba1cbe9493cd',
}
H1_PINS = {
    'hudi-cc5365-df551-optional-lance.patch': '36e14fd9ebb3d66be300fcb9492eab9b650a9bf1ef6a1150b2a52cf834c3fe9f',
    'verify.py': '6af32337881c79a35184429b7efa3ef4d5dfe8398316874b570ceff7ed30952e',
    'harness/tests/cohort.rs': '2aef9b7b7424a242e13cf842576a377d35ec90026332d4bca1f4fde572032e4f',
    'Cargo.lock': '14c2413f7a391993bc831b8f545a26721ffdbb0b32ad48e546142f2d9a240828',
}
ENVIRONMENT = {
    'CARGO_BUILD_JOBS': '2', 'CARGO_PROFILE_DEV_DEBUG': '0',
    'CARGO_PROFILE_TEST_DEBUG': '0', 'CARGO_INCREMENTAL': '0',
}


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def inputs():
    for root, pins in [(HERE, PINS), (BASE, H1_PINS)]:
        for name, expected in pins.items():
            require(h1.digest(root / name) == expected, f'input changed; requalify {root / name}')
    packet = json.loads((HERE / 'source-binding.json').read_text())
    require(packet['officialCommit'] == h1.REV, 'official source revision mismatch')
    require(len(packet['files']) == 539 and len(packet['completeInventory']) == 686,
            'complete source inventory counts changed')
    for name in ['Cargo.lock', 'tests/controlled_source.rs']:
        source = HERE / ('Cargo.lock' if name == 'Cargo.lock' else f'harness/{name}')
        require(h1.digest(source) == packet['harnessSha256'][name], f'captured harness changed: {name}')
    require(h1.digest(BASE / 'harness/tests/cohort.rs') == packet['harnessSha256']['tests/cohort.rs'],
            'original H1 cohort tests changed')
    manifest = (HERE / 'harness/Cargo.toml.in').read_text().replace('@CHECKED_AVRO@', '../checked-arrow-avro')
    require(hashlib.sha256(manifest.encode()).hexdigest() == packet['harnessSha256']['Cargo.toml'],
            'captured harness manifest changed')
    old = tomllib.loads((BASE / 'Cargo.lock').read_text())
    new = tomllib.loads((HERE / 'Cargo.lock').read_text())
    require(old.keys() == new.keys() and old['version'] == new['version'], 'lock format changed')
    require(len(old['package']) == len(new['package']), 'resolved lock package count changed')
    for before, after in zip(old['package'], new['package'], strict=True):
        if before['name'] == 'prisena-hudi-readonly-cohort-probe':
            expected = dict(before, dependencies=sorted(before['dependencies'] + ['async-trait', 'futures', 'serde_json']))
            require(after == expected, 'only the three already-resolved harness direct edges may change')
        else:
            require(before == after, f'H1 locked package changed: {before["name"]}')
    return packet


def hashes():
    names = list(PINS) + ['Cargo.lock', 'harness/Cargo.toml.in', 'harness/tests/controlled_source.rs', 'verify.py']
    return {name: h1.digest(HERE / name) for name in names}


def write_result(out, label, facts, log_text=None):
    directory = out / 'results'
    directory.mkdir(exist_ok=True)
    base, ordinal = label, 1
    while (directory / f'{label}.json').exists():
        ordinal += 1
        label = f'{base}-{ordinal:02d}'
    if log_text is not None:
        log = directory / f'{label}.log'
        log.write_text(log_text)
        facts['log_sha256'] = h1.digest(log)
    facts.update(source_revision=h1.REV, inputs=hashes())
    (directory / f'{label}.json').write_text(json.dumps(facts, indent=2) + '\n')
    print(json.dumps(facts, indent=2), flush=True)


def source_check(out):
    packet = inputs()
    require(h1.inventory(out / 'original') == json.loads((BASE / 'UPSTREAM_INVENTORY.json').read_text()),
            'original complete path/mode/hash inventory changed')
    baseline = json.loads((out / 'h1-source-binding.json').read_text())
    require(h1.inventory(out / 'h1-upstream') == baseline['patched_inventory'],
            'prepared H1 base path/mode/hash inventory changed')
    require(h1.inventory(out / 'upstream') == packet['completeInventory'],
            'caller-source complete path/mode/hash inventory changed')
    require(h1.inventory(out / 'checked-arrow-avro') == json.loads((BASE / 'CHECKED_AVRO_INVENTORY.json').read_text()),
            'prepared checked Arrow-Avro changed')
    changed = []
    for row in packet['files']:
        before, after = out / 'h1-upstream' / row['path'], out / 'upstream' / row['path']
        require(h1.digest(before) == row['candidateSha256'], f'H1 candidate changed: {row["path"]}')
        require(h1.digest(after) == row['sha256'], f'caller-source file changed: {row["path"]}')
        if row['candidateSha256'] != row['sha256']:
            changed.append(row['path'])
        if before.name == 'Cargo.toml' or 'LICENSE' in before.name or before.name == 'NOTICE':
            require(before.read_bytes() == after.read_bytes(), f'manifest/license changed: {row["path"]}')
    require(changed == packet['changedSourcePaths'], 'source changed-path set differs')
    require(all(name.startswith('crates/') and name.endswith('.rs') for name in changed),
            'supplemental patch must change Rust source only')
    require([(r['path'], r['kind'], r['mode']) for r in baseline['patched_inventory']] ==
            [(r['path'], r['kind'], r['mode']) for r in packet['completeInventory']],
            'supplemental patch changed source path/kind/mode inventory')
    manifest = (HERE / 'harness/Cargo.toml.in').read_text().replace('@CHECKED_AVRO@', '../checked-arrow-avro')
    require((out / 'harness/Cargo.toml').read_text() == manifest, 'prepared manifest changed')
    for name in ['Cargo.lock', 'tests/cohort.rs', 'tests/controlled_source.rs']:
        expected = HERE / 'Cargo.lock' if name == 'Cargo.lock' else (BASE / f'harness/{name}' if name == 'tests/cohort.rs' else HERE / f'harness/{name}')
        require((out / 'harness' / name).read_bytes() == expected.read_bytes(), f'prepared harness changed: {name}')
    app = Path(json.loads((out / 'source-binding.json').read_text())['application_root'])
    require(h1.digest(app / 'Cargo.toml') == baseline['application_manifest_sha256'], 'application manifest changed')
    require(h1.digest(app / 'Cargo.lock') == baseline['application_lock_sha256'], 'application lock changed')
    return {'source_files': 539, 'source_paths_and_modes': 686, 'changed_source_paths': changed,
            'h1_graph': 'identical packages, versions, sources and checksums; three existing harness direct edges added',
            'manifests_licenses': 'unchanged', 'application_manifest_lock': 'unchanged'}


def environment(args):
    value = dict(os.environ, **ENVIRONMENT)
    value['CARGO_TARGET_DIR'] = str(args.target_dir.resolve() if args.target_dir else args.output.resolve() / 'target')
    value['CARGO_NET_OFFLINE'] = 'false' if args.online else 'true'
    return value


def run(out, label, command, cwd, env):
    start = time.monotonic()
    completed = subprocess.run(command, cwd=cwd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, check=False)
    facts = {'command': command, 'cwd': str(cwd), 'exit_code': completed.returncode,
             'elapsed_seconds': round(time.monotonic() - start, 3),
             'environment': {name: env[name] for name in [*ENVIRONMENT, 'CARGO_TARGET_DIR', 'CARGO_NET_OFFLINE']}}
    write_result(out, label, facts, completed.stdout)
    if completed.returncode:
        print(completed.stdout[-12000:], flush=True)
        raise SystemExit(completed.returncode)
    return completed.stdout


def prepare(args):
    packet = inputs()
    out = args.output.resolve()
    # Delegate only exact official archive extraction and the unchanged H1 patch.
    h1.prepare(args)
    (out / 'source-binding.json').rename(out / 'h1-source-binding.json')
    shutil.copytree(out / 'upstream', out / 'h1-upstream', symlinks=True)
    env = environment(args)
    for label, option in [('supplemental-check', '--check'), ('supplemental-apply', None)]:
        run(out, label, ['git', 'apply'] + ([option] if option else []) + [str(HERE / SUPPLEMENTAL)], out / 'upstream', env)
    combined = out / 'combined-check'
    shutil.copytree(out / 'original', combined, symlinks=True)
    for label, option in [('combined-check', '--check'), ('combined-apply', None)]:
        run(out, label, ['git', 'apply'] + ([option] if option else []) + [str(HERE / COMBINED)], combined, env)
    require(h1.inventory(combined) == packet['completeInventory'], 'combined and sequential patches differ')
    shutil.rmtree(combined)
    shutil.copyfile(HERE / 'Cargo.lock', out / 'harness/Cargo.lock')
    shutil.copyfile(HERE / 'harness/tests/controlled_source.rs', out / 'harness/tests/controlled_source.rs')
    (out / 'harness/Cargo.toml').write_text((HERE / 'harness/Cargo.toml.in').read_text().replace('@CHECKED_AVRO@', '../checked-arrow-avro'))
    (out / 'source-binding.json').write_text(json.dumps({
        'source_revision': h1.REV, 'application_root': str(args.app_root.resolve()),
        'inputs': hashes(), 'prepared_inventory': packet['completeInventory'],
        'combined_matches_sequential': True,
    }, indent=2) + '\n')
    write_result(out, 'source-check', {'status': 'passed', **source_check(out)})
    print(f'prepared fresh H1b source at {out}; no application/native authority', flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action', choices=['prepare', 'source', 'metadata', 'fmt', 'check', 'test', 'clippy'])
    parser.add_argument('output', type=Path)
    parser.add_argument('--archive', type=Path)
    parser.add_argument('--app-root', type=Path, default=BASE.parents[1])
    parser.add_argument('--target-dir', type=Path)
    parser.add_argument('--online', action='store_true', help='explicitly permit Cargo registry access; default offline')
    args = parser.parse_args()
    if args.action == 'prepare':
        prepare(args)
        return
    out = args.output.resolve()
    facts = source_check(out)
    write_result(out, 'source-check', {'status': 'passed', **facts})
    if args.action == 'source':
        return
    env = environment(args)
    manifest = out / 'harness/Cargo.toml'
    cargo = ['cargo', '+1.98.1']
    common = ['--locked', '--manifest-path', str(manifest)] + ([] if args.online else ['--offline'])
    if args.action == 'metadata':
        output = run(out, 'metadata', cargo + ['metadata', '--format-version', '1'] + common, out, env)
        graph = json.loads(next(line for line in output.splitlines() if line.startswith('{"packages":')))
        nodes = {node['id'] for node in graph['resolve']['nodes']}
        active = [package for package in graph['packages'] if package['id'] in nodes]
        require(all(p['version'] == '55.1.0' for p in active if p['name'].startswith('datafusion')), 'DataFusion cohort changed')
        require(all(p['version'] == '59.3.0' for p in active if p['name'].startswith('arrow') or p['name'] == 'parquet'), 'Arrow/Parquet cohort changed')
        require([p['version'] for p in active if p['name'] == 'object_store'] == ['0.13.2'], 'object_store cohort changed')
        require(not [p for p in active if p['name'].startswith(('lance-', 'rocksdb', 'librocksdb-sys', 'prost-build'))], 'excluded dependency selected')
        summary = {'status': 'metadata-only', 'active_packages': len(active), 'platform_filter': None,
                   'families': {p['name']: p['version'] for p in active if p['name'].startswith(('datafusion', 'arrow', 'parquet', 'object_store', 'hudi'))},
                   'features': {p['name']: next(n['features'] for n in graph['resolve']['nodes'] if n['id'] == p['id']) for p in active if p['name'] in ['hudi-core', 'hudi-datafusion', 'hudi-test', 'datafusion', 'arrow-avro', 'object_store', 'parquet']}}
        write_result(out, 'cohort', summary)
    elif args.action == 'fmt':
        run(out, 'fmt', cargo + ['fmt', '--manifest-path', str(manifest), '--', '--check'], out, env)
        changed = json.loads((HERE / 'source-binding.json').read_text())['changedSourcePaths']
        run(out, 'fmt-source', ['rustfmt', '+1.98.1', '--edition', '2024', '--check'] + [str(out / 'upstream' / path) for path in changed], out, env)
    elif args.action == 'test':
        for target in ['controlled_source', 'cohort']:
            run(out, target, cargo + ['test'] + common + ['--test', target], out, env)
    elif args.action == 'clippy':
        run(out, 'clippy', cargo + ['clippy', '--all-targets'] + common + ['--', '-D', 'warnings'], out, env)
    else:
        run(out, 'check', cargo + ['check', '--tests'] + common, out, env)


if __name__ == '__main__':
    main()
