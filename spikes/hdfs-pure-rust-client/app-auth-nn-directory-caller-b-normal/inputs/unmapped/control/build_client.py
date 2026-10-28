#!/usr/bin/env python3
"""Offline Linux/arm64 build only; never runs the HDFS client or credentials.

This source proposal lives at source/control/build_client.py in its frozen bundle.
An explicit --target-cache selects a private cache already owned by this task;
the caller is responsible for that historical ownership. The default is fresh.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import resource
import secrets
import shutil
import stat
import struct
import subprocess
import time

IMAGE = 'sha256:c1999f81da8e1f787006d58cbaece8ac4837d7ae04ad16784d829470f4bebc8d'
TARGET = 'aarch64-unknown-linux-gnu'
TOOL = '/usr/local/rustup/toolchains/1.98.1-' + TARGET + '/bin'
BINARY = 'prisena-hdfs-nn-normal-adapter-draft'
LABEL = 'prisena.hdfs.app-auth-nn-directory-normal.build'
INSTALL = Path('control/build_client.py')
PROVIDER_INVENTORY_SHA = '2e8fcae49b2c8f9de53926e43eb10baa9005f60e22deacecdf481191857594ca'
ACCOUNT_SOURCE_SHA = 'a250f7e751b760432cf56347522130b779ea753958d9bd4358300646d15cb126'
MAX_LOG = 1024 * 1024
MAX_BINARY = 16 * 1024 * 1024
ENV = {'PATH': '/usr/bin:/bin', 'LANG': 'C'}


class Refusal(Exception):
    pass


def check(condition, code):
    if not condition:
        raise Refusal(code)


def safe_path(path):
    check(path.is_absolute() and not any(c in str(path) for c in ',\n\r'), 'path-shape')
    return path


def private_directory(path):
    safe_path(path)
    info = path.lstat()
    check(stat.S_ISDIR(info.st_mode) and not path.is_symlink()
          and info.st_uid == os.getuid() and stat.S_IMODE(info.st_mode) & 0o077 == 0,
          'private-owned-directory')
    return path.resolve(strict=True)


def file_bytes(path, maximum, mode=None):
    before = path.lstat()
    check(stat.S_ISREG(before.st_mode) and not path.is_symlink()
          and 0 <= before.st_size <= maximum, 'bounded-regular-file')
    if mode is not None:
        check(stat.S_IMODE(before.st_mode) == mode, 'file-mode')
    with path.open('rb') as handle:
        body = handle.read(maximum + 1)
    after = path.lstat()
    identity = lambda item: (item.st_dev, item.st_ino, item.st_size, item.st_mtime_ns,
                             item.st_ctime_ns, item.st_mode)
    check(len(body) == before.st_size and identity(before) == identity(after), 'file-changed')
    return body, {'sha256': hashlib.sha256(body).hexdigest(), 'bytes': len(body),
                  'mode': oct(stat.S_IMODE(before.st_mode))}


def source_facts(root):
    """Verify the complete frozen input tree; upstream tests stay opaque hash bytes."""
    root = root.resolve(strict=True)
    raw, index_fact = file_bytes(root / 'source-index.json', 1024 * 1024, 0o644)
    index = json.loads(raw)
    check(index['schema'] == 'prisena-app-auth-nn-directory-normal-source-v1', 'source-index-schema')
    declared = index['files']
    check(isinstance(declared, dict) and 180 <= len(declared) <= 256, 'source-file-count')
    entries = list(root.rglob('*'))
    check(len(entries) <= 512 and all(not item.is_symlink() for item in entries),
          'source-tree-bound')
    actual = {p.relative_to(root).as_posix() for p in entries if p.is_file()}
    check(actual == set(declared) | {'source-index.json'}, 'complete-source-tree')
    result = {}
    for alias, expected in sorted(declared.items()):
        name = Path(alias)
        check(not name.is_absolute() and '..' not in name.parts and name.as_posix() == alias,
              'source-index-path')
        _, fact = file_bytes(root / name, 16 * 1024 * 1024)
        check(fact == expected, 'frozen-source-identity')
        result[alias] = fact
    result['source-index.json'] = index_fact
    check(result['third_party/krb5/source-inventory.json']['sha256'] == PROVIDER_INVENTORY_SHA,
          'provider-inventory-cohort')
    check(result['adapter/src/account.rs']['sha256'] == ACCOUNT_SOURCE_SHA,
          'actual-account-source-cohort')
    check(sum(item['bytes'] for item in result.values()) <= 8 * 1024 * 1024,
          'source-total-bound')
    return result


def application_facts(application, source):
    """Bind selected real application inputs; original upstream test bytes are opaque."""
    application = application.resolve(strict=True)
    source_index = source_facts(source)
    raw, _ = file_bytes(source / 'application-reference/source-bindings.json', 131072)
    bindings = json.loads(raw)
    check(bindings['schema'] == 'prisena-app-auth-nn-directory-normal-root-bindings-v1', 'root-bindings-schema')
    check(170 <= len(bindings['bindings']) <= 256, 'root-bindings-count')
    result = {}
    for alias, original in sorted(bindings['bindings'].items()):
        name = Path(original)
        check(not name.is_absolute() and '..' not in name.parts and name.as_posix() == original,
              'root-binding-path')
        path = application / name
        parent = path.parent
        while parent != application:
            check(parent.is_dir() and not parent.is_symlink(), 'root-binding-ancestor')
            parent = parent.parent
        _, current = file_bytes(path, 16 * 1024 * 1024)
        check(current == source_index[alias], 'actual-application-source-changed')
        check(original not in result, 'root-binding-duplicate')
        result[original] = current
    return result


def elf_facts(body):
    check(len(body) >= 64 and body[:7] == b'\x7fELF\x02\x01\x01', 'elf64-little-endian')
    kind, machine = struct.unpack_from('<HH', body, 16)
    check(kind in (2, 3) and machine == 183, 'aarch64-executable')
    start = struct.unpack_from('<Q', body, 32)[0]
    header_size, entry_size, count = struct.unpack_from('<HHH', body, 52)
    check(header_size == 64 and entry_size == 56 and 0 < count <= 128
          and start + count * entry_size <= len(body), 'elf-program-headers')
    dynamic = 0
    for index in range(count):
        entry = start + index * entry_size
        segment = struct.unpack_from('<IIQQQQQQ', body, entry)
        segment_type, offset, length = segment[0], segment[2], segment[5]
        check(offset + length <= len(body), 'elf-segment-bound')
        check(segment_type != 3, 'elf-interpreter-refused')
        if segment_type == 2:
            dynamic += 1
            check(0 < length <= 65536 and length % 16 == 0, 'elf-dynamic-bound')
            terminated = False
            for position in range(offset, offset + length, 16):
                tag, _ = struct.unpack_from('<qQ', body, position)
                check(tag != 1, 'elf-needed-library-refused')
                if tag == 0:
                    terminated = True
                    break
            check(terminated, 'elf-dynamic-terminator')
    return {'classBits': 64, 'endianness': 'little', 'machine': 'AArch64',
            'programHeaders': count, 'dynamicSegments': dynamic,
            'interpreterSegments': 0, 'neededLibraries': 0}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--application-root', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True, help='New directory under /tmp')
    parser.add_argument('--cargo-home', type=Path, required=True, help='Explicit private offline task cache')
    parser.add_argument('--target-cache', type=Path, help='Existing private target cache owned by this task')
    parser.add_argument('--docker-config', type=Path, required=True)
    parser.add_argument('--docker-cli', type=Path, required=True)
    parser.add_argument('--docker-socket', type=Path, required=True)
    args = parser.parse_args()
    os.umask(0o077)
    script = Path(__file__).resolve(strict=True)
    repo = script.parents[1]
    check(script.relative_to(repo) == INSTALL, 'installed-builder-location')
    source = repo
    output = safe_path(args.output)
    temporary_roots = {Path('/tmp').resolve()}
    if Path('/private/tmp').is_dir():
        temporary_roots.add(Path('/private/tmp').resolve())
    parent = output.parent.resolve(strict=True)
    check(any(parent == root or root in parent.parents for root in temporary_roots)
          and not output.exists() and not output.is_symlink(), 'fresh-temporary-output')
    output = parent / output.name
    cargo = private_directory(args.cargo_home)
    config = private_directory(args.docker_config)
    docker = safe_path(args.docker_cli).resolve(strict=True)
    socket = safe_path(args.docker_socket).resolve(strict=True)
    check(docker.is_file() and os.access(docker, os.X_OK), 'docker-executable')
    check(stat.S_ISSOCK(socket.stat().st_mode), 'docker-unix-socket')
    check(not (cargo == repo or repo in cargo.parents), 'cache-outside-repository')
    target = private_directory(args.target_cache) if args.target_cache else output / 'target'
    check(not (target == repo or repo in target.parents) and target != cargo
          and target not in cargo.parents and cargo not in target.parents, 'distinct-task-caches')
    check(cargo not in output.parents and config not in output.parents
          and (args.target_cache is None or (target not in output.parents and output not in target.parents)),
          'output-outside-existing-caches')
    output.mkdir(mode=0o700)
    snapshot = output / 'source'
    snapshot.mkdir(mode=0o700)
    if args.target_cache is None:
        target.mkdir(mode=0o700)
    nonce = secrets.token_hex(16)
    name = 'prisena-app-auth-build-' + nonce
    label = LABEL + '=' + nonce
    base = [str(docker), '--config', str(config), '--host', 'unix://' + str(socket)]
    record = {'schema': 'prisena-app-auth-nn-directory-normal-client-portable-build-v1', 'passed': False,
              'image': IMAGE, 'target': TARGET, 'staticCrt': True, 'network': 'none',
              'failure': None, 'cleanupFailures': [], 'ownedContainerAbsent': False,
              'actualDockerWaitExit': None, 'cleanupDockerWaitExit': None,
              'targetCacheSelection': 'explicit-task-owned' if args.target_cache else 'fresh',
              'buildOnlyNoClientExecution': True, 'binary': None, 'elf': None}
    before = None
    application_before = None
    create_attempted = False
    cid = None

    def call(arguments, timeout=30):
        process = subprocess.run(base + arguments, env=ENV, stdout=subprocess.PIPE,
                                 stderr=subprocess.PIPE, timeout=timeout, check=False)
        check(len(process.stdout) <= MAX_LOG and len(process.stderr) <= MAX_LOG, 'docker-output-bound')
        check(process.returncode == 0, 'docker-command-refused')
        return process.stdout

    def owned_inspect(container):
        value = json.loads(call(['inspect', container]))
        check(isinstance(value, list) and len(value) == 1, 'owned-inspect-shape')
        value = value[0]
        check(value['Id'] == container and value['Name'] == '/' + name
              and value['Config']['Labels'].get(LABEL) == nonce, 'owned-container-identity')
        return value

    def owned_ids():
        raw = call(['ps', '-aq', '--no-trunc', '--filter', 'name=^/' + name + '$',
                    '--filter', 'label=' + label]).decode('ascii')
        ids = raw.split()
        check(len(ids) <= 1 and all(re.fullmatch('[0-9a-f]{64}', item) for item in ids), 'owned-container-set')
        return ids

    try:
        builder_bytes, builder_fact = file_bytes(script, 65536)
        record['builderSource'] = builder_fact
        before = source_facts(source)
        record['repositorySourceBefore'] = before
        application_before = application_facts(args.application_root, source)
        record['applicationInputsBefore'] = application_before
        for alias in before:
            destination = snapshot / alias
            destination.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
            shutil.copyfile(source / alias, destination)
            destination.chmod(int(before[alias]['mode'], 8))
        record['sourceBefore'] = source_facts(snapshot)
        check(record['sourceBefore'] == before, 'exact-source-snapshot')
        image = json.loads(call(['image', 'inspect', IMAGE]))[0]
        check(image['Id'] == IMAGE and image['Architecture'] == 'arm64' and image['Os'] == 'linux', 'fixed-build-image')
        record['imageFacts'] = {key: image[key] for key in ('Id', 'Architecture', 'Os')}
        check(shutil.disk_usage(target).free >= 20 * 1024 * 1024 * 1024, 'task-disk-free-floor')
        check(not owned_ids(), 'fresh-container-name')
        create_attempted = True
        raw = call(['create', '--name', name, '--label', label, '--pull', 'never', '--platform', 'linux/arm64',
                    '--network', 'none', '--read-only', '--cap-drop', 'ALL', '--security-opt', 'no-new-privileges',
                    '--memory', '3g', '--cpus', '2', '--pids-limit', '512',
                    '--ulimit', 'fsize=134217728:134217728', '--tmpfs', '/tmp:rw,nosuid,size=134217728',
                    '--mount', f'type=bind,src={snapshot},dst=/source,readonly',
                    '--mount', f'type=bind,src={cargo},dst=/cargo',
                    '--mount', f'type=bind,src={target},dst=/build', '--workdir', '/source',
                    '--entrypoint', '/usr/bin/timeout', IMAGE, '--signal=TERM', '--kill-after=10', '240',
                    '/usr/bin/env', '-i', f'PATH={TOOL}:/usr/bin:/bin', 'LANG=C', 'CARGO_HOME=/cargo',
                    'CARGO_TARGET_DIR=/build', 'CARGO_NET_OFFLINE=true', 'CARGO_INCREMENTAL=0', 'RUSTFLAGS=-C target-feature=+crt-static',
                    f'{TOOL}/cargo', 'build', '--locked', '--offline', '--release', '--target', TARGET, '--jobs', '1', '-p', BINARY, '--bin', BINARY])
        cid = raw.decode('ascii').strip()
        check(re.fullmatch('[0-9a-f]{64}', cid) is not None, 'container-id')
        record['containerId'] = cid
        created = owned_inspect(cid)
        host = created['HostConfig']
        mounts = {(m['Destination'], m['Source'], m['RW']) for m in created['Mounts'] if m['Type'] == 'bind'}
        check(host['NetworkMode'] == 'none' and host['ReadonlyRootfs'] is True
              and host['Memory'] == 3221225472 and host['NanoCpus'] == 2000000000
              and host['PidsLimit'] == 512 and host['CapDrop'] == ['ALL']
              and 'no-new-privileges' in host['SecurityOpt']
              and host['Tmpfs'] == {'/tmp': 'rw,nosuid,size=134217728'}
              and any(v == {'Name': 'fsize', 'Soft': 134217728, 'Hard': 134217728}
                      for v in host['Ulimits'])
              and mounts == {('/source', str(snapshot), False), ('/cargo', str(cargo), True),
                             ('/build', str(target), True)}, 'fixed-build-container-policy')
        record['containerPolicyVerified'] = True
        call(['start', cid])
        started = time.monotonic()
        result = call(['wait', cid], timeout=260).decode('ascii').strip()
        check(re.fullmatch('[0-9]{1,3}', result) is not None, 'docker-wait-value')
        record['actualDockerWaitExit'] = int(result)
        record['elapsedMillis'] = round((time.monotonic() - started) * 1000)
        def log_file_limit():
            resource.setrlimit(resource.RLIMIT_FSIZE, (MAX_LOG, MAX_LOG))

        with (output / 'build-stdout.log').open('xb') as stdout, (output / 'build-stderr.log').open('xb') as stderr:
            logs = subprocess.run(base + ['logs', cid], env=ENV, stdout=stdout, stderr=stderr,
                                  timeout=30, check=False, preexec_fn=log_file_limit)
        check(logs.returncode == 0, 'compiler-log-command-refused')
        record['compilerLogs'] = {stream: file_bytes(output / ('build-' + stream + '.log'), MAX_LOG, 0o600)[1]
                                  for stream in ('stdout', 'stderr')}
        check(record['actualDockerWaitExit'] == 0, 'offline-locked-build-refused')
        artifact = target / TARGET / 'release' / BINARY
        binary, record['binary'] = file_bytes(artifact, MAX_BINARY, 0o755)
        record['elf'] = elf_facts(binary)
        with (output / 'rust-client').open('xb') as handle:
            handle.write(binary)
        (output / 'rust-client').chmod(0o755)
        check(file_bytes(output / 'rust-client', MAX_BINARY, 0o755)[1] == record['binary'], 'binary-copy-identity')
        check(file_bytes(script, 65536)[0] == builder_bytes, 'builder-source-changed')
    except BaseException as error:
        record['failure'] = str(error) if isinstance(error, Refusal) else type(error).__name__
    finally:
        if create_attempted:
            try:
                ids = owned_ids()
                if ids:
                    owned = ids[0]
                    value = owned_inspect(owned)
                    if value['State']['Running']:
                        call(['stop', '--time', '10', owned])
                    value = owned_inspect(owned)
                    if value['State']['Status'] != 'created':
                        waited = call(['wait', owned]).decode('ascii').strip()
                        check(re.fullmatch('[0-9]{1,3}', waited) is not None, 'cleanup-wait-value')
                        record['cleanupDockerWaitExit'] = int(waited)
                    else:
                        record['ownedNeverStartedRemoved'] = True
                    call(['rm', owned])
                record['ownedContainerAbsent'] = not owned_ids()
            except BaseException as error:
                record['cleanupFailures'].append(str(error) if isinstance(error, Refusal) else type(error).__name__)
        else:
            record['ownedContainerAbsent'] = True
        if before is not None:
            try:
                record['sourceAfter'] = source_facts(snapshot)
                record['repositorySourceAfter'] = source_facts(source)
                check(record['sourceAfter'] == before == record['repositorySourceAfter'], 'source-before-after')
                record['applicationInputsAfter'] = application_facts(args.application_root, source)
                check(record['applicationInputsAfter'] == application_before, 'application-before-after')
            except BaseException as error:
                record['cleanupFailures'].append(str(error) if isinstance(error, Refusal) else type(error).__name__)
        record['passed'] = bool(record['failure'] is None and not record['cleanupFailures']
                                and record['actualDockerWaitExit'] == record['cleanupDockerWaitExit'] == 0
                                and record['ownedContainerAbsent'] and record['binary'] and record['elf'])
        receipt = (json.dumps(record, sort_keys=True, indent=2) + '\n').encode('ascii')
        check(len(receipt) <= MAX_LOG, 'build-receipt-bound')
        with (output / 'build-receipt.json').open('xb') as handle:
            handle.write(receipt)
    print(json.dumps({'passed': record['passed'], 'failure': record['failure'],
                      'ownedContainerAbsent': record['ownedContainerAbsent']}))
    return 0 if record['passed'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
